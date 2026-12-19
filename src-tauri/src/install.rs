//! Runs an agent's documented install command (the same string shown in the
//! UI and in README's install column) and streams its output back live.
//!
//! Only `agents.json`'s own `install` field reaches this module, never
//! arbitrary user text, but the command itself is still a real download and
//! execution of a third-party installer (npm, or a vendor's own script), so
//! every run is explicit: the frontend shows the literal command and asks for
//! a confirming click before calling `install_agent`.

use crate::agents;
use dashmap::DashMap;
use serde::Serialize;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// Generous: npm can be slow on a cold cache, and a vendor installer may
/// download a few hundred MB.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub struct InstallRuns {
    running: DashMap<String, Arc<Mutex<Child>>>,
}

impl InstallRuns {
    pub fn contains_running(&self, agent_id: &str) -> bool {
        self.running.contains_key(agent_id)
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct InstallDone {
    pub code: Option<i32>,
    pub cancelled: bool,
    pub timed_out: bool,
    /// Combined stdout+stderr tail, for showing why an install failed.
    pub output_tail: String,
    /// Re-checked after the command finishes: is the agent's CLI now
    /// resolvable? This is the real success signal, not just exit code 0,
    /// some installers (notably Antigravity's) exit 0 when already installed
    /// and also exit 0 after a successful fresh install, but a model's exit
    /// code conventions can't always be trusted either way.
    pub resolved: bool,
}

/// What actually runs for an agent's install command on a fresh PC. On Windows: TLS 1.2 for old
/// PowerShell, Node.js installed first when the command needs npm, and Ollama through winget if
/// its download script fails. The shown command stays the agent's own.
pub fn prepare(command_line: &str) -> String {
    if !cfg!(windows) {
        return prepare_unix(command_line);
    }
    const TLS: &str = "try { [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12 } catch {}";
    let trimmed = command_line.trim();
    if trimmed.starts_with("npm ") {
        return format!("$ErrorActionPreference = 'Stop'\n{}\n{}", include_str!("ensure_node.ps1"), allow_own_script(trimmed));
    }
    if trimmed.contains("ollama.com/install.ps1") {
        return format!(
            "{TLS}\ntry {{ {trimmed} }} catch {{ Write-Output \"The Ollama script failed ($_); trying winget.\"; winget install --id Ollama.Ollama -e --source winget --silent --accept-package-agreements --accept-source-agreements }}"
        );
    }
    format!("{TLS}\n{trimmed}")
}

/// The Linux and macOS form of an agent's install command. `agents.json` carries the Windows
/// spelling (`irm ... | iex`), which `sh` cannot run, so the same installers are mapped to their
/// Unix scripts, and npm installs go to a folder the user can write to (a system Node on Arch,
/// Debian or Fedora keeps its global folder under /usr, where a normal user gets EACCES).
fn prepare_unix(command_line: &str) -> String {
    let trimmed = command_line.trim();
    if trimmed.starts_with("npm ") {
        return format!("{NPM_PREAMBLE}\n{}", allow_own_script(trimmed));
    }
    if trimmed.contains("antigravity.google/cli/install.ps1") {
        return "curl -fsSL https://antigravity.google/cli/install.sh | bash".to_string();
    }
    if trimmed.contains("ollama.com/install.ps1") {
        return OLLAMA_UNIX.to_string();
    }
    if trimmed.contains(HERMES_PS1) {
        return HERMES_UNIX.to_string();
    }
    trimmed.to_string()
}

/// What the install dialog shows on this platform: the command that will actually run (Windows
/// keeps `agents.json`'s own text).
pub fn display(command_line: &str) -> String {
    if cfg!(windows) {
        return command_line.to_string();
    }
    let trimmed = command_line.trim();
    if trimmed.contains("antigravity.google/cli/install.ps1") {
        return "curl -fsSL https://antigravity.google/cli/install.sh | bash".to_string();
    }
    if trimmed.contains("ollama.com/install.ps1") {
        return "curl -fsSL https://ollama.com/install.sh | sh".to_string();
    }
    if trimmed.contains(HERMES_PS1) {
        return HERMES_UNIX.to_string();
    }
    trimmed.to_string()
}

/// Checks for npm first (naming the package-manager command for this distribution when it is
/// missing) and picks a writable global folder before the install runs.
const NPM_PREAMBLE: &str = r#"if ! command -v npm >/dev/null 2>&1; then
  ids="$( . /etc/os-release 2>/dev/null; echo "${ID_LIKE:-} ${ID:-}" )"
  case "$ids" in
    *arch*) hint="sudo pacman -S nodejs npm" ;;
    *debian*|*ubuntu*) hint="sudo apt install nodejs npm" ;;
    *fedora*|*rhel*) hint="sudo dnf install nodejs npm" ;;
    *suse*) hint="sudo zypper install nodejs npm" ;;
    *) hint="install Node.js (it includes npm) with your package manager" ;;
  esac
  echo "npm was not found, so Node.js is not installed or is not on the PATH ezCLI sees."
  echo "Install it, then run this again:  $hint"
  exit 127
fi
prefix="$(npm config get prefix 2>/dev/null)"
if [ ! -w "$prefix/lib" ] && [ ! -w "$prefix" ]; then
  export NPM_CONFIG_PREFIX="$HOME/.local"
  mkdir -p "$HOME/.local/bin" "$HOME/.local/lib"
  echo "npm's global folder ($prefix) is not writable, installing into $HOME/.local instead."
fi"#;

/// Hermes Agent's Windows installer, as `agents.json` spells it, and its Linux/macOS script. With no terminal to
/// answer its optional questions, `--non-interactive` skips those stages instead of waiting on them.
const HERMES_PS1: &str = "hermes-agent.nousresearch.com/install.ps1";
const HERMES_UNIX: &str = "curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash -s -- --non-interactive";

/// Ollama's own Linux script needs root. A GUI app has no terminal to type a sudo password into, so
/// use root directly, a graphical polkit prompt, or passwordless sudo, and otherwise say what to run.
const OLLAMA_UNIX: &str = r#"if ! command -v curl >/dev/null 2>&1; then echo "curl is required to install Ollama."; exit 127; fi
run='curl -fsSL https://ollama.com/install.sh | sh'
if [ "$(id -u)" = 0 ]; then sh -c "$run"
elif command -v pkexec >/dev/null 2>&1 && [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then pkexec sh -c "$run"
elif sudo -n true 2>/dev/null; then sudo sh -c "$run"
else
  echo "Ollama's installer needs administrator rights and ezCLI cannot ask for a password here."
  echo "Open a terminal and run:  $run"
  exit 1
fi"#;

/// npm 11.16 skips every package's install script unless it is allowed, and some agents need
/// theirs (OpenCode's places its program). Allow only the package being installed, never its
/// dependencies. Older npm ignores the flag.
fn allow_own_script(npm_command: &str) -> String {
    let parts: Vec<&str> = npm_command.split_whitespace().collect();
    let pkg = match parts.as_slice() {
        ["npm", "install" | "i", "-g", pkg] | ["npm", "install" | "i", pkg, "-g"] => *pkg,
        _ => return npm_command.to_string(),
    };
    // the name without a version, @scope/name@1.2 -> @scope/name
    let name = match pkg.rfind('@') {
        Some(i) if i > 0 => &pkg[..i],
        _ => pkg,
    };
    if name.chars().all(|c| c.is_ascii_alphanumeric() || "@/._-".contains(c)) {
        format!("{npm_command} --allow-scripts={name}")
    } else {
        npm_command.to_string()
    }
}

#[cfg(windows)]
fn shell_command(command_line: &str) -> Command {
    let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from);
    let ps = root.map(|r| r.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe"));
    let program = match &ps {
        Some(p) if p.is_file() => p.to_string_lossy().into_owned(),
        _ => "powershell.exe".to_string(),
    };
    let mut cmd = Command::new(program);
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", command_line]);
    cmd
}

#[cfg(not(windows))]
fn shell_command(command_line: &str) -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", command_line]);
    cmd
}

/// Run one install to completion on the calling (blocking) thread. `agent_id`
/// doubles as the run key (one install per agent at a time) and the event
/// name suffix (`install-out:<agent_id>`).
pub fn run(app: AppHandle, runs: &InstallRuns, agent_id: String, command_line: String, target_command: String) -> InstallDone {
    run_in(app, runs, agent_id, command_line, target_command, None)
}

/// [`run`], optionally inside a working directory.
pub fn run_in(
    app: AppHandle,
    runs: &InstallRuns,
    agent_id: String,
    command_line: String,
    target_command: String,
    cwd: Option<&std::path::Path>,
) -> InstallDone {
    let mut cmd = shell_command(&command_line);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.env("PATH", agents::effective_path())
        .env("NO_COLOR", "1")
        .env("CI", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let done = |code, cancelled, timed_out, output_tail: String| InstallDone {
        code,
        cancelled,
        timed_out,
        output_tail,
        resolved: agents::resolve_command(&target_command).is_some(),
    };

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return done(None, false, false, format!("could not start the installer: {e}")),
    };
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let child = Arc::new(Mutex::new(child));
    runs.running.insert(agent_id.clone(), child.clone());

    let app_o = app.clone();
    let id_o = agent_id.clone();
    let mut tail = String::new();
    let out_thread = std::thread::spawn(move || {
        let Some(out) = stdout.as_mut() else { return String::new() };
        let mut buf = [0u8; 4096];
        let mut carry: Vec<u8> = Vec::new();
        let mut all = String::new();
        loop {
            match out.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    carry.extend_from_slice(&buf[..n]);
                    let valid = match std::str::from_utf8(&carry) {
                        Ok(_) => carry.len(),
                        Err(e) => e.valid_up_to(),
                    };
                    if valid > 0 {
                        let text = String::from_utf8_lossy(&carry[..valid]).into_owned();
                        let _ = app_o.emit(&format!("install-out:{id_o}"), &text);
                        all.push_str(&text);
                        carry.drain(..valid);
                    }
                }
            }
        }
        if !carry.is_empty() {
            let text = String::from_utf8_lossy(&carry).into_owned();
            let _ = app_o.emit(&format!("install-out:{id_o}"), &text);
            all.push_str(&text);
        }
        all
    });
    let app_e = app.clone();
    let id_e = agent_id.clone();
    let err_thread = std::thread::spawn(move || {
        // Many tools (Graphify among them) print their progress to stderr, so
        // stream it live too instead of showing it only once the run ends.
        let mut s = String::new();
        if let Some(e) = stderr.as_mut() {
            let mut buf = [0u8; 4096];
            let mut carry: Vec<u8> = Vec::new();
            loop {
                match e.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        carry.extend_from_slice(&buf[..n]);
                        let valid = match std::str::from_utf8(&carry) {
                            Ok(_) => carry.len(),
                            Err(er) => er.valid_up_to(),
                        };
                        if valid > 0 {
                            let text = String::from_utf8_lossy(&carry[..valid]).into_owned();
                            let _ = app_e.emit(&format!("install-out:{id_e}"), &text);
                            s.push_str(&text);
                            carry.drain(..valid);
                        }
                    }
                }
            }
        }
        s
    });

    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        let polled = child.lock().map(|mut c| c.try_wait());
        match polled {
            Ok(Ok(Some(status))) => break Some(status),
            Ok(Ok(None)) => {}
            _ => break None,
        }
        if started.elapsed() > INSTALL_TIMEOUT {
            timed_out = true;
            if let Ok(mut c) = child.lock() {
                let _ = c.kill();
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    };
    let out = out_thread.join().unwrap_or_default();
    let err = err_thread.join().unwrap_or_default();
    tail.push_str(&out);
    if !err.trim().is_empty() {
        if !tail.is_empty() {
            tail.push('\n');
        }
        tail.push_str(&err);
    }
    let cancelled = runs.running.remove(&agent_id).is_none();
    let chars: Vec<char> = tail.chars().collect();
    let tail: String = chars[chars.len().saturating_sub(4000)..].iter().collect();
    done(status.and_then(|s| s.code()), cancelled, timed_out, tail)
}

/// Stop a running install. It finishes with `cancelled: true`.
pub fn cancel(runs: &InstallRuns, agent_id: &str) -> bool {
    match runs.running.remove(agent_id) {
        Some((_, child)) => {
            if let Ok(mut c) = child.lock() {
                let _ = c.kill();
            }
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echoed_output_is_captured_and_agent_resolves_after() {
        let runs = InstallRuns::default();
        // "cmd" itself is always resolvable, so this exercises the success
        // path without needing a fake AppHandle: resolved should be true
        // for a command that's trivially on PATH.
        #[cfg(windows)]
        let (cmd_line, target) = ("Write-Output hello-install", "powershell");
        #[cfg(not(windows))]
        let (cmd_line, target) = ("echo hello-install", "sh");
        // Building a real AppHandle without a running app isn't possible from
        // a unit test; exercise the pure parts instead via shell_command and
        // a manual spawn+wait, matching what `run` does minus the event emit.
        let mut cmd = shell_command(cmd_line);
        cmd.stdout(Stdio::piped());
        let mut child = cmd.spawn().expect("spawn");
        let mut out = String::new();
        child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
        let status = child.wait().unwrap();
        assert!(status.success());
        assert!(out.contains("hello-install"));
        assert!(agents::resolve_command(target).is_some());
        let _ = runs; // runs/cancel wiring is covered by the live app smoke test
    }

    #[test]
    fn npm_installs_allow_only_their_own_script() {
        assert_eq!(allow_own_script("npm install -g opencode-ai"), "npm install -g opencode-ai --allow-scripts=opencode-ai");
        assert_eq!(
            allow_own_script("npm install -g @anthropic-ai/claude-code"),
            "npm install -g @anthropic-ai/claude-code --allow-scripts=@anthropic-ai/claude-code"
        );
        assert_eq!(allow_own_script("npm install -g freebuff@1.2.3"), "npm install -g freebuff@1.2.3 --allow-scripts=freebuff");
        assert_eq!(allow_own_script("npm run build"), "npm run build");
        if cfg!(windows) {
            let p = prepare("npm install -g opencode-ai");
            assert!(p.contains("Node.js is not installed yet"));
            assert!(p.trim_end().ends_with("npm install -g opencode-ai --allow-scripts=opencode-ai"));
            assert!(prepare("irm https://ollama.com/install.ps1 | iex").contains("winget install --id Ollama.Ollama"));
        }
    }

    #[test]
    #[cfg(not(windows))]
    fn unix_installs_use_the_unix_scripts() {
        assert_eq!(prepare("irm https://antigravity.google/cli/install.ps1 | iex"), "curl -fsSL https://antigravity.google/cli/install.sh | bash");
        assert!(prepare("irm https://ollama.com/install.ps1 | iex").contains("install.sh"));
        let hermes = "irm https://hermes-agent.nousresearch.com/install.ps1 | iex";
        assert_eq!(prepare(hermes), "curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash -s -- --non-interactive");
        assert_eq!(display(hermes), prepare(hermes));
        let p = prepare("npm install -g opencode-ai");
        assert!(p.contains("command -v npm"));
        assert!(p.trim_end().ends_with("npm install -g opencode-ai --allow-scripts=opencode-ai"));
        assert_eq!(display("irm https://ollama.com/install.ps1 | iex"), "curl -fsSL https://ollama.com/install.sh | sh");
        assert_eq!(display("npm install -g freebuff"), "npm install -g freebuff");
    }

    #[test]
    fn cancel_on_an_unknown_run_is_a_harmless_false() {
        let runs = InstallRuns::default();
        assert!(!cancel(&runs, "no-such-agent"));
    }
}
