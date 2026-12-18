//! Screenshots and input for PC control on Linux and macOS.
//!
//! Windows has its own implementation (GDI and SendInput in `capture.rs` / `input.rs`). Here the work is done by the
//! tools the system already has: `grim`, `maim`, `scrot` or `gnome-screenshot` for the screen, `xdotool` (X11) or
//! `ydotool` (Wayland) for the mouse and keyboard, `screencapture` and `cliclick` on macOS. Every command line is built
//! by a pure function (so it is unit-tested without a display) and run by one small executor. When a tool is missing
//! the error says which one to install.

use crate::input::{Action, Button};
use anyhow::{anyhow, bail, Result};
use std::io::Read;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// How long one screenshot or input tool may run before it is killed.
const TOOL_TIMEOUT: Duration = Duration::from_secs(15);
/// A version/help probe must answer much faster than a real action.
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
/// Extra time per character when typing: the tools type at a fixed per-key delay (xdotool 12 ms, ydotool about
/// 24 ms), so a long text must not be cut off by the time limit meant for one click.
const TYPE_PER_CHAR: Duration = Duration::from_millis(50);
/// The longest a single typing call may run however long its text is, so a huge text (or one still typing after PC
/// control is turned off) is stopped within a few minutes instead of running for hours.
const TYPE_MAX: Duration = Duration::from_secs(180);
/// After a tool exits, how long to wait for its output pipes to close.
const DRAIN_GRACE: Duration = Duration::from_millis(500);
/// Ends the timeout error; `perform` looks for it to warn that input may have been partly delivered.
const STOPPED: &str = "and was stopped";
/// The most wheel clicks one scroll action sends per axis.
const MAX_SCROLL_CLICKS: u32 = 50;
/// Pixel width of the last screenshot, used to find the macOS Retina factor (0 = none taken yet).
static LAST_SHOT_WIDTH: AtomicU32 = AtomicU32::new(0);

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
    let xdg = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    session_from(cfg!(target_os = "macos"), wayland_env(&xdg, set("WAYLAND_DISPLAY")), set("DISPLAY"))
}

/// Wayland if the login session says so or a Wayland display is set (XWayland also sets DISPLAY, so DISPLAY alone
/// must not decide).
pub fn wayland_env(xdg_session_type: &str, wayland_display: bool) -> bool {
    wayland_display || xdg_session_type.eq_ignore_ascii_case("wayland")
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

/// Run a program with a time limit, killing it if it does not finish. Output is drained on threads so a full pipe
/// cannot stall it.
fn run_bounded(argv: &[String], timeout: Duration) -> Result<Output> {
    let mut child = Command::new(&argv[0]).args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| anyhow!("could not run {}: {e}", argv[0]))?;
    // The reader threads are never joined: a descendant that keeps the pipe open must not hold us past the deadline.
    fn drain(pipe: Option<impl Read + Send + 'static>) -> std::sync::mpsc::Receiver<Vec<u8>> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            let _ = tx.send(buf);
        });
        rx
    }
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{} did not finish within {} seconds {STOPPED}", argv[0], timeout.as_secs());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let grace = Instant::now() + DRAIN_GRACE;
    let left = |g: Instant| g.saturating_duration_since(Instant::now());
    let stdout = out.recv_timeout(left(grace)).unwrap_or_default();
    let stderr = err.recv_timeout(left(grace)).unwrap_or_default();
    Ok(Output { status, stdout, stderr })
}

/// A fresh private directory (mode 0700 where the OS has modes) with an unpredictable name, created exclusively so an
/// existing path or symlink is never reused. Removed on drop.
struct PrivateDir(std::path::PathBuf);

impl PrivateDir {
    fn new() -> Result<Self> {
        for _ in 0..8 {
            let mut r = [0u8; 8];
            getrandom::getrandom(&mut r).map_err(|e| anyhow!("no random bytes for a temp name: {e}"))?;
            let name: String = r.iter().map(|b| format!("{b:02x}")).collect();
            let path = std::env::temp_dir().join(format!("ezcli-shot-{name}"));
            let mut b = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
            match b.create(&path) {
                Ok(()) => return Ok(PrivateDir(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => bail!("could not create a private temp directory: {e}"),
            }
        }
        bail!("could not create a private temp directory")
    }
}

impl Drop for PrivateDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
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
        // X11-only tools are not offered: under Wayland they capture black or only XWayland windows
        Session::Wayland => wayland.into_iter().collect(),
        Session::X11 => x11.into_iter().collect(),
        Session::Headless => Vec::new(),
    }
}

pub fn screenshot_install_hint(session: Session) -> &'static str {
    match session {
        Session::Mac => "macOS should have screencapture built in; check Screen Recording permission for ezCLI in System Settings > Privacy & Security.",
        Session::Wayland => "No Wayland-capable screenshot tool worked (X11 tools such as maim or scrot cannot capture a Wayland desktop). Install one: grim (wlroots compositors such as Sway or Hyprland), or gnome-screenshot (GNOME), or spectacle (KDE).",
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
        let dir = match PrivateDir::new() {
            Ok(d) => d,
            Err(e) => {
                tried.push(format!("{tool}: {e}"));
                continue;
            }
        };
        let file = dir.0.join("shot.png");
        let argv: Vec<String> = shot.argv.iter().map(|a| a.replace("{FILE}", &file.to_string_lossy())).collect();
        let bytes = match run_bounded(&argv, TOOL_TIMEOUT) {
            Ok(o) if o.status.success() => {
                if shot.stdout {
                    o.stdout
                } else {
                    std::fs::read(&file).unwrap_or_default()
                }
            }
            Ok(o) => {
                tried.push(format!("{tool}: {}", String::from_utf8_lossy(&o.stderr).trim().lines().next().unwrap_or("failed")));
                continue;
            }
            Err(e) => {
                tried.push(format!("{tool}: {e}"));
                continue;
            }
        };
        drop(dir);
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
    let (rgb, w, h) = decode_png_rgb(&png)?;
    LAST_SHOT_WIDTH.store(w, Ordering::Relaxed);
    Ok((rgb, w, h))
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

/// Wheel clicks for a scroll amount: at least 1, at most `MAX_SCROLL_CLICKS`.
fn clamp_clicks(amount: i32) -> u32 {
    amount.unsigned_abs().clamp(1, MAX_SCROLL_CLICKS)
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
                    steps.push(vec!["xdotool".into(), "click".into(), "--repeat".into(), clamp_clicks(amount).to_string(), (if amount > 0 { plus } else { minus }).into()]);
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

/// The command lines that perform `action` with ydotool (Wayland). Absolute coordinates are passed through as given:
/// ydotool's absolute space depends on its version and the compositor, and cannot be mapped correctly without
/// hardware to check, so clicking by coordinates on Wayland is best effort (keyboard input is unaffected). Scrolling is not offered: its wheel syntax differs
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

/// Screenshot pixels per input point (2.0 on a Retina display), from the screenshot width and the desktop width in
/// points. Out-of-range or missing values give 1.0.
pub fn retina_scale(shot_px: u32, desktop_points: u32) -> f64 {
    if shot_px == 0 || desktop_points == 0 {
        return 1.0;
    }
    let s = shot_px as f64 / desktop_points as f64;
    if (1.0..=4.0).contains(&s) { s } else { 1.0 }
}

/// Desktop width in points from Finder's `bounds of window of desktop` ("0, 0, 1440, 900").
pub fn parse_desktop_width(bounds: &str) -> Option<u32> {
    let n: Vec<i64> = bounds.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    (n.len() == 4).then(|| (n[2] - n[0]).try_into().ok()).flatten()
}

/// The Retina factor for the screenshot the model last saw, or an error: guessing 1.0 would click in the wrong place.
/// Coordinates the model gives are in the full-resolution screenshot's pixels (the "screen is WxH" size), which is
/// what `LAST_SHOT_WIDTH` holds. The factor is cached per screenshot width.
fn mac_scale() -> Result<f64> {
    static CACHE: std::sync::Mutex<Option<(u32, f64)>> = std::sync::Mutex::new(None);
    let shot = LAST_SHOT_WIDTH.load(Ordering::Relaxed);
    if shot == 0 {
        bail!("Take a screenshot first: the screen's scale is not known yet, so coordinates cannot be converted.");
    }
    if let Some((w, scale)) = *CACHE.lock().unwrap_or_else(|e| e.into_inner()) {
        if w == shot {
            return Ok(scale);
        }
    }
    let argv = s(&["osascript", "-e", "tell application \"Finder\" to get bounds of window of desktop"]);
    let points = run_bounded(&argv, PROBE_TIMEOUT).ok().filter(|o| o.status.success()).and_then(|o| parse_desktop_width(&String::from_utf8_lossy(&o.stdout)));
    let Some(points) = points else {
        bail!("Could not read the screen size in points (allow ezCLI to control Finder under System Settings > Privacy & Security > Automation), so coordinates cannot be converted.");
    };
    let scale = retina_scale(shot, points);
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((shot, scale));
    Ok(scale)
}

/// Does this action carry screen coordinates (and so need the scale)?
fn uses_coordinates(action: &Action) -> bool {
    matches!(action, Action::Move { .. } | Action::Click { x: Some(_), y: Some(_), .. } | Action::Scroll { x: Some(_), y: Some(_), .. })
}

/// A screenshot-pixel coordinate as an input point.
fn to_points(v: i32, scale: f64) -> i32 {
    (v as f64 / scale).round() as i32
}

/// The command lines that perform `action` with cliclick (macOS). It cannot middle-click or scroll. `scale` converts
/// the screenshot's pixel coordinates to cliclick's points (2.0 on Retina).
pub fn plan_cliclick(action: &Action, scale: f64) -> Result<Vec<Vec<String>>> {
    let at = |x: &Option<i32>, y: &Option<i32>| match (x, y) {
        (Some(x), Some(y)) => format!("{},{}", to_points(*x, scale), to_points(*y, scale)),
        _ => ".".to_string(),
    };
    Ok(match action {
        Action::Move { x, y } => vec![vec!["cliclick".into(), format!("m:{},{}", to_points(*x, scale), to_points(*y, scale))]],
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

pub fn plan(backend: Backend, action: &Action, scale: f64) -> Result<Vec<Vec<String>>> {
    match backend {
        Backend::Xdotool => plan_xdotool(action),
        Backend::Ydotool => plan_ydotool(action),
        Backend::Cliclick => plan_cliclick(action, scale),
    }
}

/// Which input tool this machine would use, without injecting anything (for the self-test).
#[cfg(test)]
pub fn backend_name() -> Result<String> {
    choose_backend(session(), &have).map(|b| b.name().to_string())
}

/// Like `backend_name`, but also runs the tool's version or help output (nothing is moved or typed) to prove it starts.
pub fn probe_backend() -> Result<String> {
    let backend = choose_backend(session(), &have)?;
    let flag = match backend {
        Backend::Xdotool => "--version",
        Backend::Ydotool => "--help",
        Backend::Cliclick => "-h",
    };
    // any exit status is fine (some tools print usage and exit non-zero); a spawn failure or a hang is not
    run_bounded(&[backend.name().to_string(), flag.to_string()], PROBE_TIMEOUT)?;
    Ok(backend.name().to_string())
}

/// How long each command line of `action` may run: typing gets extra time for every character.
fn step_timeout(action: &Action) -> Duration {
    match action {
        Action::Type { text } => TOOL_TIMEOUT
            .saturating_add(TYPE_PER_CHAR.saturating_mul(u32::try_from(text.chars().count()).unwrap_or(u32::MAX)))
            .min(TYPE_MAX),
        _ => TOOL_TIMEOUT,
    }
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
    let scale = if backend == Backend::Cliclick && uses_coordinates(action) { mac_scale()? } else { 1.0 };
    let steps = plan(backend, action, scale)?;
    let mut failure: Option<anyhow::Error> = None;
    for argv in &steps {
        // after a failure only key-ups still run, so a held modifier is never left down
        if failure.is_some() && !argv.get(1).is_some_and(|a| a.starts_with("ku:")) {
            continue;
        }
        let result = run_bounded(argv, step_timeout(action)).map_err(|e| {
            let msg = e.to_string();
            if msg.ends_with(STOPPED) {
                anyhow!("{msg}. The action may have been partly delivered, so check the screen before repeating it")
            } else {
                e
            }
        });
        let result = result.and_then(|out| {
            if out.status.success() {
                Ok(())
            } else {
                let why = String::from_utf8_lossy(&out.stderr);
                Err(anyhow!("{} failed: {}", argv[0], why.trim().lines().next().unwrap_or("no message")))
            }
        });
        if let Err(e) = result {
            failure.get_or_insert(e);
        }
    }
    match failure {
        Some(e) => Err(e),
        None => Ok(confirmation(action)),
    }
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
    fn scroll_clicks_are_clamped() {
        assert_eq!(clamp_clicks(0), 1);
        assert_eq!(clamp_clicks(-3), 3);
        assert_eq!(clamp_clicks(i32::MIN), MAX_SCROLL_CLICKS);
        let steps = plan_xdotool(&Action::Scroll { x: None, y: None, dx: 0, dy: 1_000_000 }).unwrap();
        assert_eq!(steps, vec![a(&["xdotool", "click", "--repeat", "50", "5"])]);
    }

    #[test]
    fn retina_points_and_wayland_detection() {
        assert_eq!(retina_scale(2880, 1440), 2.0);
        assert_eq!(retina_scale(1440, 1440), 1.0);
        assert_eq!(retina_scale(0, 1440), 1.0);
        assert_eq!(retina_scale(10000, 1440), 1.0, "an implausible ratio is ignored");
        assert_eq!(parse_desktop_width("0, 0, 1440, 900\n"), Some(1440));
        assert_eq!(parse_desktop_width("garbage"), None);
        assert_eq!(plan_cliclick(&Action::Click { x: Some(201), y: Some(100), button: Button::Left, double: false }, 2.0).unwrap(), vec![a(&["cliclick", "c:101,50"])]);
        assert!(wayland_env("wayland", false));
        assert!(wayland_env("", true));
        assert!(!wayland_env("x11", false));
    }

    #[test]
    fn wayland_never_offers_x11_only_screenshot_tools() {
        let names: Vec<String> = screenshot_candidates(Session::Wayland).iter().map(|c| c.argv[0].clone()).collect();
        assert!(!names.iter().any(|n| n == "maim" || n == "scrot" || n == "import"), "{names:?}");
        assert!(screenshot_install_hint(Session::Wayland).contains("X11 tools such as maim or scrot cannot capture a Wayland desktop"));
    }

    #[cfg(unix)]
    #[test]
    fn a_hung_tool_is_killed_and_output_is_captured() {
        let dir = PrivateDir::new().unwrap();
        let pidfile = dir.0.join("pid");
        let script = format!("echo $$ > '{}'; exec sleep 5", pidfile.display());
        let slow = run_bounded(&a(&["sh", "-c", &script]), Duration::from_millis(500));
        assert!(slow.unwrap_err().to_string().ends_with(STOPPED));
        let pid: i32 = std::fs::read_to_string(&pidfile).unwrap().trim().parse().unwrap();
        // the child was killed and reaped, so the pid no longer exists
        assert_ne!(unsafe { libc::kill(pid, 0) }, 0, "the hung tool must be gone");
        let ok = run_bounded(&a(&["echo", "hi"]), Duration::from_secs(5)).unwrap();
        assert_eq!(String::from_utf8_lossy(&ok.stdout).trim(), "hi");
    }

    #[cfg(unix)]
    #[test]
    fn a_descendant_holding_the_pipe_does_not_hang_past_the_deadline() {
        let start = Instant::now();
        let out = run_bounded(&a(&["sh", "-c", "sleep 4 & echo done"]), Duration::from_secs(5)).unwrap();
        assert!(start.elapsed() < Duration::from_secs(3), "waited for the background child");
        assert!(out.status.success());
    }

    #[test]
    fn typing_a_long_text_gets_time_for_every_character() {
        assert_eq!(step_timeout(&Action::Click { x: None, y: None, button: Button::Left, double: false }), TOOL_TIMEOUT);
        // 2000 characters at xdotool's 12 ms per key take 24 s, past the 15 s meant for one click
        let long = Action::Type { text: "x".repeat(2000) };
        assert!(step_timeout(&long) >= TOOL_TIMEOUT + Duration::from_millis(24 * 2000), "{:?}", step_timeout(&long));
        assert_eq!(step_timeout(&Action::Type { text: String::new() }), TOOL_TIMEOUT);
        // a megabyte of text is still stopped within the cap, not after hours
        assert_eq!(step_timeout(&Action::Type { text: "x".repeat(1 << 20) }), TYPE_MAX);
    }

    #[test]
    fn only_coordinate_actions_need_the_screen_scale() {
        assert!(uses_coordinates(&Action::Move { x: 1, y: 2 }));
        assert!(uses_coordinates(&Action::Click { x: Some(1), y: Some(2), button: Button::Left, double: false }));
        assert!(!uses_coordinates(&Action::Click { x: None, y: None, button: Button::Left, double: false }));
        assert!(!uses_coordinates(&Action::Type { text: "x".into() }));
        assert!(!uses_coordinates(&Action::Key { combo: a(&["a"]) }));
    }

    #[test]
    fn the_private_dir_is_unique_and_removed_on_drop() {
        let (a1, b1) = (PrivateDir::new().unwrap(), PrivateDir::new().unwrap());
        assert_ne!(a1.0, b1.0);
        assert!(a1.0.is_dir());
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&a1.0).unwrap().permissions()) & 0o777, 0o700);
        let p = a1.0.clone();
        drop(a1);
        assert!(!p.exists());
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
        assert_eq!(plan_cliclick(&Action::Move { x: 4, y: 5 }, 1.0).unwrap(), vec![a(&["cliclick", "m:4,5"])]);
        assert_eq!(plan_cliclick(&Action::Click { x: Some(4), y: Some(5), button: Button::Left, double: true }, 1.0).unwrap(), vec![a(&["cliclick", "dc:4,5"])]);
        assert_eq!(plan_cliclick(&Action::Click { x: None, y: None, button: Button::Right, double: false }, 1.0).unwrap(), vec![a(&["cliclick", "rc:."])]);
        assert_eq!(plan_cliclick(&Action::Key { combo: a(&["cmd", "c"]) }, 1.0).unwrap(), vec![a(&["cliclick", "kd:cmd"]), a(&["cliclick", "t:c"]), a(&["cliclick", "ku:cmd"])]);
        assert_eq!(plan_cliclick(&Action::Key { combo: a(&["enter"]) }, 1.0).unwrap(), vec![a(&["cliclick", "kp:return"])]);
        assert!(plan_cliclick(&Action::Scroll { x: None, y: None, dx: 0, dy: 1 }, 1.0).is_err());
        assert!(plan_cliclick(&Action::Click { x: None, y: None, button: Button::Middle, double: false }, 1.0).is_err());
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
