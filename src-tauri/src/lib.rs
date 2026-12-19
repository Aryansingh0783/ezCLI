//! ezCLI backend: Tauri commands and session state.
//!
//! The frontend (public/) calls these via `window.__TAURI__.core.invoke`
//! and listens to pty-data/pty-exit events. No HTTP server, no WebSocket.

mod agents;
mod lock;
mod agy_mcp;
mod backends;
mod capture;
mod chat_feed;
mod chat_sources;
pub mod webview_runtime;
mod web_context;
mod local_tools;
mod lmstudio;
mod local_models;
mod gemini_auth;
mod features;
mod health;
mod hub;
mod files_api;
mod git_api;
mod group;
mod browser;
mod gpu_pick;
mod graphify;
mod import;
mod input;
mod install;
pub mod linux_env;
mod mcp_server;
mod media;
mod open_in;
mod pathutil;
mod pc_control;
#[cfg(not(windows))]
mod pc_tools;
mod pty_mgr;
mod rag;
mod remote;
mod system_profile;
mod transcripts;
mod usage_live;
mod comfy;
mod studio;
mod voicestudio;
mod tray;
mod winstate;
mod updater;

use crate::lock::LockExt;
use agents::{AgentDef, AgentOut};
use pty_mgr::{SessionStore, SpawnArgs};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

pub struct AppState {
    agents: Mutex<Vec<AgentDef>>,
    agents_path: PathBuf,
    sessions: Arc<SessionStore>,
    imports: import::ImportStore,
    pc_control: pc_control::PcControlStore,
    /// Model catalogs fetched from agents that declare `modelsFrom`, keyed by
    /// agent id. `start_session` only accepts catalog models found here.
    catalogs: Mutex<std::collections::HashMap<String, Vec<String>>>,
}

#[derive(Serialize)]
struct AgentsResponse {
    cwd: String,
    home: String,
    platform: String,
    sep: String,
    config_path: String,
    agents: Vec<AgentOut>,
}

#[tauri::command]
fn list_agents(state: State<AppState>) -> AgentsResponse {
    let a = state.agents.lock_ok();
    AgentsResponse {
        // Launched-from-Start-Menu puts the process cwd in Program Files,
        // which is not where anyone wants to start a coding session. Default
        // to the user's home instead so new sessions open somewhere useful.
        cwd: default_start_dir(),
        home: dirs::home_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        platform: std::env::consts::OS.to_string(),
        sep: std::path::MAIN_SEPARATOR.to_string(),
        config_path: state.agents_path.to_string_lossy().into_owned(),
        agents: agents::describe(&a),
    }
}

#[tauri::command]
fn reload_agents(state: State<AppState>) -> Result<Vec<AgentOut>, String> {
    let next = agents::load_agents(&state.agents_path).map_err(|e| e.to_string())?;
    let out = agents::describe(&next);
    *state.agents.lock_ok() = next;
    Ok(out)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StartResult {
    pid: u32,
    cwd: String,
    command: String,
    /// True only when the session was launched with PC control attached.
    pc_control: bool,
    /// Display names of the user-configured connectors (Settings →
    /// Connectors) that actually got attached this launch, empty if none
    /// were configured, enabled, or the agent can't receive an MCP server.
    connectors_active: Vec<String>,
}

/// One user-configured remote MCP server (Settings → Connectors). Strata is
/// not special-cased: it's just whatever the user names their own entry.
#[derive(Deserialize, Clone)]
struct ConnectorIn {
    name: String,
    url: String,
}

/// A connector's display name, made safe to use as an MCP server's config
/// key (a JSON object key for Claude/OpenCode, a dotted `-c` path segment
/// for Codex): lowercase, `[a-z0-9_-]` only, never empty, and de-duplicated
/// against names already chosen so two connectors never collide.
fn slugify_connector_name(name: &str, index: usize, taken: &mut std::collections::HashSet<String>) -> String {
    let mapped: String = name
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    // Collapse runs of underscores from consecutive unsafe characters (e.g.
    // a space before a quote) into one, so "My Notion.Server \"x\"" reads as
    // my_notion_server_x, not my_notion_server__x.
    let mut slug = String::with_capacity(mapped.len());
    let mut last_underscore = false;
    for c in mapped.chars() {
        if c == '_' {
            if !last_underscore {
                slug.push('_');
            }
            last_underscore = true;
        } else {
            slug.push(c);
            last_underscore = false;
        }
    }
    slug = slug.trim_matches('_').to_string();
    slug.truncate(40);
    if slug.is_empty() {
        slug = format!("connector{index}");
    }
    let base = slug.clone();
    let mut n = 2;
    while taken.contains(&slug) {
        slug = format!("{base}_{n}");
        n += 1;
    }
    taken.insert(slug.clone());
    slug
}

/// Where per-session Claude Code MCP config files live. They contain the
/// session's secret URL, so they are deleted on revoke/kill and the whole
/// directory is cleared at startup in case a previous run crashed.
fn mcp_config_dir() -> PathBuf {
    std::env::temp_dir().join("ezcli-mcp")
}

fn mcp_config_file(pty_id: &str) -> PathBuf {
    mcp_config_dir().join(format!("{pty_id}.json"))
}

/// Where Gemini CLI looks for its system settings when not overridden.
fn gemini_system_settings_path() -> PathBuf {
    if let Ok(p) = std::env::var("GEMINI_CLI_SYSTEM_SETTINGS_PATH") {
        return PathBuf::from(p);
    }
    if cfg!(windows) {
        PathBuf::from(r"C:\ProgramData\gemini-cli\settings.json")
    } else if cfg!(target_os = "macos") {
        PathBuf::from("/Library/Application Support/GeminiCli/settings.json")
    } else {
        PathBuf::from("/etc/gemini-cli/settings.json")
    }
}

/// Tear down everything that lets a PTY reach PC control.
fn detach_pc_control(state: &AppState, mcp: &mcp_server::McpServer, pty_id: &str) {
    state.pc_control.revoke(pty_id);
    mcp.unregister(pty_id);
    let _ = std::fs::remove_file(mcp_config_file(pty_id));
    agy_mcp::detach(pty_id);
}

type McpAttach = (Vec<String>, Vec<String>, Vec<(String, String)>);

/// One remote MCP server to attach at launch: its config name, URL, and the
/// text shown in place of the URL in the visible command line (URLs can carry
/// a secret token, ezCLI's own or a third party's).
struct McpEntry<'a> {
    name: &'a str,
    url: &'a str,
    shown_as: &'a str,
}

/// Only plain http/https endpoints are attached as an MCP server. This is the
/// one check standing between a pasted string (the Strata URL field) and a
/// CLI argument / env var, so it is deliberately strict.
fn validate_mcp_url(url: &str) -> Result<(), String> {
    let parsed = tauri::Url::parse(url.trim()).map_err(|_| "not a valid URL".to_string())?;
    match parsed.scheme() {
        "http" | "https" => Ok(()),
        other => Err(format!("only http and https MCP URLs are allowed, not {other}:")),
    }
}

/// Build the CLI arguments (and environment) that attach one or more remote
/// MCP servers, plus a redacted form for display. Every URL here is either
/// one ezCLI minted itself or one the user explicitly configured (Strata).
fn mcp_attach_args(style: agents::McpStyle, pty_id: &str, entries: &[McpEntry]) -> Result<McpAttach, String> {
    if entries.is_empty() {
        return Ok((Vec::new(), Vec::new(), Vec::new()));
    }
    if style == agents::McpStyle::OpenCode {
        let servers: serde_json::Map<String, serde_json::Value> = entries
            .iter()
            .map(|e| (e.name.to_string(), serde_json::json!({ "type": "remote", "url": e.url, "enabled": true })))
            .collect();
        let config = serde_json::json!({ "mcp": serde_json::Value::Object(servers) });
        return Ok((Vec::new(), Vec::new(), vec![("OPENCODE_CONFIG_CONTENT".into(), config.to_string())]));
    }
    if style == agents::McpStyle::Gemini {
        // Pointing GEMINI_CLI_SYSTEM_SETTINGS_PATH elsewhere would hide a real
        // system settings file, so start from its contents and only add servers.
        let real = gemini_system_settings_path();
        let mut config = std::fs::read_to_string(&real)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .filter(|v| v.is_object())
            .unwrap_or_else(|| serde_json::json!({}));
        let servers = config
            .as_object_mut()
            .expect("checked above")
            .entry("mcpServers")
            .or_insert_with(|| serde_json::json!({}));
        if !servers.is_object() {
            *servers = serde_json::json!({});
        }
        for e in entries {
            servers.as_object_mut().expect("checked above").insert(e.name.to_string(), serde_json::json!({ "httpUrl": e.url }));
        }
        std::fs::create_dir_all(mcp_config_dir()).map_err(|e| e.to_string())?;
        let path = mcp_config_file(pty_id);
        std::fs::write(&path, config.to_string()).map_err(|e| e.to_string())?;
        // The defaults file is located next to the settings file unless set
        // explicitly; keep it pointing at the real one.
        let defaults = real.with_file_name("system-defaults.json");
        return Ok((
            Vec::new(),
            Vec::new(),
            vec![
                ("GEMINI_CLI_SYSTEM_SETTINGS_PATH".into(), path.to_string_lossy().into_owned()),
                ("GEMINI_CLI_SYSTEM_DEFAULTS_PATH".into(), defaults.to_string_lossy().into_owned()),
            ],
        ));
    }
    let (args, shown) = match style {
        agents::McpStyle::Claude => {
            let dir = mcp_config_dir();
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let path = mcp_config_file(pty_id);
            let servers: serde_json::Map<String, serde_json::Value> =
                entries.iter().map(|e| (e.name.to_string(), serde_json::json!({ "type": "http", "url": e.url }))).collect();
            let config = serde_json::json!({ "mcpServers": serde_json::Value::Object(servers) });
            std::fs::write(&path, config.to_string()).map_err(|e| e.to_string())?;
            (
                vec!["--mcp-config".into(), path.to_string_lossy().into_owned()],
                vec!["--mcp-config".into(), format!("<{}>", entries.iter().map(|e| e.shown_as).collect::<Vec<_>>().join(", "))],
            )
        }
        agents::McpStyle::Codex => {
            let mut args = Vec::with_capacity(entries.len() * 2);
            let mut shown = Vec::with_capacity(entries.len() * 2);
            for e in entries {
                args.push("-c".into());
                args.push(format!("mcp_servers.{}.url={}", e.name, e.url));
                shown.push("-c".into());
                shown.push(format!("mcp_servers.{}.url=<{}>", e.name, e.shown_as));
            }
            (args, shown)
        }
        agents::McpStyle::OpenCode | agents::McpStyle::Gemini => unreachable!("handled above"),
        // Written to the session folder by start_session, which knows the folder.
        agents::McpStyle::Antigravity => (Vec::new(), Vec::new()),
    };
    Ok((args, shown, Vec::new()))
}

/// Open (or bring forward) the same browser window agents drive with PC
/// control, so the user can watch it or browse in it themselves. Async so the
/// window is built while the main thread stays free to create it.
#[tauri::command]
async fn open_agent_browser(app: tauri::AppHandle, url: Option<String>) -> Result<(), String> {
    let url = url.filter(|u| !u.trim().is_empty()).unwrap_or_else(|| "https://www.google.com".into());
    browser::run(&app, browser::Cmd::Navigate(url)).map(|_| ()).map_err(|e| e.to_string())
}

/// Show a page in the agent browser window without stealing focus (a local model's search or page read).
#[tauri::command]
async fn agent_browser_follow(app: tauri::AppHandle, url: String) -> Result<(), String> {
    browser::follow(&app, &url).map_err(|e| e.to_string())
}

/// One web page as plain text, for a local model that asked to open it.
#[tauri::command]
async fn web_read(url: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || web_context::read_page(&url, 6000)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn start_session(
    id: String,
    agent_id: String,
    model_id: String,
    mode_id: String,
    effort_id: String,
    cwd: Option<String>,
    cols: u16,
    rows: u16,
    pc_control: Option<bool>,
    connectors: Option<Vec<ConnectorIn>>,
    provider_session_id: Option<String>,
    resume: Option<bool>,
    state: State<AppState>,
    mcp: State<Arc<mcp_server::McpServer>>,
    app: AppHandle,
) -> Result<StartResult, String> {
    let want_pc = pc_control.unwrap_or(false);
    let connectors: Vec<ConnectorIn> = connectors.unwrap_or_default().into_iter().filter(|c| !c.url.trim().is_empty()).collect();
    for c in &connectors {
        validate_mcp_url(&c.url).map_err(|e| format!("{} connector: {e}", c.name))?;
    }
    let mut connectors_active = Vec::new();
    // Ask OpenCode whether it has --standalone before taking the agents lock: the first ask runs
    // `opencode --help`, which must not hold up anything else that needs the agent list.
    let opencode_cmd = {
        let agents_g = state.agents.lock_ok();
        agents_g
            .iter()
            .find(|x| x.id == agent_id && x.mcp_style() == Some(agents::McpStyle::OpenCode))
            .map(|x| x.command.clone())
    };
    let standalone = opencode_cmd
        .and_then(|c| agents::resolve_command(&c))
        .is_some_and(|r| opencode_has_standalone(&r));
    let (launch, argv_for_log, resolved_cwd, extra_env) = {
        let agents_g = state.agents.lock_ok();
        let a = agents_g
            .iter()
            .find(|x| x.id == agent_id)
            .ok_or_else(|| "unknown agent".to_string())?;

        let resolved = agents::resolve_command(&a.command)
            .ok_or_else(|| agents::not_found_message(a))?;
        let catalogs = state.catalogs.lock_ok();
        let catalog = catalogs.get(&a.id).map(Vec::as_slice);
        if !agents::model_selection_is_valid(a, &model_id, catalog) {
            return Err(format!(
                "Choose a valid model from {}'s Model menu before starting this session.",
                a.label
            ));
        }
        let mut argv = agents::build_argv(
            a,
            &mode_id,
            &model_id,
            &effort_id,
            catalog,
        );
        drop(catalogs);
        // llama.cpp spreads a model over every GPU it sees, so a built-in GPU next to the graphics card slows it to the
        // built-in one's speed. Name the card, unless the user already chose a device or runs on the CPU.
        if a.id == "gguf" && a.command.eq_ignore_ascii_case("llama-cli") {
            let cpu_only = argv.windows(2).any(|w| w[0] == "-ngl" && w[1] == "0");
            let chosen = argv.iter().any(|x| x == "--device" || x == "-dev");
            if !cpu_only && !chosen {
                let out = run_catalog_in(&resolved, &["--list-devices".to_string()], None).unwrap_or_default();
                if let Some(d) = gpu_pick::pick(&gpu_pick::parse_devices(&out)) {
                    argv.push("--device".into());
                    argv.push(d.id.clone());
                }
            }
        }
        let mut shown = argv.clone();
        let mut extra_env = Vec::new();

        // ezCLI's own tool server (web search and page reading always, PC control only when granted) goes to every
        // agent that can take an MCP server; the others simply go without.
        let style = a.mcp_style();
        if style.is_none() && (want_pc || !connectors.is_empty()) {
            return Err(format!(
                "{} isn't supported for {} yet.",
                if want_pc { "PC control" } else { "A connector" },
                a.label
            ));
        }
        if let Some(style) = style {
            // ezCLI's own URL is minted and registered per launch; a
            // connector's URL is whatever the user configured in Settings,
            // used as-is.
            let pc_url = Some(mcp.register_with(&id, want_pc).map_err(|e| e.to_string())?);
            let mut taken = std::collections::HashSet::new();
            if pc_url.is_some() {
                taken.insert("ezcli".to_string());
            }
            let slugs: Vec<String> = connectors.iter().enumerate().map(|(i, c)| slugify_connector_name(&c.name, i, &mut taken)).collect();
            let mut entries = Vec::new();
            if let Some(u) = &pc_url {
                entries.push(McpEntry { name: "ezcli", url: u, shown_as: "ezcli tools" });
            }
            for (c, slug) in connectors.iter().zip(slugs.iter()) {
                entries.push(McpEntry { name: slug, url: &c.url, shown_as: &c.name });
            }
            // The web tools are a bonus: if they cannot be attached (a config folder that is not writable, say) the
            // session still starts, just without them. PC control and the user's own connectors were asked for, so
            // for those a failure is reported.
            let only_the_bonus = !want_pc && connectors.is_empty();
            let attached = if style == agents::McpStyle::Antigravity {
                let folder = cwd.as_deref().map(std::path::PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(|| std::path::PathBuf::from(default_start_dir()));
                let servers = entries.iter().map(|e| (e.name.to_string(), e.url.to_string())).collect();
                agy_mcp::attach(&folder, &id, servers).map(|_| (Vec::new(), Vec::new(), Vec::new()))
            } else {
                mcp_attach_args(style, &id, &entries)
            };
            let (attach, attach_shown, env) = match attached {
                Ok(v) => v,
                Err(e) if only_the_bonus => {
                    // Shown with the command line at the top of the session, so the user can see why.
                    shown.push(format!("(started without ezCLI's tools: {e})"));
                    detach_pc_control(&state, &mcp, &id);
                    (Vec::new(), Vec::new(), Vec::new())
                }
                Err(e) => {
                    detach_pc_control(&state, &mcp, &id);
                    return Err(e);
                }
            };
            // Global options go right after the agent's base args, before any
            // mode subcommand (e.g. `codex --no-daemon -c … resume --last`).
            let at = a.args.len().min(argv.len());
            argv.splice(at..at, attach);
            shown.splice(at..at, attach_shown);
            if !env.is_empty() {
                let names: Vec<&str> = entries.iter().map(|e| e.shown_as).collect();
                shown.push(format!("({} via {})", names.join(", "), env[0].0));
            }
            extra_env = env;
            connectors_active = connectors.iter().map(|c| c.name.clone()).collect();
        }

        // OpenCode has no CLI flag for selecting a model interactively; carry
        // it through the same env var as any MCP config already attached
        // above, merging rather than clobbering either one.
        if let Some(model) = agents::extract_opencode_model_flag(&a.command, &mut argv) {
            agents::extract_opencode_model_flag(&a.command, &mut shown); // keep the redacted copy in sync
            let existing = extra_env.iter().position(|(k, _)| k == "OPENCODE_CONFIG_CONTENT");
            let mut config: serde_json::Value = match &existing {
                Some(i) => serde_json::from_str(&extra_env[*i].1).unwrap_or_else(|_| serde_json::json!({})),
                None => serde_json::json!({}),
            };
            config["model"] = serde_json::Value::String(model.clone());
            let serialized = config.to_string();
            match existing {
                Some(i) => extra_env[i].1 = serialized,
                None => extra_env.push(("OPENCODE_CONFIG_CONTENT".into(), serialized)),
            }
            shown.push(format!("(model {model} via OPENCODE_CONFIG_CONTENT)"));
        }

        // OpenCode 2 runs one shared background server for every window, started with the
        // environment of whichever window came first. That server would keep this ezCLI's tool
        // address (and the first session's token) after ezCLI restarts, so every later session's
        // pictures and videos fail to connect or land in the wrong chat. A private server per
        // session reads this session's own settings and exits with it.
        if standalone && style == Some(agents::McpStyle::OpenCode) {
            let at = a.args.len().min(argv.len());
            argv.insert(at, "--standalone".into());
            shown.insert(at.min(shown.len()), "--standalone".into());
        }

        // Start under a known conversation id, or resume one. The id is checked
        // by session_args; a bad id simply adds nothing and the CLI starts fresh.
        if let Some(sid) = provider_session_id.as_deref() {
            let extra = agents::session_args(a, sid, resume.unwrap_or(false));
            argv.extend(extra.iter().cloned());
            shown.extend(extra);
        }

        let launch = match agents::launch_command(&resolved, &argv) {
            Ok(l) => l,
            Err(e) => {
                // Nothing was started: take back the tool registration (and any config written for it).
                detach_pc_control(&state, &mcp, &id);
                return Err(e.to_string());
            }
        };

        let resolved_cwd = cwd
            .filter(|c| std::path::Path::new(c).is_dir())
            .unwrap_or_else(default_start_dir);

        let argv_for_log = format!("{} {}", a.command, shown.join(" "));
        (launch, argv_for_log, resolved_cwd, extra_env)
    };

    let spawned = state.sessions.spawn(
        app,
        SpawnArgs {
            id: id.clone(),
            cmd: launch.program,
            args: launch.args,
            cwd: Some(resolved_cwd.clone()),
            env: extra_env,
            cols,
            rows,
        },
    );
    let pid = match spawned {
        Ok(pid) => pid,
        Err(e) => {
            detach_pc_control(&state, &mcp, &id);
            return Err(e.to_string());
        }
    };
    // Grant only once the process exists, so the grant is tied to a live PTY.
    if want_pc {
        state.pc_control.set(&id, true);
    }

    Ok(StartResult {
        pid,
        cwd: resolved_cwd,
        command: argv_for_log.trim().to_string(),
        pc_control: want_pc,
        connectors_active,
    })
}

#[tauri::command]
fn send_input(id: String, data: String, state: State<AppState>) -> Result<(), String> {
    state
        .sessions
        .write(&id, data.as_bytes())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn resize_session(id: String, cols: u16, rows: u16, state: State<AppState>) -> Result<(), String> {
    state
        .sessions
        .resize(&id, cols, rows)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn kill_session(
    id: String,
    state: State<AppState>,
    mcp: State<Arc<mcp_server::McpServer>>,
) -> Result<(), String> {
    // Detach first so there is no window where a dying session still holds a grant.
    detach_pc_control(&state, &mcp, &id);
    state.sessions.kill(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_dir(path: String) -> Result<files_api::DirListing, String> {
    files_api::list_dir(&path).map_err(|e| e.to_string())
}

#[tauri::command]
fn read_file(path: String) -> Result<files_api::FileContent, String> {
    files_api::read_file(&path).map_err(|e| e.to_string())
}

#[tauri::command]
fn git_status(path: String) -> git_api::GitStatus {
    git_api::git_status(&path)
}

#[tauri::command]
fn git_diff(
    path: String,
    file: String,
    untracked: Option<bool>,
) -> Result<git_api::DiffOut, String> {
    git_api::git_diff(&path, &file, untracked.unwrap_or(false)).map_err(|e| e.to_string())
}

/// Run a fixed model-catalog command with a hidden console and a hard timeout.
/// The command and every argument come from trusted built-in routing or the
/// user-owned agents.json, never from the webview.
pub(crate) fn run_catalog(resolved: &str, args: &[String]) -> Result<String, String> {
    run_catalog_in(resolved, args, None)
}

/// Like `run_catalog`, run from `dir`. Some CLIs (OpenCode's session list) only see the
/// sessions of the folder they run in.
/// Whether this OpenCode lists `--standalone` in its help (OpenCode 2 and later); an older
/// OpenCode would refuse the flag, so it is only passed when listed. The answer is kept per
/// install path and file version (size and time), so an updated OpenCode is asked again, and a
/// failed ask is not kept, so the next session asks again.
fn opencode_has_standalone(resolved: &str) -> bool {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);
    let stamp = std::fs::metadata(resolved)
        .ok()
        .map(|m| format!("{}|{:?}", m.len(), m.modified().ok()))
        .unwrap_or_default();
    let key = format!("{resolved}|{stamp}");
    if let Some(known) = SEEN.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(&key).copied())) {
        return known;
    }
    let Ok(out) = run_catalog_in(resolved, &["--help".to_string()], None) else {
        return false;
    };
    let has = help_lists_standalone(&out);
    if let Ok(mut g) = SEEN.lock() {
        g.get_or_insert_with(HashMap::new).insert(key, has);
    }
    has
}

fn help_lists_standalone(help: &str) -> bool {
    help.split(|c: char| c.is_whitespace() || c == ',' || c == '[' || c == ']').any(|w| w == "--standalone")
}

pub(crate) fn run_catalog_in(resolved: &str, args: &[String], dir: Option<&std::path::Path>) -> Result<String, String> {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let launch = agents::launch_command(resolved, args).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(&launch.program);
    if let Some(d) = dir.filter(|d| d.is_dir()) {
        cmd.current_dir(d);
    }
    cmd.args(&launch.args)
        .env("NO_COLOR", "1")
        .env("PATH", agents::effective_path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|e| format!("could not run the model list: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("no output pipe")?;
    let mut stderr = child.stderr.take().ok_or("no error pipe")?;
    // Read on a thread so a chatty child can't block on a full pipe while we wait.
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut stdout, &mut s);
        s
    });
    let error_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut stderr, &mut s);
        s
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() > Duration::from_secs(30) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                let _ = error_reader.join();
                return Err("listing models took longer than 30 s".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let output = reader.join().map_err(|_| "model list reader failed".to_string())?;
    let error = error_reader
        .join()
        .map_err(|_| "model list error reader failed".to_string())?;
    if !status.success() {
        let diagnostic: String = error
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("catalog command failed")
            .chars()
            .take(300)
            .collect();
        return Err(format!("could not list models (exit {:?}): {diagnostic}", status.code()));
    }
    Ok(output)
}

const OLLAMA_CLOUD_TAGS_URL: &str = "https://ollama.com/api/tags";

/// This fixed, read-only request retrieves the public Ollama cloud catalog; it
/// never sees an Ollama credential and it deliberately disables a user's curl
/// config.
fn ollama_cloud_catalog_command() -> Result<(String, Vec<String>), String> {
    // Never resolve `curl` through PATH: opening the Model menu is an
    // automatic, fixed network request, and a user-writable PATH directory
    // must not be able to substitute the executable. Windows ships curl in
    // its system directory; there is deliberately no PATH fallback here.
    #[cfg(windows)]
    let curl = {
        let system_root = std::env::var_os("SystemRoot")
            .ok_or_else(|| "Windows SystemRoot is unavailable; cannot retrieve Ollama's cloud catalog.".to_string())?;
        let path = std::path::PathBuf::from(system_root)
            .join("System32")
            .join("curl.exe");
        if !path.is_file() {
            return Err("Windows system curl.exe is unavailable; cannot retrieve Ollama's cloud catalog.".into());
        }
        path.to_string_lossy().into_owned()
    };
    #[cfg(not(windows))]
    let curl = agents::resolve_command("curl")
        .ok_or_else(|| "curl is required to retrieve Ollama's public cloud model catalog.".to_string())?;
    Ok((
        curl,
        vec![
            "--disable".into(),
            "--fail".into(),
            "--silent".into(),
            "--show-error".into(),
            "--max-time".into(),
            "20".into(),
            "--max-filesize".into(),
            (2 * 1024 * 1024).to_string(),
            OLLAMA_CLOUD_TAGS_URL.into(),
        ],
    ))
}

/// Fetch the models an agent can use right now. OpenCode queries its own live
/// list; Ollama Cloud queries its documented public catalog. Triggered only by
/// opening the Model menu or pressing refresh, never per turn.
#[tauri::command]
async fn agent_models(agent_id: String, folders: Option<Vec<String>>, state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let is_gguf = state
        .agents
        .lock_ok()
        .iter()
        .find(|x| x.id == agent_id)
        .and_then(|a| a.models_from.as_ref())
        .is_some_and(|f| f.catalog.as_deref() == Some("gguf"));
    if is_gguf {
        // the folders the user added are saved by the screen and sent with every request, so a model in one of
        // them is still offered (and launchable) after the app restarts
        if let Some(f) = folders {
            local_models::set_extra(&f);
        }
        let list = tauri::async_runtime::spawn_blocking(|| local_models::scan(false)).await.map_err(|e| e.to_string())?;
        let ids: Vec<String> = list.into_iter().filter(local_models::Found::usable).map(|f| f.path).collect();
        state.catalogs.lock_ok().insert(agent_id, ids.clone());
        return Ok(ids);
    }
    let is_hermes_local = state
        .agents
        .lock_ok()
        .iter()
        .find(|x| x.id == agent_id)
        .and_then(|a| a.models_from.as_ref())
        .is_some_and(|f| f.catalog.as_deref() == Some(agents::HERMES_LOCAL_CATALOG));
    if is_hermes_local {
        // Hermes runs the models Ollama and LM Studio already serve on this PC. Either may be missing; the list is
        // then simply shorter, and Hermes' own configured model stays available as the default.
        let ids = tauri::async_runtime::spawn_blocking(|| {
            let list = |cmd: &str, args: &[&str], parse: fn(&str) -> Vec<String>| {
                agents::resolve_command(cmd)
                    .and_then(|r| run_catalog(&r, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>()).ok())
                    .map(|out| parse(&out))
                    .unwrap_or_default()
            };
            agents::hermes_local_ids(
                list("ollama", &["list"], agents::parse_ollama_catalog),
                list("lms", &["ls"], agents::parse_lmstudio_catalog),
            )
        })
        .await
        .map_err(|e| e.to_string())?;
        state.catalogs.lock_ok().insert(agent_id, ids.clone());
        return Ok(ids);
    }
    let (resolved, args, from, pricing) = {
        let agents_g = state.agents.lock_ok();
        let a = agents_g
            .iter()
            .find(|x| x.id == agent_id)
            .ok_or_else(|| "unknown agent".to_string())?;
        let from = a
            .models_from
            .as_ref()
            .ok_or_else(|| format!("{} doesn't publish a model list.", a.label))?
            .clone();
        let (resolved, args) = if from.is_ollama_cloud() {
            ollama_cloud_catalog_command()?
        } else {
            let resolved = agents::resolve_command(&a.command)
                .ok_or_else(|| format!("\"{}\" is not on PATH", a.command))?;
            (resolved, from.args.clone())
        };
        (resolved, args, from, a.model_pricing.clone())
    };
    let stdout = tauri::async_runtime::spawn_blocking(move || run_catalog(&resolved, &args))
        .await
        .map_err(|e| e.to_string())??;
    let list = if from.is_ollama_cloud() {
        agents::parse_ollama_cloud_catalog(&stdout)?
    } else {
        agents::parse_catalog_for(&from, &stdout)
    };
    // Free routes only: an agent whose pricing says everything else is paid
    // never gets a paid model into the catalog that launches are checked against.
    let list = agents::keep_free_models(list, pricing.as_ref());
    state.catalogs.lock_ok().insert(agent_id, list.clone());
    Ok(list)
}

#[tauri::command]
fn detect_backends(state: State<AppState>) -> backends::BackendReport {
    let defs = state.agents.lock_ok().clone();
    backends::detect(&defs)
}

/// Return coarse, read-only local hardware facts for recommendation UI. This
/// never starts Ollama, scans files, or calls an external executable.
/// Whether VoiceStudio is open on this computer, and the address to give agents. `port` defaults to 3900.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct VoiceStudioStatus {
    running: bool,
    port: u16,
    mcp_url: String,
}

#[tauri::command]
async fn voicestudio_status(port: Option<u16>) -> VoiceStudioStatus {
    let port = port.filter(|p| voicestudio::valid_port(*p)).unwrap_or(voicestudio::DEFAULT_PORT);
    let running = tauri::async_runtime::spawn_blocking(move || voicestudio::running(port)).await.unwrap_or(false);
    VoiceStudioStatus { running, port, mcp_url: voicestudio::mcp_url(port) }
}

/// One finished picture or video.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MediaFile {
    /// Where it was saved on this computer.
    path: String,
    mime: String,
    /// The file itself, for showing in the panel.
    data_url: String,
}

/// Where a request for a picture or clip stands.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MediaJob {
    /// `working`, `done`, `failed` or `unknown`
    state: String,
    seconds: u64,
    path: String,
    why: String,
}

/// What the Create panel needs to draw itself.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct StudioInfo {
    status: studio::Status,
    /// image models the answering ComfyUI has
    checkpoints: Vec<String>,
    /// the three video files are all there
    video_ready: bool,
}

fn media_job_of(state: Option<comfy::JobState>) -> MediaJob {
    let blank = |state: &str| MediaJob { state: state.into(), seconds: 0, path: String::new(), why: String::new() };
    match state {
        None => blank("unknown"),
        Some(comfy::JobState::Working { seconds }) => MediaJob { seconds, ..blank("working") },
        Some(comfy::JobState::Done { path }) => MediaJob { path, ..blank("done") },
        Some(comfy::JobState::Failed { why }) => MediaJob { why, ..blank("failed") },
    }
}

/// Is picture and video making set up, is it running, and which models are there.
#[tauri::command]
async fn studio_info() -> Result<StudioInfo, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let status = studio::status();
        let inst = if status.running { comfy::installed(status.port) } else { comfy::Installed::default() };
        StudioInfo { video_ready: comfy::video_model(&inst).is_some(), checkpoints: inst.checkpoints, status }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Download and unpack ezCLI's own ComfyUI (Windows). Progress: `model-download` events, key `studio`.
#[tauri::command]
fn studio_install(app: tauri::AppHandle) -> Result<String, String> {
    studio::install(app)
}

/// Download one of the offered model files. Progress: `model-download` events, key `studio-model:<id>`.
#[tauri::command]
fn studio_model(app: tauri::AppHandle, id: String) -> Result<String, String> {
    studio::download_model(app, &id)
}

/// Start ezCLI's ComfyUI if nothing is answering yet. Returns the port.
#[tauri::command]
async fn studio_start() -> Result<u16, String> {
    tauri::async_runtime::spawn_blocking(studio::ensure_running).await.map_err(|e| e.to_string())?
}

/// Ask for a picture (`image`) or a clip (`video`). Returns a job id to ask `media_job` about.
#[tauri::command]
fn media_make(kind: String, prompt: String, shape: Option<String>, seconds: Option<u32>, checkpoint: Option<String>) -> Result<String, String> {
    let kind = match kind.as_str() {
        "image" => comfy::Kind::Image,
        "video" => comfy::Kind::Video,
        _ => return Err("Ask for an image or a video.".into()),
    };
    if prompt.trim().is_empty() {
        return Err("Describe what to make.".into());
    }
    Ok(comfy::start_job(comfy::Request { kind, prompt, shape: comfy::Shape::parse(shape.as_deref().unwrap_or("wide")), seconds: seconds.unwrap_or(3), checkpoint: checkpoint.unwrap_or_default(), owner: String::new() }))
}

#[tauri::command]
fn media_job(id: String) -> MediaJob {
    media_job_of(comfy::job_state(&id))
}

#[tauri::command]
fn media_cancel(id: String) {
    comfy::cancel_job(&id);
}

/// Read back a picture or clip ezCLI saved, to show it.
#[tauri::command]
async fn media_read(path: String) -> Result<MediaFile, String> {
    use base64::Engine;
    tauri::async_runtime::spawn_blocking(move || {
        if !comfy::saved_file(&path) {
            return Err("That is not a file ezCLI made.".to_string());
        }
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let mime = comfy::mime(&path).to_string();
        let data_url = format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes));
        Ok(MediaFile { path, mime, data_url })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn detect_system_profile() -> system_profile::SystemProfile {
    system_profile::detect()
}

/// GPU memory in use right now (NVIDIA only). Asks `nvidia-smi`, so it runs off the UI thread.
#[tauri::command]
async fn gpu_memory() -> Option<system_profile::GpuMemory> {
    tauri::async_runtime::spawn_blocking(system_profile::gpu_memory).await.ok().flatten()
}

/// Scan local transcript stores off the command thread, then hold recognized
/// conversations in memory under opaque ids for the picker.
#[tauri::command]
async fn list_imports(state: State<'_, AppState>) -> Result<import::ImportCatalog, String> {
    let discovery = tauri::async_runtime::spawn_blocking(import::discover)
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    state.imports.replace(discovery.entries);
    Ok(discovery.catalog)
}

/// Real token and plan-limit usage for a session, from the CLI's own files.
#[tauri::command]
async fn session_usage(agent_id: String, session_id: String) -> Option<usage_live::LiveUsage> {
    tauri::async_runtime::spawn_blocking(move || usage_live::read(&agent_id, &session_id)).await.ok().flatten()
}

/// New conversation events for the chat view, read from the CLI's own session file.
#[tauri::command]
async fn chat_feed(agent_id: String, session_id: String, offset: u64, since_ms: Option<u64>, cwd: Option<String>) -> Option<chat_feed::ChatPage> {
    tauri::async_runtime::spawn_blocking(move || chat_feed::read(&agent_id, &session_id, offset, since_ms.unwrap_or(0), cwd.as_deref())).await.ok().flatten()
}

/// Whether the chat view can read this agent's conversation.
/// Search the web and read the top pages for `query`, as one block of text for a model that has no web access.
#[tauri::command]
async fn web_context(query: String, today: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || web_context::context_for(&query, &today)).await.ok().flatten()
}

/// One LM Studio action from the Models panel (list, load, unload, server). See `lmstudio::build_args`.
#[tauri::command]
async fn lms_action(action: String, model: Option<String>, gpu: Option<String>, context: Option<u32>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || lmstudio::run(&action, model.as_deref(), gpu.as_deref(), context))
        .await
        .map_err(|e| e.to_string())?
}

/// Look for model files (GGUF) on this PC and remember them as the "Local models" catalog, so a session can
/// start from one. `deep` also searches whole drives.
#[tauri::command]
async fn local_models_scan(folders: Vec<String>, deep: bool, state: State<'_, AppState>) -> Result<Vec<local_models::Found>, String> {
    local_models::set_extra(&folders);
    let found = tauri::async_runtime::spawn_blocking(move || local_models::scan(deep)).await.map_err(|e| e.to_string())?;
    // only files llama.cpp can load can be started; unreadable ones are returned for the list, with their reason
    state.catalogs.lock_ok().insert("gguf".to_string(), found.iter().filter(|f| f.usable()).map(|f| f.path.clone()).collect());
    Ok(found)
}

/// Search Hugging Face for GGUF models.
#[tauri::command]
async fn hub_search(query: String) -> Result<Vec<hub::Repo>, String> {
    tauri::async_runtime::spawn_blocking(move || hub::search(&query)).await.map_err(|e| e.to_string())?
}

/// The downloadable model files of one Hugging Face repo.
#[tauri::command]
async fn hub_files(repo: String) -> Result<Vec<hub::RepoFile>, String> {
    tauri::async_runtime::spawn_blocking(move || hub::files(&repo)).await.map_err(|e| e.to_string())?
}

/// Start downloading one model file; progress arrives as `model-download` events.
#[tauri::command]
fn hub_download(app: tauri::AppHandle, repo: String, file: String, size: u64, sha256: String, dir: Option<String>) -> Result<String, String> {
    hub::download_model(app, repo, file, size, sha256, dir)
}

/// The latest state of every download, so the screen can ask instead of relying on events alone.
#[tauri::command]
fn hub_status() -> Vec<hub::Progress> {
    hub::status()
}

/// The folder models are saved in unless the user picks another.
#[tauri::command]
fn hub_default_dir() -> String {
    hub::models_dir().to_string_lossy().into_owned()
}

#[tauri::command]
fn hub_cancel(key: String) {
    hub::cancel(&key)
}

/// Is llama.cpp (the program that runs model files) installed, and what would the installer fetch?
#[tauri::command]
fn llama_status() -> hub::LlamaStatus {
    hub::llama_status()
}

/// Install llama.cpp from its official release; progress arrives as `model-download` events with key `llama.cpp`.
#[tauri::command]
fn llama_install(app: tauri::AppHandle, cpu_only: Option<bool>) -> Result<String, String> {
    hub::install_llama(app, cpu_only.unwrap_or(false))
}

/// The newest llama.cpp release that has a build for this PC, for the Update button.
#[tauri::command]
async fn llama_latest(cpu_only: Option<bool>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || hub::latest_llama(cpu_only.unwrap_or(false))).await.map_err(|e| e.to_string())?
}

/// Delete one model file from this PC. The Models panel calls this only after you confirm that exact file.
#[tauri::command]
async fn model_delete(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || hub::delete_model(&path)).await.map_err(|e| e.to_string())?
}

/// The skills on this PC (name and one-line description), for local models.
#[tauri::command]
fn local_skills() -> Vec<local_tools::Skill> {
    local_tools::list_skills()
}

/// The text of one skill, by name.
#[tauri::command]
fn local_skill_text(name: String) -> Option<(String, String)> {
    local_tools::read_skill(&name)
}

/// Run one PowerShell command and return what it printed. The chat calls this only after the user clicks
/// Run on that exact command.
/// Try PC control on this machine and report what works (one screenshot; no click or keystroke is sent).
#[tauri::command]
async fn pc_selftest() -> pc_control::SelfTest {
    tauri::async_runtime::spawn_blocking(pc_control::selftest).await.unwrap_or_else(|_| pc_control::SelfTest {
        platform: std::env::consts::OS.to_string(),
        screenshot: pc_control::Check { ok: false, detail: "The test stopped unexpectedly.".into() },
        input: pc_control::Check { ok: false, detail: "The test stopped unexpectedly.".into() },
    })
}

/// A folder's entries, for a local model the user allowed to look. Called only after a click on that exact path.
#[tauri::command]
async fn pc_list(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || local_tools::list_dir(&path)).await.map_err(|e| e.to_string())?
}

/// A text file's contents, for a local model the user allowed to look. Called only after a click on that exact path.
#[tauri::command]
async fn pc_read(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || local_tools::read_text(&path)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn run_approved_command(command: String, cwd: String) -> local_tools::CommandResult {
    tauri::async_runtime::spawn_blocking(move || local_tools::run_command(&command, &cwd, 60)).await.unwrap_or_default()
}

/// Add a folder or file to the knowledge index (see `rag`). Called only after the user picks the path.
#[tauri::command]
async fn rag_add(path: String) -> Result<rag::AddReport, String> {
    tauri::async_runtime::spawn_blocking(move || rag::add(&path)).await.map_err(|e| e.to_string())?
}

/// The files in the knowledge index.
#[tauri::command]
async fn rag_sources() -> Vec<rag::Source> {
    tauri::async_runtime::spawn_blocking(rag::sources).await.unwrap_or_default()
}

/// Forget one file, or every indexed file under a folder. Returns how many files were removed.
#[tauri::command]
async fn rag_remove(path: String) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || rag::remove(&path)).await.map_err(|e| e.to_string())?
}

/// Empty the knowledge index.
#[tauri::command]
async fn rag_clear() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(rag::clear).await.map_err(|e| e.to_string())?
}

/// The best passages from the knowledge index for a question.
#[tauri::command]
async fn rag_search(query: String, limit: Option<usize>) -> Vec<rag::Hit> {
    tauri::async_runtime::spawn_blocking(move || rag::search(&query, limit.unwrap_or(4))).await.unwrap_or_default()
}

#[tauri::command]
fn chat_feed_supported(agent_id: String) -> bool {
    chat_feed::supported(&agent_id)
}

/// Does the CLI still have a stored conversation with this id?
#[tauri::command]
async fn provider_session_exists(agent_id: String, session_id: String) -> bool {
    tauri::async_runtime::spawn_blocking(move || import::provider_session_exists(&agent_id, &session_id))
        .await
        .unwrap_or(false)
}

/// Codex chooses its own session id; read it back so the tab can be resumed.
#[tauri::command]
async fn find_provider_session(agent_id: String, cwd: String, since_ms: u64, exclude: Option<Vec<String>>) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || match agent_id.as_str() {
        "codex" => import::find_codex_session(&cwd, since_ms),
        "opencode" | "deepseek" => usage_live::find_opencode_session(&cwd, since_ms, &exclude.unwrap_or_default()),
        _ => None,
    })
        .await
        .ok()
        .flatten()
}

/// Return only a conversation discovered by the immediately preceding scan;
/// callers cannot use this command as an arbitrary local-file reader.
#[tauri::command]
async fn read_imported_chat(id: String, state: State<'_, AppState>) -> Result<import::ImportConversation, String> {
    let entry = state
        .imports
        .get(&id)
        .ok_or_else(|| "Import is no longer available. Refresh local chats and try again.".to_string())?;
    tauri::async_runtime::spawn_blocking(move || import::read(&entry))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Revoke PC control for a PTY. Granting happens only through
/// `start_session(pc_control: true)`, because the CLI must be launched with
/// the MCP server attached for the grant to mean anything.
#[tauri::command]
fn set_pc_control(
    session_id: String,
    enabled: bool,
    state: State<AppState>,
    mcp: State<Arc<mcp_server::McpServer>>,
) -> Result<bool, String> {
    if enabled {
        return Err("Turn PC control on by relaunching the session with it.".into());
    }
    detach_pc_control(&state, &mcp, &session_id);
    Ok(false)
}

/// The one guard every native PC-control action must call. Both conditions are
/// required: an explicit user grant AND a still-running process. The second
/// check is what makes revocation hold when the frontend can't revoke (webview
/// reload or crash), because a dead or killed PTY is never "live".
fn pc_control_allowed(state: &AppState, session_id: &str) -> bool {
    state.pc_control.allowed(session_id) && state.sessions.is_live(session_id)
}

/// Save an image pasted into the composer and return its local path.
#[tauri::command]
fn save_pasted_image(data: String, mime: String, workspace: Option<String>) -> Result<String, String> {
    media::save_pasted_image(&data, &mime, workspace.as_deref())
}

/// Copy an attachment into the session folder for CLIs that only read there.
#[tauri::command]
fn stage_attachment(path: String, workspace: String) -> Result<String, String> {
    media::stage_into_workspace(&path, &workspace)
}

/// Sample still frames from a local video with the user's ffmpeg. Runs off
/// the command thread because ffmpeg can take a few seconds.
#[tauri::command]
async fn extract_video_frames(
    path: String,
    count: Option<u32>,
    workspace: Option<String>,
) -> Result<media::VideoFrames, String> {
    tauri::async_runtime::spawn_blocking(move || media::extract_video_frames(&path, count.unwrap_or(6), workspace.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_targets() -> Vec<open_in::OpenTarget> {
    open_in::detect()
}

/// Is Gemini CLI set up to run with an API key on this PC?
#[tauri::command]
fn gemini_status() -> gemini_auth::GeminiStatus {
    gemini_auth::status()
}

/// Store the user's own Gemini API key and switch Gemini CLI to API-key auth.
#[tauri::command]
fn gemini_connect(key: String) -> Result<gemini_auth::GeminiStatus, String> {
    gemini_auth::connect(&key)
}

/// Remove the stored Gemini API key.
#[tauri::command]
fn gemini_disconnect() -> Result<gemini_auth::GeminiStatus, String> {
    gemini_auth::disconnect()
}

#[tauri::command]
fn open_in(target: String, path: String) -> Result<(), String> {
    open_in::open(&target, &path).map_err(|e| e.to_string())
}

/// How many sessions still have a live process. The window's close guard
/// asks this before quitting so it never kills work without a prompt.
#[tauri::command]
fn running_sessions(state: State<AppState>) -> usize {
    state.sessions.live_count()
}

/// A sensible default working folder for a new session. The process cwd
/// comes from wherever the installer launched the exe (Program Files on
/// Windows), so we only trust it when it is clearly a user folder.
fn default_start_dir() -> String {
    let home = dirs::home_dir();

    if let Ok(cwd) = std::env::current_dir() {
        let cwd_s = cwd.to_string_lossy().to_lowercase();
        let looks_like_install =
            cwd_s.contains("program files")
                || cwd_s.contains("programdata")
                || cwd_s.contains("appdata")
                || cwd_s.contains("system32")
                || cwd_s.ends_with("\\ezcli")
                || cwd_s.ends_with("/ezcli");
        if !looks_like_install {
            if let Some(h) = &home {
                // Trust the cwd when it is inside the user's home tree.
                if cwd.starts_with(h) {
                    return cwd.to_string_lossy().into_owned();
                }
            }
        }
    }

    home.map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| {
            std::env::current_dir()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
}

/// Resolve the editable agents.json location.
///
/// We embed a copy at compile time and, on first run, write it to
/// `~/.ezcli/agents.json` so the user can edit it without touching
/// the installed program files.
fn resolve_agents_path() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let config_dir = home.join(".ezcli");
    let config_file = config_dir.join("agents.json");
    if !config_file.exists() {
        let _ = std::fs::create_dir_all(&config_dir);
        let default = agents::BUILTIN;
        let _ = std::fs::write(&config_file, default);
    }
    config_file
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let agents_path = resolve_agents_path();
    let loaded = agents::load_agents(&agents_path).unwrap_or_else(|e| {
        eprintln!("agents.json load error: {}", e);
        Vec::new()
    });

    tauri::Builder::default()
        // A second launch (for example "Open in ezCLI" from VS Code) hands its
        // folder to the running app instead of starting another copy.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
            if let Some(folder) = features::folder_arg(argv.into_iter().skip(1)) {
                let _ = app.emit_to("main", "open-folder", folder);
            }
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            agents: Mutex::new(loaded),
            agents_path,
            sessions: Arc::new(SessionStore::new()),
            imports: import::ImportStore::default(),
            pc_control: pc_control::PcControlStore::default(),
            catalogs: Mutex::new(Default::default()),
        })
        .manage(remote::Remote::default())
        .manage(features::Handoffs::default())
        .manage(Arc::new(group::GroupRuns::default()))
        .manage(Arc::new(install::InstallRuns::default()))
        .on_window_event(|window, event| {
            winstate::on_event(window.app_handle(), window.label(), event);
        })
        .setup(|app| {
            // The main window starts hidden; put it back where it was and show it
            // before anything below can fail.
            winstate::restore_and_show(app.handle());
            // Stale per-session config files from a crashed run hold dead tokens.
            let _ = std::fs::remove_dir_all(mcp_config_dir());
            std::thread::spawn(media::prune_old_attachments);
            std::thread::spawn(transcripts::prune);
            tray::install(app)?;
            {
                use tauri::Emitter;
                let made = app.handle().clone();
                comfy::on_made(Box::new(move |path, prompt, owner| {
                    let _ = made.emit("media-made", serde_json::json!({ "path": path, "prompt": prompt, "mime": comfy::mime(path), "pty": owner }));
                }));
            }
            let handle = app.handle().clone();
            let server = mcp_server::McpServer::start(mcp_server::Hooks {
                allowed: Box::new(move |pty_id| pc_control_allowed(&handle.state::<AppState>(), pty_id)),
                screenshot: Box::new(capture::primary_screen),
                control: Box::new(input::perform),
                browser: {
                    let handle = app.handle().clone();
                    Box::new(move |cmd| browser::run(&handle, cmd))
                },
            })?;
            app.manage(server);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open_agent_browser,
            agent_browser_follow,
            web_read,
            lms_action,
            local_models_scan,
            hub_search,
            hub_files,
            hub_download,
            hub_status,
            hub_default_dir,
            hub_cancel,
            llama_status,
            llama_install,
            llama_latest,
            model_delete,
            graphify::graphify_status,
            graphify::graphify_plan,
            graphify::graphify_run,
            graphify::graphify_open,
            graphify::graph_reload_open,
            graphify::graphify_auto,
            graphify::brain_status,
            graphify::brain_vault_plan,
            graphify::brain_vault_run,
            graphify::brain_run,
            graphify::brain_open,
            list_agents,
            reload_agents,
            start_session,
            send_input,
            resize_session,
            kill_session,
            list_dir,
            read_file,
            git_status,
            git_diff,
            detect_backends,
            detect_system_profile,
            voicestudio_status,
            studio_info,
            studio_install,
            studio_model,
            studio_start,
            media_make,
            media_job,
            media_cancel,
            media_read,
            gpu_memory,
            agent_models,
            list_imports,
            read_imported_chat,
            find_provider_session,
            provider_session_exists,
            session_usage,
            chat_feed,
            chat_feed_supported,
            web_context,
            local_skills,
            local_skill_text,
            run_approved_command,
            pc_list,
            pc_selftest,
            pc_read,
            rag_add,
            rag_sources,
            rag_remove,
            rag_clear,
            rag_search,
            gemini_status,
            gemini_connect,
            gemini_disconnect,
            set_pc_control,
            open_targets,
            open_in,
            running_sessions,
            save_pasted_image,
            stage_attachment,
            extract_video_frames,
            features::write_text_file,
            features::save_transcript,
            features::list_saved_sessions,
            features::search_transcripts,
            features::read_transcript,
            features::delete_transcript,
            features::clear_transcripts,
            features::health_report,
            features::git_stage,
            features::git_unstage,
            features::git_discard,
            features::git_commit,
            features::check_update,
            features::download_update,
            features::install_update,
            features::remote_status,
            features::remote_start,
            features::remote_stop,
            features::remote_allow_input,
            features::remote_set_sessions,
            features::pty_tail,
            features::stash_handoff,
            features::take_handoff,
            features::open_window,
            features::open_web_chat,
            features::notify,
            features::dictate,
            features::launch_folder,
            features::group_turn,
            features::team_save,
            features::team_load,
            features::team_delete,
            features::group_cancel,
            features::install_agent,
            features::cancel_install
        ])
        .build(tauri::generate_context!())
        .expect("ezCLI failed to launch")
        .run(|_, event| {
            // ezCLI's own ComfyUI must not outlive it
            if let tauri::RunEvent::Exit = event {
                studio::stop();
                agy_mcp::detach_all();
            }
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn standalone_is_only_passed_when_the_help_lists_it() {
        assert!(super::help_lists_standalone("Options:\n  --standalone  run with a private server\n  --server <url>"));
        assert!(super::help_lists_standalone("  [--standalone, --server]"));
        assert!(!super::help_lists_standalone("Options:\n  --server <url>\n  --standalone-ish"));
        assert!(!super::help_lists_standalone(""));
    }

    use super::*;

    #[test]
    fn mcp_urls_must_be_http_or_https() {
        assert!(validate_mcp_url("https://strata.klavis.ai/mcp/abc").is_ok());
        assert!(validate_mcp_url("http://127.0.0.1:8080").is_ok());
        assert!(validate_mcp_url("file:///etc/passwd").is_err());
        assert!(validate_mcp_url("javascript:alert(1)").is_err());
        assert!(validate_mcp_url("not a url").is_err());
    }

    #[test]
    fn connector_names_slugify_safely_and_never_collide() {
        let mut taken = std::collections::HashSet::new();
        assert_eq!(slugify_connector_name("Strata", 0, &mut taken), "strata");
        // A second connector that slugifies to the same thing gets a
        // disambiguating suffix instead of silently overwriting the first.
        assert_eq!(slugify_connector_name("STRATA!!", 1, &mut taken), "strata_2");
        // Dots/quotes/spaces (JSON-key and `-c mcp_servers.<name>.url=`
        // unsafe) are replaced, not passed through.
        assert_eq!(slugify_connector_name("My Notion.Server \"x\"", 2, &mut taken), "my_notion_server_x");
        // A name that's entirely unsafe characters still produces something
        // non-empty and unique rather than an empty/colliding key.
        assert_eq!(slugify_connector_name("!!!", 3, &mut taken), "connector3");
        assert_eq!(slugify_connector_name("!!!", 4, &mut taken), "connector4");
    }

    /// The VoiceStudio connector reaches each agent in the form VoiceStudio's own setup guide gives
    /// (docs/mcp.md: Codex `url = "http://127.0.0.1:3900/mcp/"`, any Streamable HTTP client the same URL).
    #[test]
    fn the_voicestudio_connector_is_attached_in_the_form_voicestudio_documents() {
        let url = voicestudio::mcp_url(voicestudio::DEFAULT_PORT);
        assert!(validate_mcp_url(&url).is_ok());
        let mut taken = std::collections::HashSet::new();
        let slug = slugify_connector_name("VoiceStudio", 0, &mut taken);
        assert_eq!(slug, "voicestudio");
        let entries = vec![McpEntry { name: &slug, url: &url, shown_as: "VoiceStudio" }];

        let (args, shown, _) = mcp_attach_args(agents::McpStyle::Codex, "vs1", &entries).unwrap();
        assert_eq!(args, vec!["-c", "mcp_servers.voicestudio.url=http://127.0.0.1:3900/mcp/"]);
        assert!(shown.iter().any(|s| s.contains("<VoiceStudio>")));

        let (_, _, env) = mcp_attach_args(agents::McpStyle::OpenCode, "vs1", &entries).unwrap();
        let cfg: serde_json::Value = serde_json::from_str(&env[0].1).unwrap();
        assert_eq!(cfg["mcp"]["voicestudio"]["url"], "http://127.0.0.1:3900/mcp/");
        assert_eq!(cfg["mcp"]["voicestudio"]["type"], "remote");
    }

    #[test]
    fn mcp_attach_args_merges_several_entries_per_style() {
        let entries = vec![
            McpEntry { name: "ezcli", url: "http://127.0.0.1:1/mcp/tok", shown_as: "ezcli PC control" },
            McpEntry { name: "strata", url: "https://strata.klavis.ai/mcp/xyz", shown_as: "Strata" },
        ];

        // Codex: one -c pair per entry, both present, URLs redacted in `shown`.
        let (args, shown, env) = mcp_attach_args(agents::McpStyle::Codex, "p1", &entries).unwrap();
        assert!(env.is_empty());
        assert_eq!(args, vec!["-c", "mcp_servers.ezcli.url=http://127.0.0.1:1/mcp/tok", "-c", "mcp_servers.strata.url=https://strata.klavis.ai/mcp/xyz"]);
        assert!(shown.iter().any(|s| s.contains("<ezcli PC control>")));
        assert!(shown.iter().any(|s| s.contains("<Strata>")));
        assert!(!shown.iter().any(|s| s.contains("127.0.0.1") || s.contains("klavis")));

        // OpenCode: one env var holding both servers.
        let (args, shown, env) = mcp_attach_args(agents::McpStyle::OpenCode, "p1", &entries).unwrap();
        assert!(args.is_empty() && shown.is_empty());
        assert_eq!(env.len(), 1);
        assert_eq!(env[0].0, "OPENCODE_CONFIG_CONTENT");
        let v: serde_json::Value = serde_json::from_str(&env[0].1).unwrap();
        assert_eq!(v["mcp"]["ezcli"]["url"], "http://127.0.0.1:1/mcp/tok");
        assert_eq!(v["mcp"]["strata"]["url"], "https://strata.klavis.ai/mcp/xyz");

        // No entries at all -> nothing attached, no file written.
        let (args, shown, env) = mcp_attach_args(agents::McpStyle::Codex, "p1", &[]).unwrap();
        assert!(args.is_empty() && shown.is_empty() && env.is_empty());
    }

    /// Opt-in: asks the installed OpenCode for its live model list. Free (no
    /// model is called), but needs opencode on PATH and network access.
    /// `scripts\test-rust.ps1 --ignored --nocapture real_opencode`
    #[test]
    #[ignore = "runs the installed opencode CLI"]
    fn real_opencode_catalog_lists_free_models() {
        let resolved = agents::resolve_command("opencode").expect("opencode on PATH");
        let out = run_catalog(&resolved, &["models".to_string()]).unwrap();
        let list = agents::parse_catalog(&out);
        eprintln!("{} models via {resolved}: {:?}", list.len(), list);
        assert!(!list.is_empty());
    }

    /// Opt-in: reads Ollama's public cloud catalog. It does not install
    /// Ollama, sign in, call a model, or use a credential.
    /// `scripts\test-rust.ps1 --ignored --nocapture real_ollama_cloud`
    #[test]
    #[ignore = "reads Ollama's public cloud model catalog"]
    fn real_ollama_cloud_catalog_lists_models() {
        let (curl, args) = ollama_cloud_catalog_command().expect("system curl");
        let out = run_catalog(&curl, &args).expect("public catalog request");
        let list = agents::parse_ollama_cloud_catalog(&out).expect("valid Ollama catalog");
        eprintln!("{} Ollama Cloud model aliases: {:?}", list.len(), list);
        assert!(!list.is_empty());
    }

    /// End to end through ezCLI's own launch path: the shipped Ollama Cloud
    /// agent definition, the live catalog, `build_argv` (which only accepts a
    /// catalog model), `launch_command`, and a real PTY. Needs Ollama installed
    /// and `ollama signin` done by the user. It spends Cloud usage, so it is
    /// deliberately double-gated and requires an explicit model choice:
    /// `$env:EZCLI_LIVE_OLLAMA_TEST='1'; $env:EZCLI_OLLAMA_TEST_MODEL='<alias>'`
    /// `scripts\test-rust.ps1 --ignored --nocapture live_ollama_cloud`
    #[test]
    #[ignore = "spends Ollama Cloud usage; needs ollama installed and signed in"]
    fn live_ollama_cloud_answers_through_the_ezcli_launch_path() {
        use portable_pty::{native_pty_system, CommandBuilder, PtySize};
        use std::io::Read;

        assert_eq!(
            std::env::var("EZCLI_LIVE_OLLAMA_TEST").as_deref(),
            Ok("1"),
            "set EZCLI_LIVE_OLLAMA_TEST=1 only when you approve Cloud usage"
        );
        let requested_model = std::env::var("EZCLI_OLLAMA_TEST_MODEL")
            .expect("set EZCLI_OLLAMA_TEST_MODEL to one model shown by the live catalog");

        let builtin: serde_json::Value = serde_json::from_str(agents::BUILTIN).unwrap();
        let entry = builtin["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == "ollama-cloud")
            .expect("ollama-cloud in agents.json")
            .clone();
        let agent: agents::AgentDef = serde_json::from_value(entry).unwrap();

        let (curl, args) = ollama_cloud_catalog_command().expect("system curl");
        let catalog = agents::parse_ollama_cloud_catalog(&run_catalog(&curl, &args).unwrap()).unwrap();
        assert!(
            catalog.contains(&requested_model),
            "requested model {requested_model:?} was not in the live catalog"
        );
        let model = requested_model;

        let mut argv = agents::build_argv(&agent, "default", &model, "default", Some(&catalog));
        assert_eq!(argv, vec!["run".to_string(), model.clone()], "launch args come from config + catalog");
        argv.push("Reply with exactly EZCLI_OLLAMA_OK and nothing else.".into());

        let resolved = agents::resolve_command("ollama").expect("ollama on PATH");
        let launch = agents::launch_command(&resolved, &argv).expect("safe Ollama launch command");
        let pair = native_pty_system()
            .openpty(PtySize { rows: 30, cols: 140, pixel_width: 0, pixel_height: 0 })
            .unwrap();
        let mut cmd = CommandBuilder::new(&launch.program);
        cmd.args(&launch.args);
        cmd.env("PATH", agents::effective_path());
        let mut child = pair.slave.spawn_command(cmd).unwrap();
        let mut killer = child.clone_killer();
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().unwrap();
        let out = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            while let Ok(n) = reader.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            String::from_utf8_lossy(&buf).into_owned()
        });
        // Watchdog: a hung remote call must not hang the test run forever.
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = std::sync::Arc::clone(&done);
        std::thread::spawn(move || {
            for _ in 0..180 {
                std::thread::sleep(std::time::Duration::from_secs(1));
                if flag.load(std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
            }
            let _ = killer.kill();
        });
        let status = child.wait().unwrap();
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        drop(pair.master);
        let text = out.join().unwrap();
        eprintln!("model={model} exit={}\n--- output ---\n{}", status.exit_code(), text.trim());
        assert!(text.contains("EZCLI_OLLAMA_OK"), "the cloud model did not answer");
    }
}
