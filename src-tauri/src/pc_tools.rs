//! Screenshots and input for PC control on Linux and macOS.
//!
//! Windows has its own implementation (GDI and SendInput in `capture.rs` / `input.rs`). Here the work is done by the
//! tools the system already has: `grim`, `maim`, `scrot` or `gnome-screenshot` for the screen, `xdotool` (X11) or
//! `ydotool` (Wayland) for the mouse and keyboard, `screencapture` and `cliclick` on macOS. Every command line is built
//! by a pure function (so it is unit-tested without a display) and run by one small executor. When a tool is missing
//! the error says which one to install.

use crate::input::{Action, Button};
use anyhow::{anyhow, bail, Result};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    Mac,
    Wayland,
    X11,
    Headless,
}

/// What kind of desktop this process runs under, from the environment.
pub fn session() -> Session {
    let set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    session_from(cfg!(target_os = "macos"), set("WAYLAND_DISPLAY"), set("DISPLAY"))
}

pub fn session_from(mac: bool, wayland: bool, x11: bool) -> Session {
    if mac {
        Session::Mac
    } else if wayland {
        Session::Wayland
    } else if x11 {
        Session::X11
    } else {
        Session::Headless
    }
}

fn have(tool: &str) -> bool {
    crate::agents::resolve_command(tool).is_some()
}

/* ------------------------------------------------------------------------------------------- screenshots */

/// One way to take a screenshot: a command line, and whether the PNG comes back on stdout or in a file named by the
/// `{FILE}` argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShotCmd {
    pub argv: Vec<String>,
    pub stdout: bool,
}

fn cmd(stdout: bool, argv: &[&str]) -> ShotCmd {
    ShotCmd { argv: argv.iter().map(|s| s.to_string()).collect(), stdout }
}

/// The screenshot tools worth trying on this kind of session, best first.
pub fn screenshot_candidates(session: Session) -> Vec<ShotCmd> {
    let wayland = [cmd(true, &["grim", "-"]), cmd(false, &["gnome-screenshot", "-f", "{FILE}"]), cmd(false, &["spectacle", "-b", "-n", "-o", "{FILE}"])];
    let x11 = [cmd(true, &["maim"]), cmd(false, &["scrot", "-o", "{FILE}"]), cmd(false, &["import", "-window", "root", "{FILE}"]), cmd(false, &["gnome-screenshot", "-f", "{FILE}"])];
    match session {
        Session::Mac => vec![cmd(false, &["screencapture", "-x", "-t", "png", "{FILE}"])],
        Session::Wayland => wayland.into_iter().chain(x11).collect(),
        Session::X11 => x11.into_iter().collect(),
        Session::Headless => Vec::new(),
    }
}

pub fn screenshot_install_hint(session: Session) -> &'static str {
    match session {
        Session::Mac => "macOS should have screencapture built in; check Screen Recording permission for ezCLI in System Settings > Privacy & Security.",
        Session::Wayland => "Install a screenshot tool: grim (wlroots compositors such as Sway or Hyprland), or gnome-screenshot (GNOME), or spectacle (KDE).",
        Session::X11 => "Install a screenshot tool: maim or scrot (for example `sudo pacman -S maim`, `sudo apt install maim`).",
        Session::Headless => "There is no desktop session (neither WAYLAND_DISPLAY nor DISPLAY is set), so there is no screen to capture.",
    }
}

const PNG_SIGNATURE: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Take a screenshot with the first tool that is installed and works. Returns the raw PNG bytes and the tool's name.
pub fn screenshot_png() -> Result<(Vec<u8>, String)> {
    let session = session();
    let mut tried: Vec<String> = Vec::new();
    for shot in screenshot_candidates(session) {
        let tool = shot.argv[0].clone();
        if !have(&tool) {
            continue;
        }
        let file = std::env::temp_dir().join(format!("ezcli-shot-{}-{}.png", std::process::id(), tried.len()));
        let argv: Vec<String> = shot.argv.iter().map(|a| a.replace("{FILE}", &file.to_string_lossy())).collect();
        let out = Command::new(&argv[0]).args(&argv[1..]).stdin(Stdio::null()).stderr(Stdio::piped()).output();
        let bytes = match out {
            Ok(o) if o.status.success() => {
                if shot.stdout {
                    o.stdout
                } else {
                    std::fs::read(&file).unwrap_or_default()
                }
            }
            Ok(o) => {
                tried.push(format!("{tool}: {}", String::from_utf8_lossy(&o.stderr).trim().lines().next().unwrap_or("failed")));
                let _ = std::fs::remove_file(&file);
                continue;
            }
            Err(e) => {
                tried.push(format!("{tool}: {e}"));
                continue;
            }
        };
        let _ = std::fs::remove_file(&file);
        if bytes.starts_with(PNG_SIGNATURE) {
            return Ok((bytes, tool));
        }
        tried.push(format!("{tool}: did not return a PNG"));
    }
    if tried.is_empty() {
        bail!("No screenshot tool is installed. {}", screenshot_install_hint(session));
    }
    bail!("Every screenshot tool failed ({}). {}", tried.join("; "), screenshot_install_hint(session))
}

/// Decode a PNG to packed 8-bit RGB, dropping any alpha and expanding grey or palette images.
pub fn decode_png_rgb(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf)?;
    let (w, h) = (info.width, info.height);
    let data = &buf[..info.buffer_size()];
    let rgb: Vec<u8> = match info.color_type {
        png::ColorType::Rgb => data.to_vec(),
        png::ColorType::Rgba => data.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|g| [*g, *g, *g]).collect(),
        png::ColorType::GrayscaleAlpha => data.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0]]).collect(),
        png::ColorType::Indexed => bail!("the screenshot used an indexed palette that was not expanded"),
    };
    if rgb.len() != (w as usize) * (h as usize) * 3 {
        bail!("the screenshot's size does not match its pixels");
    }
    Ok((rgb, w, h))
}

/// The primary screen as packed RGB (what `capture.rs` expects).
pub fn grab_primary_rgb() -> Result<(Vec<u8>, u32, u32)> {
    let (png, _tool) = screenshot_png()?;
    decode_png_rgb(&png)
}

/* ------------------------------------------------------------------------------------------------ input */

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Xdotool,
    Ydotool,
    Cliclick,
}

impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Backend::Xdotool => "xdotool",
            Backend::Ydotool => "ydotool",
            Backend::Cliclick => "cliclick",
        }
    }
}

pub fn input_install_hint(session: Session) -> &'static str {
    match session {
        Session::Mac => "Install cliclick (`brew install cliclick`) and allow ezCLI under System Settings > Privacy & Security > Accessibility.",
        Session::Wayland => "Install ydotool and start its daemon (ydotoold), or use an X11 session with xdotool.",
        Session::X11 => "Install xdotool (for example `sudo pacman -S xdotool`, `sudo apt install xdotool`).",
        Session::Headless => "There is no desktop session (neither WAYLAND_DISPLAY nor DISPLAY is set), so there is nothing to control.",
    }
}

/// Which tool will inject input here, given what is installed. `installed` answers "is this program on PATH".
pub fn choose_backend(session: Session, installed: &dyn Fn(&str) -> bool) -> Result<Backend> {
    let found = match session {
        Session::Mac => installed("cliclick").then_some(Backend::Cliclick),
        // On Wayland a plain X tool only reaches X applications, so the Wayland tool comes first
        Session::Wayland => installed("ydotool").then_some(Backend::Ydotool).or_else(|| installed("xdotool").then_some(Backend::Xdotool)),
        Session::X11 => installed("xdotool").then_some(Backend::Xdotool),
        Session::Headless => None,
    };
    found.ok_or_else(|| anyhow!("No input tool is available. {}", input_install_hint(session)))
}

/// xdotool's name for a key. Single characters and already-valid names pass through.
fn xdotool_key(name: &str) -> String {
    match name.trim().to_ascii_lowercase().as_str() {
        "enter" | "return" => "Return".into(),
        "esc" | "escape" => "Escape".into(),
        "tab" => "Tab".into(),
        "space" => "space".into(),
        "backspace" => "BackSpace".into(),
        "delete" | "del" => "Delete".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" | "pgup" => "Prior".into(),
        "pagedown" | "pgdn" => "Next".into(),
        "ctrl" | "control" => "ctrl".into(),
        "alt" => "alt".into(),
        "shift" => "shift".into(),
        "win" | "windows" | "super" | "meta" | "cmd" | "command" => "super".into(),
        other => other.to_string(),
    }
}

fn xdotool_button(b: Button) -> &'static str {
    match b {
        Button::Left => "1",
        Button::Middle => "2",
        Button::Right => "3",
    }
}

fn s(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| p.to_string()).collect()
}

/// The command lines that perform `action` with xdotool.
pub fn plan_xdotool(action: &Action) -> Result<Vec<Vec<String>>> {
    let mut steps: Vec<Vec<String>> = Vec::new();
    let move_to = |x: i32, y: i32| s(&["xdotool", "mousemove", "--", &x.to_string(), &y.to_string()]);
    match action {
        Action::Move { x, y } => steps.push(move_to(*x, *y)),
        Action::Click { x, y, button, double } => {
            if let (Some(x), Some(y)) = (x, y) {
                steps.push(move_to(*x, *y));
            }
            let mut c = s(&["xdotool", "click"]);
            if *double {
                c.extend(s(&["--repeat", "2", "--delay", "90"]));
            }
            c.push(xdotool_button(*button).into());
            steps.push(c);
        }
        Action::Scroll { x, y, dx, dy } => {
            if let (Some(x), Some(y)) = (x, y) {
                steps.push(move_to(*x, *y));
            }
            // buttons 4 and 5 are wheel up and down, 6 and 7 are left and right; positive dy scrolls down
            for (amount, plus, minus) in [(*dy, "5", "4"), (*dx, "7", "6")] {
                if amount != 0 {
                    steps.push(vec!["xdotool".into(), "click".into(), "--repeat".into(), amount.unsigned_abs().to_string(), (if amount > 0 { plus } else { minus }).into()]);
                }
            }
        }
        Action::Type { text } => steps.push(vec!["xdotool".into(), "type".into(), "--delay".into(), "12".into(), "--".into(), text.clone()]),
        Action::Key { combo } => {
            let keys: Vec<String> = combo.iter().map(|k| xdotool_key(k)).collect();
            steps.push(vec!["xdotool".into(), "key".into(), "--".into(), keys.join("+")]);
        }
    }
    Ok(steps)
}

/// Linux input event codes for the keys a model is likely to press (what `ydotool key` takes).
fn evdev_code(name: &str) -> Option<u32> {
    let n = name.trim().to_ascii_lowercase();
    let letters = "qwertyuiop";
    if n.len() == 1 {
        let c = n.chars().next()?;
        if let Some(i) = letters.find(c) {
            return Some(16 + i as u32);
        }
        if let Some(i) = "asdfghjkl".find(c) {
            return Some(30 + i as u32);
        }
        if let Some(i) = "zxcvbnm".find(c) {
            return Some(44 + i as u32);
        }
        if let Some(d) = c.to_digit(10) {
            return Some(if d == 0 { 11 } else { 1 + d });
        }
    }
    Some(match n.as_str() {
        "enter" | "return" => 28,
        "esc" | "escape" => 1,
        "tab" => 15,
        "space" => 57,
        "backspace" => 14,
        "delete" | "del" => 111,
        "up" => 103,
        "down" => 108,
        "left" => 105,
        "right" => 106,
        "home" => 102,
        "end" => 107,
        "pageup" | "pgup" => 104,
        "pagedown" | "pgdn" => 109,
        "ctrl" | "control" => 29,
        "shift" => 42,
        "alt" => 56,
        "win" | "windows" | "super" | "meta" | "cmd" | "command" => 125,
        f if f.starts_with('f') && f[1..].parse::<u32>().is_ok() => {
            let k: u32 = f[1..].parse().ok()?;
            match k {
                1..=10 => 58 + k,
                11 => 87,
                12 => 88,
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// The command lines that perform `action` with ydotool (Wayland). Scrolling is not offered: its wheel syntax differs
/// between ydotool versions, and a wrong guess would do something else.
pub fn plan_ydotool(action: &Action) -> Result<Vec<Vec<String>>> {
    let mut steps: Vec<Vec<String>> = Vec::new();
    let move_to = |x: i32, y: i32| s(&["ydotool", "mousemove", "--absolute", "-x", &x.to_string(), "-y", &y.to_string()]);
    match action {
        Action::Move { x, y } => steps.push(move_to(*x, *y)),
        Action::Click { x, y, button, double } => {
            if let (Some(x), Some(y)) = (x, y) {
                steps.push(move_to(*x, *y));
            }
            let code = match button {
                Button::Left => "0xC0",
                Button::Right => "0xC1",
                Button::Middle => "0xC2",
            };
            let mut c = s(&["ydotool", "click", code]);
            if *double {
                c.push(code.into());
            }
            steps.push(c);
        }
        Action::Scroll { .. } => bail!("Scrolling with ydotool is not supported here; use an X11 session with xdotool."),
        Action::Type { text } => steps.push(vec!["ydotool".into(), "type".into(), "--".into(), text.clone()]),
        Action::Key { combo } => {
            let codes: Vec<u32> = combo.iter().map(|k| evdev_code(k).ok_or_else(|| anyhow!("ydotool does not know the key {k:?}"))).collect::<Result<_>>()?;
            let mut c = s(&["ydotool", "key"]);
            c.extend(codes.iter().map(|k| format!("{k}:1")));
            c.extend(codes.iter().rev().map(|k| format!("{k}:0")));
            steps.push(c);
        }
    }
    Ok(steps)
}

fn cliclick_key(name: &str) -> String {
    match name.trim().to_ascii_lowercase().as_str() {
        "enter" | "return" => "return".into(),
        "esc" | "escape" => "esc".into(),
        "backspace" => "delete".into(),
        "delete" | "del" => "fwd-delete".into(),
        "up" => "arrow-up".into(),
        "down" => "arrow-down".into(),
        "left" => "arrow-left".into(),
        "right" => "arrow-right".into(),
        "pageup" | "pgup" => "page-up".into(),
        "pagedown" | "pgdn" => "page-down".into(),
        other => other.to_string(),
    }
}

/// The command lines that perform `action` with cliclick (macOS). It cannot middle-click or scroll.
pub fn plan_cliclick(action: &Action) -> Result<Vec<Vec<String>>> {
    let at = |x: &Option<i32>, y: &Option<i32>| match (x, y) {
        (Some(x), Some(y)) => format!("{x},{y}"),
        _ => ".".to_string(),
    };
    Ok(match action {
        Action::Move { x, y } => vec![vec!["cliclick".into(), format!("m:{x},{y}")]],
        Action::Click { x, y, button, double } => {
            let verb = match (button, double) {
                (Button::Left, false) => "c",
                (Button::Left, true) => "dc",
                (Button::Right, false) => "rc",
                (Button::Right, true) => bail!("cliclick cannot double-click with the right button"),
                (Button::Middle, _) => bail!("cliclick cannot click the middle button"),
            };
            vec![vec!["cliclick".into(), format!("{verb}:{}", at(x, y))]]
        }
        Action::Scroll { .. } => bail!("Scrolling is not supported on macOS yet."),
        Action::Type { text } => vec![vec!["cliclick".into(), format!("t:{text}")]],
        Action::Key { combo } => {
            let (key, mods) = combo.split_last().ok_or_else(|| anyhow!("no key to press"))?;
            let mods: Vec<String> = mods
                .iter()
                .map(|m| match m.trim().to_ascii_lowercase().as_str() {
                    "ctrl" | "control" => "ctrl".to_string(),
                    "alt" | "option" => "alt".to_string(),
                    "shift" => "shift".to_string(),
                    "cmd" | "command" | "win" | "super" | "meta" => "cmd".to_string(),
                    other => other.to_string(),
                })
                .collect();
            let mut steps = Vec::new();
            if !mods.is_empty() {
                steps.push(vec!["cliclick".into(), format!("kd:{}", mods.join(","))]);
            }
            let k = cliclick_key(key);
            // a named key is pressed with kp:, a character is typed with t:
            steps.push(vec!["cliclick".into(), if k.len() == 1 { format!("t:{k}") } else { format!("kp:{k}") }]);
            if !mods.is_empty() {
                steps.push(vec!["cliclick".into(), format!("ku:{}", mods.join(","))]);
            }
            steps
        }
    })
}

pub fn plan(backend: Backend, action: &Action) -> Result<Vec<Vec<String>>> {
    match backend {
        Backend::Xdotool => plan_xdotool(action),
        Backend::Ydotool => plan_ydotool(action),
        Backend::Cliclick => plan_cliclick(action),
    }
}

/// Which input tool this machine would use, without injecting anything (for the self-test).
pub fn backend_name() -> Result<String> {
    choose_backend(session(), &have).map(|b| b.name().to_string())
}

/// A short, human-readable confirmation, the same wording the Windows path gives the model.
fn confirmation(action: &Action) -> String {
    match action {
        Action::Move { x, y } => format!("Moved cursor to {x},{y}."),
        Action::Click { x, y, button, double } => {
            let kind = if *double { "Double-clicked" } else { "Clicked" };
            match (x, y) {
                (Some(x), Some(y)) => format!("{kind} {button:?} at {x},{y}."),
                _ => format!("{kind} {button:?} at the current cursor position."),
            }
        }
        Action::Scroll { dx, dy, .. } => format!("Scrolled (dx={dx}, dy={dy})."),
        Action::Type { text } => format!("Typed {} characters.", text.chars().count()),
        Action::Key { combo } => format!("Pressed {}.", combo.join("+")),
    }
}

pub fn perform(action: &Action) -> Result<String> {
    let session = session();
    let backend = choose_backend(session, &have)?;
    for argv in plan(backend, action)? {
        let out = Command::new(&argv[0]).args(&argv[1..]).stdin(Stdio::null()).output().map_err(|e| anyhow!("could not run {}: {e}", argv[0]))?;
        if !out.status.success() {
            let why = String::from_utf8_lossy(&out.stderr);
            bail!("{} failed: {}", argv[0], why.trim().lines().next().unwrap_or("no message"));
        }
    }
    Ok(confirmation(action))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| p.to_string()).collect()
    }
    fn have_only(names: &'static [&'static str]) -> impl Fn(&str) -> bool {
        move |t| names.contains(&t)
    }

    #[test]
    fn the_session_comes_from_the_environment() {
        assert_eq!(session_from(true, true, true), Session::Mac);
        assert_eq!(session_from(false, true, true), Session::Wayland);
        assert_eq!(session_from(false, false, true), Session::X11);
        assert_eq!(session_from(false, false, false), Session::Headless);
    }

    #[test]
    fn screenshot_tools_are_listed_per_session_best_first() {
        let names = |s| screenshot_candidates(s).iter().map(|c| c.argv[0].clone()).collect::<Vec<_>>();
        assert_eq!(names(Session::Mac), ["screencapture"]);
        assert_eq!(names(Session::Wayland)[0], "grim");
        assert_eq!(names(Session::X11)[0], "maim");
        assert!(names(Session::Headless).is_empty());
        assert!(screenshot_candidates(Session::Wayland)[0].stdout, "grim writes the PNG to stdout");
        assert!(!screenshot_candidates(Session::X11)[1].stdout, "scrot writes a file");
        assert!(screenshot_candidates(Session::X11)[1].argv.contains(&"{FILE}".to_string()));
    }

    #[test]
    fn a_png_with_alpha_grey_or_plain_rgb_decodes_to_rgb() {
        let encode = |ct: png::ColorType, w: u32, h: u32, data: &[u8]| {
            let mut out = Vec::new();
            {
                let mut e = png::Encoder::new(&mut out, w, h);
                e.set_color(ct);
                e.set_depth(png::BitDepth::Eight);
                e.write_header().unwrap().write_image_data(data).unwrap();
            }
            out
        };
        let (rgb, w, h) = decode_png_rgb(&encode(png::ColorType::Rgb, 2, 1, &[1, 2, 3, 4, 5, 6])).unwrap();
        assert_eq!((w, h, rgb), (2, 1, vec![1, 2, 3, 4, 5, 6]));
        let (rgb, _, _) = decode_png_rgb(&encode(png::ColorType::Rgba, 2, 1, &[1, 2, 3, 255, 4, 5, 6, 128])).unwrap();
        assert_eq!(rgb, vec![1, 2, 3, 4, 5, 6], "alpha is dropped");
        let (rgb, _, _) = decode_png_rgb(&encode(png::ColorType::Grayscale, 2, 1, &[7, 9])).unwrap();
        assert_eq!(rgb, vec![7, 7, 7, 9, 9, 9]);
        assert!(decode_png_rgb(b"not a png").is_err());
    }

    #[test]
    fn the_input_tool_follows_the_session_and_what_is_installed() {
        assert_eq!(choose_backend(Session::X11, &have_only(&["xdotool"])).unwrap(), Backend::Xdotool);
        assert_eq!(choose_backend(Session::Wayland, &have_only(&["ydotool", "xdotool"])).unwrap(), Backend::Ydotool);
        assert_eq!(choose_backend(Session::Wayland, &have_only(&["xdotool"])).unwrap(), Backend::Xdotool);
        assert_eq!(choose_backend(Session::Mac, &have_only(&["cliclick"])).unwrap(), Backend::Cliclick);
        let none = choose_backend(Session::X11, &have_only(&[])).unwrap_err().to_string();
        assert!(none.contains("xdotool") && none.contains("Install"), "the error names what to install: {none}");
        assert!(choose_backend(Session::Headless, &have_only(&["xdotool"])).is_err());
    }

    #[test]
    fn xdotool_command_lines() {
        let plan = |act| plan_xdotool(&act).unwrap();
        assert_eq!(plan(Action::Move { x: 10, y: -3 }), vec![a(&["xdotool", "mousemove", "--", "10", "-3"])]);
        assert_eq!(
            plan(Action::Click { x: Some(5), y: Some(6), button: Button::Right, double: false }),
            vec![a(&["xdotool", "mousemove", "--", "5", "6"]), a(&["xdotool", "click", "3"])]
        );
        assert_eq!(plan(Action::Click { x: None, y: None, button: Button::Left, double: true }), vec![a(&["xdotool", "click", "--repeat", "2", "--delay", "90", "1"])]);
        assert_eq!(plan(Action::Scroll { x: None, y: None, dx: 0, dy: 3 }), vec![a(&["xdotool", "click", "--repeat", "3", "5"])]);
        assert_eq!(plan(Action::Scroll { x: None, y: None, dx: -2, dy: -1 }), vec![a(&["xdotool", "click", "--repeat", "1", "4"]), a(&["xdotool", "click", "--repeat", "2", "6"])]);
        assert_eq!(plan(Action::Type { text: "-h; rm".into() }), vec![a(&["xdotool", "type", "--delay", "12", "--", "-h; rm"])], "text after -- is never read as an option");
        assert_eq!(plan(Action::Key { combo: a(&["Ctrl", "Shift", "T"]) }), vec![a(&["xdotool", "key", "--", "ctrl+shift+t"])]);
        assert_eq!(plan(Action::Key { combo: a(&["enter"]) }), vec![a(&["xdotool", "key", "--", "Return"])]);
        assert_eq!(plan(Action::Key { combo: a(&["cmd", "pagedown"]) }), vec![a(&["xdotool", "key", "--", "super+Next"])]);
    }

    #[test]
    fn ydotool_command_lines_press_then_release_in_reverse() {
        assert_eq!(plan_ydotool(&Action::Key { combo: a(&["ctrl", "c"]) }).unwrap(), vec![a(&["ydotool", "key", "29:1", "46:1", "46:0", "29:0"])]);
        assert_eq!(plan_ydotool(&Action::Click { x: Some(1), y: Some(2), button: Button::Left, double: true }).unwrap().last().unwrap(), &a(&["ydotool", "click", "0xC0", "0xC0"]));
        assert_eq!(plan_ydotool(&Action::Type { text: "hi".into() }).unwrap(), vec![a(&["ydotool", "type", "--", "hi"])]);
        assert!(plan_ydotool(&Action::Scroll { x: None, y: None, dx: 0, dy: 1 }).is_err());
        assert!(plan_ydotool(&Action::Key { combo: a(&["nonsense"]) }).is_err(), "an unknown key fails loudly instead of pressing something else");
    }

    #[test]
    fn evdev_codes_cover_letters_digits_function_keys() {
        assert_eq!(evdev_code("q"), Some(16));
        assert_eq!(evdev_code("a"), Some(30));
        assert_eq!(evdev_code("m"), Some(50));
        assert_eq!(evdev_code("1"), Some(2));
        assert_eq!(evdev_code("0"), Some(11));
        assert_eq!(evdev_code("F1"), Some(59));
        assert_eq!(evdev_code("f10"), Some(68));
        assert_eq!(evdev_code("f12"), Some(88));
        assert_eq!(evdev_code("f13"), None);
    }

    #[test]
    fn cliclick_command_lines() {
        assert_eq!(plan_cliclick(&Action::Move { x: 4, y: 5 }).unwrap(), vec![a(&["cliclick", "m:4,5"])]);
        assert_eq!(plan_cliclick(&Action::Click { x: Some(4), y: Some(5), button: Button::Left, double: true }).unwrap(), vec![a(&["cliclick", "dc:4,5"])]);
        assert_eq!(plan_cliclick(&Action::Click { x: None, y: None, button: Button::Right, double: false }).unwrap(), vec![a(&["cliclick", "rc:."])]);
        assert_eq!(plan_cliclick(&Action::Key { combo: a(&["cmd", "c"]) }).unwrap(), vec![a(&["cliclick", "kd:cmd"]), a(&["cliclick", "t:c"]), a(&["cliclick", "ku:cmd"])]);
        assert_eq!(plan_cliclick(&Action::Key { combo: a(&["enter"]) }).unwrap(), vec![a(&["cliclick", "kp:return"])]);
        assert!(plan_cliclick(&Action::Scroll { x: None, y: None, dx: 0, dy: 1 }).is_err());
        assert!(plan_cliclick(&Action::Click { x: None, y: None, button: Button::Middle, double: false }).is_err());
    }

    #[test]
    fn the_confirmation_matches_what_the_windows_path_says() {
        assert_eq!(confirmation(&Action::Move { x: 1, y: 2 }), "Moved cursor to 1,2.");
        assert_eq!(confirmation(&Action::Type { text: "héllo".into() }), "Typed 5 characters.");
        assert_eq!(confirmation(&Action::Key { combo: a(&["ctrl", "v"]) }), "Pressed ctrl+v.");
    }

    /// Run by hand with fake `maim` and `xdotool` programs on PATH and DISPLAY set (it reads the environment, so it
    /// is not part of the normal run):  cargo test --lib fake_tools_end_to_end -- --ignored
    #[test]
    #[ignore = "needs fake maim/xdotool on PATH and DISPLAY set"]
    fn fake_tools_end_to_end() {
        let (png, tool) = screenshot_png().expect("the fake maim should answer");
        assert_eq!(tool, "maim");
        let (rgb, w, h) = decode_png_rgb(&png).unwrap();
        assert_eq!((w, h, rgb.len()), (2, 1, 6));
        let said = perform(&Action::Key { combo: a(&["ctrl", "c"]) }).unwrap();
        assert_eq!(said, "Pressed ctrl+c.");
        assert!(perform(&Action::Scroll { x: None, y: None, dx: 0, dy: 2 }).is_ok());
        assert_eq!(backend_name().unwrap(), "xdotool");
    }
}
