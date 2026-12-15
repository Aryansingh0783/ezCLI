# ezCLI — cross-agent handoff

This file lets work continue across assistants (Claude ⇄ Codex) and across
sessions. **Whoever picks up work reads this top to bottom first, then updates
the "Current status" and "Session log" sections before handing back.**

Last updated: 2026-12-15 by Claude (UI overhaul in progress; see the first block below)

> **Staleness notice:** sections 0-6 below describe v1.2.1 and are historical. Use the block below
> for the current state, and `git log` for history between v2.2 and v5.12.

## UI overhaul, in progress (2026-12-15)

The owner asked for "a complete UI overhaul" (this supersedes the older note below that says not to redesign).
Context: 5.13 and 5.14 each replaced the interface wholesale and were rolled back at the owner's request, so
this is done **in small PRs that are each verified and revertable**, not as one swap.

**Tools (use them for every UI change)**
- `npm run build && PW_CHROME=<chrome> node scripts/shots.mjs <dir> [palettes]` saves every key screen
  (home, session, Models, Settings, Create) x palettes x 2 window sizes. `node scripts/shots-diff.mjs <before>
  <after> [diff-dir]` says how much of each picture changed. Capture a baseline BEFORE editing CSS.
- `npm run contrast` measures every visible text element against the colour it really sits on, on every screen,
  in all ten palettes. **CI fails if anything is under 3:1** (`--weak` lists under 4.5:1). It sets the theme
  through saved prefs (`localStorage` `ezcli.v2`); poking `data-theme` is reset when a dialog opens.
- `npm run check` runs what CI's front-end job runs (typecheck, `tsc -p tsconfig.test.json`, `ipc:check`,
  tests). CI type-checks the test files too, with `noUnusedLocals`, which a plain `npm run typecheck` misses.

**Done so far (merged):** `--card` token replaces a hardcoded white composer (was white-on-white on dark
palettes); sidebar labels use `--rf*` tokens (were invisible on light palettes with the dark sidebar);
102 unreadable text elements -> 0. `src/styles/composer.css` now owns the session message box toolbar
(model pill, usage ring, on/off dots on the state chips); the 47 scattered rules it replaced are deleted.
Sidebar Recents list no longer collapses below ~650 px height. Toggle chips and the session header's
agent/model/PC-control chips are always visible (the calm layout used to dim them to 45% / hide them).

**Next, in this order**
1. Header chips (`.head-chip`, `.head-agent`, `.head-control`, `.head-connectors`) are styled in 8 places across
   `styles.css`, `refine.css`, `reference.css`, `glass.css`, `calm.css`, `v4.css`; give them one stylesheet
   like `composer.css` (borderless text today; should read as controls).
2. Same for the sidebar (`.rail-*`): rules in `calm.css`, `claude.css`, `v4.css`, `interact.css`, and a
   `:root:root:root` hack in `calm.css` that goes away once it has one owner.
3. One token set: `--faint` is defined in four files with `:root:root` specificity hacks. Define each
   semantic token once; stop hardcoding colours (`#fff`, `#1f1d19`) in rules.
4. Then dialogs (Models, Settings, Create), chat typography, home.
Rule of thumb: move rules into one file per component first with **no visual change** (shots-diff shows 0),
then restyle. Check with the harness; I caused and caught two regressions (hidden helper chips reappearing; a
media block split in the wrong place) that way.

**Other changes in this stretch (all merged)**
- Cleanup (#74): `src/core/timers.ts` `everyWhileVisible()` pauses 7 redraw-only timers while the window is
  hidden (saving, queue drain and the main `tick` deliberately keep running); dead code removed; compiler
  `noUnusedLocals`/`noUnusedParameters` on. Terminal scrollback is still 20,000 lines per session
  (~40 MB per full session measured in headless Chrome, noisy); not changed.
- PC control for local models (#76): the header button works for Ollama, LM Studio and llama.cpp
  (previously greyed out because the PC-control tool server only exists for Claude Code, Codex, OpenCode,
  Gemini and Antigravity). It flips `prefs.termMode` (same switch as the "PC control: ask/off" chip), no
  restart. New `LIST:` / `READ:` requests beside `RUN:` (`pc_list`, `pc_read`); every action waits for a
  click. **Not verified with a real local model**, and the CLI agents' screenshot/mouse/keyboard tools were
  never run against a real display (their server logic passes 19 unit tests).
- Environment notes: GitHub MCP tools are retired in this setup; use `gh api` (REST). Rust builds in a fresh
  container need `apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev
  librsvg2-dev patchelf libssl-dev pkg-config`. Releases are still only cut when the owner says
  "release X.Y.Z"; the last release was 5.15.10.

## v5.14.x and v5.15.0 (2026-11-13)

- **Automatic continue:** `src/core/failover.ts` decides, `Router.auto` in `src/features/router.ts` acts. When
  a free model runs out of usage the same chat continues on the next free model (same agent: restart with
  the model swapped; another agent: a new session opened with the conversation as its first prompt). Never
  picks anything paid, at most 4 switches per chat, off with Settings > "Continue on another free model".
- **VoiceStudio:** `src-tauri/src/voicestudio.rs` finds a running VoiceStudio (discovery document on port
  3900); Settings offers to connect it, which adds its MCP address to `prefs.connectors`. ezCLI does not
  install or start VoiceStudio.
- **Interface: the original one.** 5.13 and 5.14 replaced the interface twice; the owner asked for the
  original back, themes included, so 5.15.0 restores it: the thirteen stylesheets in `src/styles/` in
  their original order, the theme presets, accents and Liquid glass (`src/features/glass.ts`), and the
  original home page and sidebar. `src/styles/later.css` styles what was added since (Create, VoiceStudio,
  session state words) with the original theme variables. The chat drawing (no flash while a reply
  streams) is untouched. Do not redesign the interface again unless the owner asks for a specific change.
- **Create (5.15.0):** pictures and video, made on this computer by ComfyUI, with nothing for the user to
  install or open. `src-tauri/src/studio.rs` downloads ComfyUI's official Windows portable build into
  `~/.ezcli/studio`, starts it hidden on port 8317 when something is asked for, stops it when ezCLI quits,
  and downloads the offered model files (SDXL; the three Wan 2.2 5B files). `src-tauri/src/comfy.rs` is the
  one place a job is built and run. Three things call it: the Create panel (`src/features/create.ts`), the
  `create_image` / `create_video` / `create_status` tools on the built-in MCP server (so every agent that
  takes MCP has them, free ones included), and `IMAGE:` / `VIDEO:` in local-model chats
  (`src/features/websearch.ts`). On Linux and macOS there is no installer: the panel uses a ComfyUI the
  user has open (ports 8188, 8000).
  **Nothing here has run against a real ComfyUI.** The install (download, unpacking a .7z with Windows'
  tar or 7-Zip, first start) and a real generation are untested; the job shapes were checked against
  ComfyUI's source and the rest against a simulated engine.
- **Not yet run on a real machine:** this interface, the automatic continue against a real usage limit, and
  VoiceStudio driven by an agent launched from ezCLI. Do that before building on any of them.

## v5.13.0 (2026-11-13): front end layout since the modernization PR

Paths such as `public/app.js` and `public/features/*.js` in the notes below are now `src/app.ts` and
`src/features/*.ts`. What changed:

- **Build:** Vite + TypeScript. `npm ci`, then `npm run build` writes `dist/`, which Tauri embeds
  (`frontendDist: ../dist`; `cargo tauri build` and `cargo tauri dev` run the npm scripts themselves).
  Node is needed to build and test only. `public/` now holds static files only (xterm, fonts, icons).
  Any `cargo` command needs `dist/` to exist first, because the Tauri macro embeds it.
- **Modules:** every old script is an ES module under `src/`; `src/main.ts` imports them in the old
  load order. `src/late.ts` is the one place modules reach each other when an import would be circular.
- **IPC:** `scripts/gen-ipc.mjs` reads the `#[tauri::command]` functions and writes `src/core/ipc.gen.ts`
  (`npm run ipc`; CI runs `npm run ipc:check`). Call the backend through `invoke` from `src/core/ipc.ts`.
- **State:** `src/stores/app.ts` (signals from `@preact/signals-core`) holds sessions, agents and prefs.
- **Chat drawing:** `src/core/markdown.ts` splits a reply into blocks and `src/core/stream-view.ts` draws
  them: a finished block is never touched again, the block being typed is appended to. `src/core/thinking.ts`
  splits reasoning from the answer.
- **Local-model crash:** `src/core/crash.ts`. The first llama.cpp crash (0xC0000005, 139, 134) in a GPU mode
  restarts the same model in CPU mode once and says so; a crash on the CPU gets advice, not a restart.
  **Not verified on Windows hardware.** The cause of the qwen4exp crash is still unknown.
- **PTY:** `pty_mgr.rs` closes its side of the terminal 400 ms after the child exits (before, a finished
  tab kept its ConPTY and reader thread until it was closed) and finished sessions no longer use one of
  the 24 slots. Tested on Linux only; the ConPTY path was not run.
- **Models list:** `local_models.rs` leaves out `.gguf` files whose first bytes are not a GGUF header.
- **Look:** `src/styles/ui.css` is the interface (its header lists the design rules); `src/styles/legacy.css`
  is the old CSS inside `@layer legacy`, kept for screens not redrawn yet. Sidebar + single title bar
  (`src/features/shell.ts` moves the session's controls into it; the tab strip is in the DOM but not shown).
  Dark and light themes, `prefs.look` = system | dark | light. Fonts: IBM Plex Sans and Mono, bundled.
- **Chat turn cutting:** `src/core/echo.ts` finds where each sent message was echoed; it prefers the prompt
  line, so a short message is not matched to the model quoting it. llama.cpp's speed line is removed from answers.
- **Local-model speed:** `gpu_memory` command (nvidia-smi) and `src/features/gpu.ts`: tokens/s and GPU memory in the
  status bar, and a warning when a model starts without enough free GPU memory. Measured on the RTX 5070: Qwen3 8B Q8_0
  ran at 18.1 t/s loaded beside other GPU programs and 46.5 t/s after a restart with them closed.
- **Web:** a message that says not to search the web is obeyed for that message (`WebSearch.noWeb`).
- **Not verified:** the redesigned interface has only run in headless Chrome; crash failover has never fired on real
  hardware; the ConPTY handle release was compiled and unit-tested on Windows CI but not watched in the app.
- **Tests:** `npm test` (Vitest, `src/**/*.test.ts`), `npm run test:smoke` (Playwright, needs `npm run build`
  first; `PW_CHROME=/path/to/chrome` to use an installed browser), `cargo test --lib` in `src-tauri`.

## Current state (v5.12.13, 2026-11-03)

### Releases
- **v5.12.12** (published, all platforms incl. the macOS `.dmg`): Thinking-block fix, release-workflow fix, macOS build fix.
- **v5.12.13** (triggered 2026-11-03 ~20:39 UTC via "Tag and release"; **verify it finished**: `.msi`, `.deb`, `.AppImage`,
  `.dmg`, `.sha256` files and the `.vsix` on the release page): llama.cpp install/reinstall/update/CPU-only buttons,
  model Uninstall, crash explanation. If a job failed, read its log; rerun failed jobs once.
- **Arch package:** draft PR #36 (branch `claude/arch-5.12.11`) currently sets `PKGBUILD`/`.SRCINFO` to **5.12.12**.
  After 5.12.13 is verified, bump `pkgver` and the first `sha256sums` entry to 5.12.13 (checksum from the
  release's `ezCLI_5.12.13_amd64.deb.sha256`, also compare the downloaded file). Merge only when the user asks.
- **Open draft PR #40:** `LIST:` / `READ:` tools so local models can look through the PC (read-only, 64 KB cap, each request
  approved by a click, only when the Terminal button is on). CI green. Not merged, not released. Needs "merge pr 40".

### Open problems (pick up here)
1. **llama-cli crashes while loading `qwen4exp` models on the user's Windows PC** (`process exited (code 3221225477)` =
   `0xC0000005`, right after "Loading model..."). Narrowed down on the user's PC (2026-11-04, real `llama-cli` runs with
   `-m <file> -ngl N -c 4096 -p hi -n 16`):
   - `mtp-Qwen3.8-Flash-Next-Q4_0` and `-Q8_0` (architecture `qwen4exp`, 49 blocks, `nextn_predict_layers=1`) crash with
     0xC0000005 on **build 12078 and build 11960**, with `-ngl 0` **and** `-ngl 99`. With `-v` the log stops during KV cache /
     `llama_memory_recurrent` setup, after the weights loaded. So it is not the GPU driver, not the Vulkan build, not one build.
   - `Qwen3.5-9B ...MTP-Q8_0` (Defiant) **works** on build 11960 in both modes (exit 0; 54 t/s GPU, 4.9 t/s CPU). So "MTP in the
     name" is not the cause; the architecture is. Not run on 12078 (the install was replaced), so its earlier crash is unexplained.
   - Cause is inside llama.cpp, not ezCLI. Not tried: a newer llama.cpp build than 12078, and `-dev none`.
   - Done: the crash message in `public/app.js` no longer tells a CPU-mode user to switch to CPU, and no longer blames "MTP".
   - Speed note (measured 2026-11-04, RTX 5070 12 GB, build 11960, the app's own args `-ngl 99 -m <file>`, no `-c`): with the GPU
     free, all 34 layers are offloaded (llama.cpp's auto-fit shrinks the context from 262144 to 32000) and a long reply runs at
     52.9 t/s (GPU 96% busy, P0, 2887 MHz). Context size does not matter (-c 4096/8192/16384/default all 26.3 t/s on a one-word reply).
     One-word replies read ~26 t/s because the GPU has not ramped up; do not benchmark with them. A chat that ran at ~20 t/s had started
     while other runs shared the GPU. Not a bug in ezCLI; "start a new chat with the GPU free" is the fix for a slow session.
2. **Reasoning still shown as the reply?** v5.12.12 folds reasoning into a "Thinking" block only when it is wrapped in
   `Thinking...`/`...done thinking.`, `[Start thinking]`/`[End thinking]` or `<think>`/`</think>` (`public/thinking.js`).
   The real markers `llama-cli` prints for Qwen3.x were never seen. If the user still sees "Strategy:/Draft:" inline, get ~10 raw
   lines of output and match them. Do not add llama.cpp options like `-rea off` untested: an option the build rejects breaks the
   chat again (that is how the `-cnv` bug happened).
3. **Offered, not built:** (a) a per-session switch that turns off ezCLI's added instructions (the accuracy/tool rules built in
   `public/features/websearch.js` `hint()`); (b) a "Tuned" llama.cpp mode with `-t 8 -c 32768` (the user's Ollama Modelfile
   numbers). Build only if asked, and test the agent never passes options `llama-cli` rejects
   (`the_llama_cpp_agent_never_passes_options_that_llama_cli_rejects` in `agents.rs`).
4. **Ollama Modelfile attempt:** the user's `ollama create qwen-defiant -f ...` failed with "no Modelfile or safetensors files
   found" (the file had been saved as `Modelfile-fable.txt`). Unresolved; Ollama may not support Qwen3.5 yet.

### Architecture (short)
- **Stack:** Tauri 2 Rust backend (`src-tauri/src/*.rs`), vanilla-JS frontend in `public/` (classic scripts, no modules).
- **Local models:**
  - llama.cpp agent `gguf` in `agents.json`. `llama-cli` is always interactive and rejects `-cnv`; modes are
    `-ngl 99` (GPU) and `-ngl 0` (CPU). `agents::merge_builtin` repairs saved configs that still carry `-cnv`.
  - LM Studio agent `lmstudio` plus whitelisted `lms` actions (`lmstudio.rs`).
  - `local_models.rs` scans the PC for model files. `hub.rs` is the Hugging Face browser/downloader (curl, resume, sha256,
    stall detection), the llama.cpp installer (`install_llama(cpu_only)`, writes `~/.ezcli/llama.cpp/version.txt`,
    `latest_llama`) and `delete_model` (only absolute `.gguf` files, never links). Models live in `~/.ezcli/models`
    unless the user picks a folder.
  - `public/features/models.js` is the Models panel (Discover / My models / LM Studio): recommendations by hardware,
    llama.cpp row (Check for update / Update / Reinstall / CPU-only build), two-click model Uninstall.
  - `public/features/websearch.js` is the text-tool protocol for local models (`SEARCH`, `BROWSE`, `SKILL`, `RUN`; `LIST`/`READ`
    on PR #40). `public/thinking.js` splits reasoning from answers; `public/features/chat.js` renders it.
  - Windows llama.cpp update script (PowerShell, worked on the user's PC) is the same logic as the in-app installer.
- **Knowledge (RAG) for local models:** `rag.rs` indexes folders/files the user picks (text, code, md, csv, json; passages of ~900 chars)
  into `~/.ezcli/knowledge/index.json` and searches them with BM25 (no embedding model, no download). `public/features/knowledge.js`
  adds the "Knowledge" button/panel for the four local agents; matching passages are appended to each question, and the model may
  also reply `KNOW: <query>` (handled in `websearch.js` like `SEARCH`). Verified: `rag.rs` unit tests + clippy `-D warnings` in a
  scratch crate, `test/knowledge.test.cjs`, UI smoke. **Not verified:** the Tauri glue in `lib.rs` (`rag_*` commands) was not compiled
  on this PC (no linker for Tauri); CI must check it. Never run end to end through a real model or the real window. Not built: embeddings,
  PDF/docx, re-index on file change (add the folder again to refresh).
- **Release process:** user says "merge pr N" / "release X.Y.Z". Merge (squash), bump the version in
  `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `Cargo.lock`, run the "Tag and release" workflow, wait
  about 7-10 min, check assets, verify the `.deb` sha256, then bump the Arch PKGBUILD and `.SRCINFO`. Tag pushes via the
  proxy are blocked (403); no force-push. `release.yml` finds the Tauri CLI with a single `gh api --jq 'first(...)'`.
- **CI** (`.github/workflows/ci.yml`): clippy `-D warnings` and tests on Linux and Windows, JS/JSON/version checks,
  Playwright UI smoke (`scripts/ui-smoke.js`, run locally with `node scripts/ui-smoke.js`). macOS-only code is only compiled
  in the release build, so it can break a release without failing CI.
- **Never verified:** anything on real Windows/Arch hardware beyond what the user reports, and a real `llama-cli` run in the
  sandbox. `tauri.conf.json` has `csp: null` on purpose.

---

## 0. What ezCLI is

A fast, native desktop GUI that runs AI coding CLIs (Claude Code, Claude, Codex,
ChatGPT) each in a real pseudo-terminal. It is **not a harness**: keystrokes go
straight to the PTY, nothing is injected, no model call originates from ezCLI
itself. UI is modeled on the Freebuff desktop shell (near-black chrome, lime
brand accent).

- **Repo:** https://github.com/Aryansingh0783/ezCLI  (owner: Aryansingh0783)
- **Local path:** `F:\WORK\cli-gui`
- **Shipped:** [v1.2.1](https://github.com/Aryansingh0783/ezCLI/releases/tag/v1.2.1)
  — `ezCLI_1.2.1_x64_en-US.msi` (2,076,672 bytes)

## 1. Architecture (as of v1.2.1)

**Rust + Tauri 2** backend, vanilla HTML/CSS/JS frontend over Tauri IPC.
There is **no Node runtime, no Electron, no bundler.** Electron was deliberately
removed at the user's request ("rebuild in rust and not electron vibe coded
mess"). Do not reintroduce Electron.

```
src-tauri/
  Cargo.toml            v1.2.1; deps: tauri, portable-pty, dashmap, dirs,
                        tauri-plugin-dialog, tauri-plugin-opener
  tauri.conf.json       frameless window, decorations:false, bundle target = msi
  capabilities/default.json   Tauri 2 ACL (core + dialog + opener perms)
  build.rs
  icons/                generated by `cargo tauri icon docs/icon.png`
  src/
    main.rs             tiny entry → ezcli_lib::run()
    lib.rs              all #[tauri::command] handlers + AppState + default_start_dir()
    pty_mgr.rs          portable-pty session store; reader thread emits
                        pty-data:<id>, wait thread emits pty-exit:<id>
    agents.rs           agents.json parse, PATH+PATHEXT resolution, build_argv()
    files_api.rs        dir listing, 256 KB text preview, binary heuristic
    git_api.rs          git status / diff via std::process
    open_in.rs          "open in" editor/file-manager/terminal targets

public/
  index.html            window markup; dialogs: help, settings, usage, confirm
  app.js                ~2000 lines. state, sessions, spaces, tabs, explorer,
                        persistence (prefs.parked), usage, menus, shortcuts
  styles.css            design tokens (dark + light), all components
  vendor/               xterm.js + fit + web-links addons (committed, no bundler)

agents.json             shipped default; copied to ~/.ezcli/agents.json first run
.github/workflows/release.yml   builds the MSI on a v* tag, attaches to release
docs/                   hero.svg, icon.svg/png/ico
README.md  GUIDE.md     user docs
```

### Key frontend facts
- `const T = window.__TAURI__;` — `invoke = T.core.invoke`, `listen = T.event.listen`.
- Preferences persist to `localStorage['ezcli.v2']` (see `DEFAULT_PREFS`).
- Sessions persist across restarts as `prefs.parked` snapshots → rebuilt as
  **parked** tabs on boot → Resume button calls `launch(s)`.
- App-owned shortcuts are **Ctrl+Alt** only (`isAppShortcut`), so the CLI's own
  keys (Ctrl+C/W/R, Ctrl+1…) are never shadowed.
- Launch args come ONLY from agents.json, never the frontend (security).

### Key backend facts
- `agents.json` entries: `{id,label,vendor,icon,command,args,modes[],models[]}`.
  `modes`/`models` each have `{id,label,args[]}` appended to the launch line.
- `default_start_dir()` returns the user's home unless cwd is clearly inside it
  (fixes the "opens in C:\Program Files\ezCLI" bug).
- PTY: `.ps1` shims are run via `powershell.exe -File`; everything else direct.

## 2. Build & release

**Local builds work as of 2026-10-15** (GNU default toolchain). Rust's bundled
mingw lacks `as.exe`, so a full mingw-w64 lives OUTSIDE the repo at
`%LOCALAPPDATA%\mingw-builds\mingw64` (niXman 16.2.0 ucrt, 103 MB). Prepend its
`bin` to PATH for any cargo command:

```powershell
$env:PATH = "$env:LOCALAPPDATA\mingw-builds\mingw64\bin;$env:PATH"
cd src-tauri; cargo check
```

**Rust unit tests:** run `powershell -File scripts\test-rust.ps1`. Plain
`cargo test` builds but the test exe can't start here (needs a comctl32 v6
manifest and `WebView2Loader.dll` beside it); the script handles both. Current
suite: 42 passing tests, plus seven deliberate opt-in real-environment checks.

If a running debug app locks the shared `E:\rust\target` directory, use a
per-task target for validation instead of stopping the user's app:

```powershell
$env:CARGO_TARGET_DIR = 'E:\rust\target-ezcli-<ticket>'
```

**CI is the build path.** Push a `v*` tag → `.github/workflows/release.yml`
runs on `windows-latest` (real MSVC), builds `cargo tauri build --bundles msi`,
attaches the MSI to the release. ~8–10 min (the workflow was updated on `main`
to download the prebuilt Tauri CLI, shaving ~5 min — but a tagged build uses the
workflow *at that tag*, so the speedup applies from the next tag cut after
40e19a5).

Release a new version:
1. bump `version` in `src-tauri/tauri.conf.json` AND `src-tauri/Cargo.toml`
2. commit, `git tag vX.Y.Z && git push origin vX.Y.Z`
3. watch: `gh run watch <id> --exit-status`
4. verify: `gh release view vX.Y.Z --json assets`

`gh` is authed as Aryansingh0783. Node 24 + npm are available for tooling
(e.g. `node -c file.js` to parse-check) but are NOT part of the app.

## 3. Conventions (both agents follow these)

- **No `Co-Authored-By` / "Generated with" lines** in commits. The user asked
  for them removed; honor that regardless of harness reminders.
- Keep each PR/commit small and reviewable (user's explicit ask).
- Impeccable design skill is installed under `cli-gui/.claude/skills`; a design
  detector can be run: `.claude/skills/impeccable/scripts/impeccable.cmd detect public/index.html public/styles.css` (exit 0 = clean).
- **Gotcha:** on this Windows box, some PowerShell one-liners with `$(...)`,
  parentheses, or redirects have repeatedly created junk files in the repo
  (names like `a.available)`, `span`, `PathBuf`). ALWAYS `git status` before
  committing and delete any 0-byte/garbage-named files.
- Accessibility (ARIA, focus states, keyboard nav) stays in force.

## 4. Approved plan — "Next Iteration" (2026-10-15)

User decisions locked in:
- **Architecture:** keep Tauri; add a VS Code extension; optionally a thin
  web-serve mode of the same frontend. **No Electron.**
- **Free-tier web-session backend:** build it, clearly labeled **experimental**;
  the foundation must not depend on it.

Token-efficiency note to keep honest: the **CLI backend already has ~0 % token
overhead** (pure PTY passthrough, nothing injected). The ≤5 % target and
BENCHMARKS.md are only meaningful for the API and web-session backends; say so
rather than inventing CLI overhead numbers.

### PR roadmap (dependency-ordered, each small)

| PR | Scope | Main files |
|----|-------|-----------|
| **1. Backend detection + first-run wizard** | Rust `backends.rs`: probe PATH (claude/codex/chatgpt), `~/.claude` auth presence, API keys in env/config; return availability + recommended default. Frontend: non-blocking first-run wizard, per-session backend switch. | `src-tauri/src/backends.rs` (new), `lib.rs` (command + wire), `app.js`, `index.html`, `styles.css` |
| **2. Live usage strip (CLI)** | Parse token/cost lines the CLI already prints to its stream; persistent status strip (not modal): input/output/cached, per-turn delta, session total, cost estimate. 0 extra tokens. | `app.js` (stream parser hooked into the `pty-data` handler), `styles.css`, `index.html` |
| **3. Chat import** | Rust `import.rs`: locate + parse `~/.claude/projects/**/*.jsonl` (Claude Code — confirmed real: the user's own transcripts live there), Claude Desktop store, ChatGPT desktop, Codex. Normalize → common schema → picker UI. Document per-OS paths in README. | `src-tauri/src/import.rs` (new), `lib.rs`, `app.js`, `index.html` |
| **4. PC control** | Input injection (crate `enigo`), screenshot capture, shell exec (PTY already exists). Explicit per-session permission chip in UI, revocable. Local, backend-independent. | `src-tauri/src/pc_control.rs` (new), `lib.rs`, `capabilities`, `app.js`, `styles.css` |
| **5. In-app browser pane + web-session backend (EXPERIMENTAL)** | Second Tauri webview hosting the user's logged-in claude.ai / chatgpt.com. Read/drive it for free-tier sessions; rate-limit UX. Label experimental; isolate so PRs 1–4 don't depend on it. | `src-tauri/src/browser.rs` (new), `lib.rs`, new webview window config, `app.js`, `index.html` |
| **6. VS Code extension** | Separate package `vscode-ezcli/`. Webview embeds the frontend; reads/writes active editor buffer + selection so the session has context without re-reading files. Talks to the same Rust core (spawn core or local socket). Works with every backend. | `vscode-ezcli/` (new package), small core API surface in `lib.rs` |

UI polish rides along in every PR; don't batch it.

### Deliverables (from the spec)
- Working Tauri desktop build (MSI via CI) + VS Code extension. (NOT Electron/npm.)
- README: import paths, permissions model, backend-detection matrix, token-overhead numbers.
- `BENCHMARKS.md`: tokens-per-task vs raw, for API + web-session backends (note CLI ≈ 0 %).

## 5. Current status

**v2.1.7 (2026-10-19, Claude).** Aryan asked to "integrate strata in the
next version too and add things like the claude desktop app has in which
we can easily connect connectors, API, MCP, plugins etc just how we do it
in the claude desktop app." Scoped this to the slice ezCLI can actually do
safely: a generalized **Connectors** settings page (replacing the single
Strata-URL field from v2.1.1/v2.1.5) where you add any number of custom
remote MCP servers — name + URL each, individually enabled/disabled — not
pre-built OAuth SaaS connectors (Notion, Drive, Slack-style one-click
"Connect"), since ezCLI has no backend to safely host OAuth redirects or
hold third-party credentials. Said so explicitly in the UI copy
(`public/index.html`'s Connectors settings note) and in README.

Backend (`src-tauri/src/lib.rs`): `start_session`'s `strata_url: Option<String>`
param became `connectors: Option<Vec<ConnectorIn>>`; reused the existing
multi-entry `McpEntry`/`mcp_attach_args` mechanism (built for PC control +
Strata coexisting) unchanged — only the call site changed. New
`slugify_connector_name()` turns each connector's display name into a safe,
collision-free MCP server key (lowercase, `[a-z0-9_-]`, de-duplicated with
`_2`/`_3` suffixes); unit-tested. `StartResult.strata_active: bool` became
`connectors_active: Vec<String>` (display names actually attached).
Frontend (`public/app.js`, `public/features/connectors.js` replacing the
deleted `strata.js`, `public/index.html`, `public/styles.css`): `prefs.connectors`
array of `{id, name, url, enabled}`; one-time migration from the old
`prefs.strataUrl` string on load; header chip shows "Connectors on (N)" and
opts out per-tab the same way the old Strata chip did, still opt-out by
default per Aryan's earlier "DONT MAKE THIS OPT IN" instruction — no new
opt-in surface was introduced.

Live-verified via a debug build driven over CDP (not just read by
inspection): 3 configured connectors (2 enabled, 1 disabled) rendered
correctly in Settings; launching a real `claude-code` session attached only
the 2 enabled ones, reflected in `connectors_active`, the header chip text,
and — checked on disk, not just in memory — the actual `--mcp-config` JSON
file's `mcpServers` keys, correctly slugified (`strata`, `my_notion_server`).
The `prefs.strataUrl` → `prefs.connectors` migration was verified by
exercising the exact migration code in isolation against constructed
old-format inputs (plain string, whitespace-only, already-has-connectors,
already-new-format) rather than via a live reload — two reload-based
attempts gave misleading results, traced to a wrong localStorage key name
in the test script itself (`ezcli-prefs` vs. the real `ezcli.v2`) and
separately to `savePrefs()`'s 150ms debounce racing the test's injected
value, neither of which was an app bug.

Toolchain note for whoever picks this up next: `cargo build`/`cargo check`
failed in this session with `dlltool.exe`/`windres` not found (the GNU
Windows target's MinGW binutils are missing from PATH in the current
shell) — a machine/environment gap, not a code issue; the code was compiled
and clippy-clean earlier in the same session, before this gap appeared, and
the exact binary that was live-tested above came from that earlier build.
Left `src-tauri/src/agents.rs`'s Codex Windows-launcher fix (from an earlier
task, explicit "do not commit or push") untouched and uncommitted, as
before — this release's commit excludes it.

**2026-10-19, Claude, docs-only (no version bump — nothing in the app
itself changed, so no release build was needed).** Added `AGENTS.md` at
the repo root — Aryan
asked for instructions a user can hand to their own AI coding agent, repo
link and all, to install ezCLI on Arch Linux, CachyOS, SteamOS, or another
Arch-based system. Branches into two cases: a normal writable Arch system
(straightforward `makepkg -si` from `packaging/arch/PKGBUILD`) versus
SteamOS specifically, which needed real research — its root filesystem is
read-only by design and `steamos-readonly disable` reverts on the next
update, so the durable path there is Distrobox (pre-installed on SteamOS,
survives updates since it's a container layered on top, not the root
itself) plus `distrobox-export --app` to put a working launcher in the
host's app menu. Sourced from Valve/Igalia's own documented SteamOS
software-install guidance, not assumed.

Validated the actual command block for both cases in a real
`archlinux:latest` container (same Docker setup from the v2.1.6 PKGBUILD
work): a non-root user with passwordless `sudo` pre-configured — matching
exactly how Distrobox sets up its containers — running the literal
`sudo pacman -Syu && git clone && cd && makepkg -si --noconfirm` block from
Case B succeeded end to end: real clone from the real GitHub URL, real
build, real install via `pacman -U`. The one piece not directly testable
from this Windows box is the `distrobox create`/`distrobox enter`/
`distrobox-export` container-lifecycle wrapper itself, since distrobox is a
Linux-only tool — that part rests on its documented behavior rather than a
hands-on run, and AGENTS.md says so explicitly rather than overclaiming.

Left `src-tauri/src/agents.rs`'s Codex Windows-launcher fix (from the
previous task, explicit "do not commit or push") untouched and uncommitted
— this commit includes only `AGENTS.md` and the `README.md` pointer to it.
**v2.1.6 (2026-10-19, Claude).** Aryan asked for Arch Linux / CachyOS
install support. Docker Desktop was installed but not running on this
Windows box (found its real path via `wsl -d Ubuntu -- which docker`,
which pointed at `AppData\Local\Programs\DockerDesktop`, then started it
and waited for the daemon); used that to actually build and test the
package in a real `archlinux:latest` container rather than writing a
PKGBUILD blind.

New `packaging/arch/PKGBUILD` (+ `.SRCINFO`, both committed): a `-bin`
package that downloads the official `.deb` from this repo's GitHub
Releases and repackages it for pacman — no Rust/Node toolchain needed to
install. CachyOS uses the same package format and official repos as Arch,
so it works there unchanged; there is no AUR package published (that
would need Aryan's own AUR account, which I won't create on his behalf),
so for now it's `git clone` + `makepkg -si` from the repo.

Everything here was actually run, not guessed:
- Extracted the real `.deb` (`ar` + nested `tar`), read its own declared
  `Depends` (`libayatana-appindicator3-1`, `libwebkit2gtk-4.1-0`,
  `libgtk-3-0`), confirmed the exact current Arch repo package names
  (`gtk3`, `webkit2gtk-4.1`, `libayatana-appindicator` — all in `extra`,
  no AUR dependency), and verified with `ldd` that installing only those
  three resolves every missing library.
- Ran the actual extracted binary under Xvfb with a real D-Bus session in
  the container: it initialized GTK and WebKit fully and exited 0 — as
  close to a real desktop check as a container allows.
- Ran `makepkg -s` for real (not just manual steps): genuine download from
  the tagged GitHub release URL, sha256 validated, packaged, then
  installed via `pacman -U` with full dependency resolution; post-install
  hooks (icon cache, desktop MIME cache) ran correctly.
- Ran `namcap` against both the `PKGBUILD` and the built package. Fixed
  the one real finding (missing `/usr/share/licenses/ezcli-bin/LICENSE` —
  added a second `source` entry pulling the tagged `LICENSE` file from
  GitHub, with its own sha256, installed via `install -Dm644` in
  `package()`). The remaining `namcap` warnings are expected noise
  (transitively-satisfied deps like `glib2`/`cairo`/`glibc` already
  pulled in by `gtk3`/`webkit2gtk-4.1`, and a false positive on
  `libayatana-appindicator` since the tray feature loads it dynamically
  rather than through a direct ELF reference `namcap` can trace — kept
  since the upstream `.deb` itself hard-declares it).
- Regenerated `.SRCINFO` with `makepkg --printsrcinfo` after every
  PKGBUILD change, matching Arch's own publishing convention.

To bump the PKGBUILD for a future release: update `pkgver`, reset
`pkgrel=1`, replace the first `sha256sums` entry with the value from that
release's `ezCLI_<version>_amd64.deb.sha256` asset (the LICENSE source's
checksum only needs updating if LICENSE itself changed), then regenerate
`.SRCINFO`.
**v2.1.5 (2026-10-18, Claude).** Did a full live QA pass across all 8
agents through the real app (throwaway-identifier side instance, never
touched Aryan's running copy): every one launches cleanly and reaches its
own legitimate state (claude-code/claude-chat/codex/opencode/deepseek all
clean; antigravity is now genuinely installed on this box — likely via the
in-app installer — and correctly hits its own first-run trust prompt;
gemini correctly shows Google's "personal sign-in no longer supported, use
Antigravity" message, a known pre-existing limitation, not a regression;
freebuff shows its own folder picker). A floating "Gemini 3.8 Flash · high"
text in a screenshot looked like a UI bug at first glance but traced
(via the DOM, an `xterm-dim` span) to being literally part of Antigravity's
own terminal output — not an ezCLI bug.

Aryan then said explicitly: "DONT MAKE [Strata] OPT IN" — reversing his
earlier choice. Implemented the one thing achievable without crossing a
real line (ezCLI still cannot create a Klavis account or install
`strata-mcp` on anyone's behalf — that remains entirely the user's own
setup): inverted Strata from opt-in to opt-out. Once a URL is configured in
Settings, it now attaches to every compatible session automatically with
zero per-session interaction; the header chip is now a per-tab opt-OUT
instead of an opt-in (`s.strataOff`, replacing `s.wantStrata`; the
launch-time check became `prefs.strataUrl && !s.strataOff` instead of
`s.wantStrata && prefs.strataUrl`). Frontend-only change, no Rust rebuild
needed for the behavior itself. Live-verified: configured a URL, created a
session touching no toggle at all, confirmed `strataActive: true` and the
real `--mcp-config` arg carrying `<Strata>`.
**v2.1.4 (2026-10-18, Claude).** Aryan sent a screenshot proving an
interactive OpenCode/DeepSeek session actually failing: `opencode -m
opencode/deepseek-v4.1-flash-free` just printed opencode's own `--help`
text instead of launching. Confirmed directly: `-m`/`--model` only exists
on `opencode run` (headless) — the bare interactive command has no such
flag at all (`--standalone`, `--server`, `--auto`, `--continue/-c`,
`--session/-s`, `--prompt`, nothing else). This is the *second*, more
severe half of the OpenCode bug — separate from v2.1.3's catalog-listing
fix — and it broke 13 of OpenCode's 14 static models plus anything from
the live catalog (only `"default"` had no `-m` baked in). Fixed by pulling
the `-m <model>` pair back out of the built argv for any opencode-family
command (`extract_opencode_model_flag`, covers `deepseek` too — shares the
binary) and carrying the model through `OPENCODE_CONFIG_CONTENT`'s `model`
key instead, confirmed via the published config schema
(`https://opencode.ai/config.json`: "Default model to use when no session
or agent model is selected"). Merges with any MCP/Strata config already
riding that same env var rather than clobbering it.

While investigating, also found and fixed `codex`'s `--full-auto` —
removed entirely upstream (`error: unrecognized argument`). Replacement is
`--approve-for-me`, confirmed live (created a file through codex with zero
prompts, identical to the old behavior). Fixes both Codex's "Full auto"
mode and the headless edit flag team chat uses.

Both verified the hard way: ran the actual CLIs, read their actual
`--help`, read OpenCode's actual published schema, then confirmed the fix
through the app's own real PTY (xterm rendering OpenCode's real TUI banner
showing "Build · DeepSeek V4.1 Flash Free OpenCode" in its status line).
Every live test this session used an isolated throwaway `identifier` so a
side-by-side debug instance never touched Aryan's running app — except
once, briefly: a config-file experiment was reverted within the same
message before any risk of his live session reloading it.

Also updated the VS Code extension's parallel `agents.js`/test (shares the
same root `agents.json`; all 5 of its own tests still pass) and
`GUIDE.md`'s `--full-auto` example.
**v2.1.3 (2026-10-18, Claude).** Found the real cause of Aryan's "agents
broken, none of the models are working": OpenCode's CLI dropped `--verbose`
(`Unrecognized flag: --verbose`), so `opencode models --verbose` — the exact
command the OpenCode/DeepSeek catalog fetch depends on — has been exiting 1
on every call, silently leaving the model picker empty for both. Confirmed
live (not guessed): ran the command directly, read the real error, then
confirmed plain `opencode models` still works and that OpenCode's own
zero-cost models all still carry a `-free` suffix in their id (9 of 49 on a
live catalog, all plain text models). Rewrote `parse_opencode_free` to read
that plain list by suffix instead of the `--verbose` JSON metadata that no
longer exists; dropped `--verbose` from `agents.json`; `merge_builtin`
migrates existing users off the stale flag automatically. Live-verified:
`fetchCatalog('opencode')` now returns the correct 9 models instead of
erroring. Also checked codex's and ollama-cloud's dynamic catalogs while at
it — both still working correctly; "Ollama Local" returning empty is
correct too (every locally-listed model on this box is a `-cloud` alias,
not a genuine local pull).
**v2.1.2 (2026-10-18, Claude).** Two more asks: "Antigravity still doesn't
work" and an in-app installer for agents nobody has yet. Antigravity:
confirmed on this machine the desktop GUI app is installed
(`%LOCALAPPDATA%\Programs\antigravity`) but the standalone `agy` CLI is not
— `%LOCALAPPDATA%\agy\bin` doesn't exist. Fetched and read the official
installer script (`https://antigravity.google/cli/install.ps1`) before
doing anything with it: it targets exactly `%LOCALAPPDATA%\agy\bin\agy.exe`,
matching ezCLI's own PATH-search code already, so detection isn't the bug —
the CLI itself was simply never installed here. Didn't run the installer
without asking first.

Built the actual fix/feature requested: an in-app installer. New
`src-tauri/src/install.rs` (mirrors `group.rs`'s proven spawn/stream/
timeout/cancel pattern almost exactly) runs an agent's documented
`install` string through PowerShell (Windows) or `/bin/sh` (elsewhere),
streaming output as `install-out:<agent_id>` events; `features::install_agent`
/`cancel_install` are the Tauri commands, `InstallRuns` the registry
(one install per agent, `Arc<Mutex<Child>>` so Cancel can kill it from
another thread). Frontend: `public/features/installer.js` adds a
confirm-first dialog (shows the literal command, same transparency as PC
control's consent dialog) with a live log, wired to a new Install button
next to Copy in `renderFreeInstalls` (shared by both the Health-check sheet
and onboarding's "What ezCLI found" box) via one delegated click listener.
On success it calls the existing `reloadAgents()`.

**Mistake made and disclosed to Aryan during testing:** while verifying
`install_agent` rejects an agent with no install command, assumed
`claude-chat` had none — it actually shares Claude Code's, so the test
call ran a real `npm install -g @anthropic-ai/claude-code` against
Aryan's global npm packages, bypassing the confirm dialog (called the
backend directly via CDP, not through the UI). Checked immediately:
`claude --version` unchanged (2.1.302), so no actual damage, but npm left
a locked temp staging folder (`...@anthropic-ai\.claude-code-PNGIXC4I`)
it couldn't clean up (EPERM on `claude.exe`, still locked by something
on a later retry too — left it rather than fighting a lock). Lesson: test
the "no install command configured" path against a fabricated agent id
that doesn't exist at all, never against a real one assumed to lack the
field.

**v2.1.1 cont. (2026-10-18, Claude).** Aryan reported "the agents are also
broken and none of the models are working." Investigated live (debug build
run as an independent instance via a throwaway `identifier`, never touching
his running app): launched claude-code, opencode, codex, gemini and deepseek
— all reached `running` with populated model lists and correctly-built
commands. Sent a real prompt to a live Claude Code session; it landed on
Claude Code's own first-run "do you trust this folder" prompt (new session,
untrusted cwd), and `cliBlocker`/`prepareToSend` (unchanged since before
v2.1.0) correctly refused to type the message into it rather than silently
accepting. **Could not reproduce a broken state** — nothing in the v2.1.1
diffs touches model listing, catalog fetching, or session launch. The most
likely explanation for the report is this same trust/login-prompt stall
reading as "not working"; asked Aryan for repro specifics (which agent, what
the screen shows) since this remains open. If it recurs, check `cliBlocker`'s
regexes (`app.js` ~line 1146) against whatever the CLI's current prompt
wording actually is — that's the one place a silent mismatch would look
exactly like "nothing happens when I send a message."

Also added **Strata** (`public/features/strata.js`, Settings → Strata +
a header chip) — explicitly **opt-in only**, per Aryan's choice when asked,
not auto-installed or offered on download. Strata is a third-party MCP
tool-aggregator from Klavis AI (`https://klavis.ai`) that requires either a
Klavis account + per-app OAuth (hosted) or a locally self-run `strata-mcp`
CLI (`pipx install strata-mcp`) — there is no account-less public endpoint.
ezCLI does **not** create an account, call Klavis's API, or install anything;
it only persists a URL the user pastes (`prefs.strataUrl`, blank by default)
and, when a session's Strata chip is on, merges it into the same MCP-attach
mechanism PC control uses (`McpEntry`/`mcp_attach_args` in `lib.rs`, now
multi-server: Claude writes both `ezcli` and `strata` into one
`--mcp-config` file; Codex gets two `-c mcp_servers.<name>.url=` pairs;
OpenCode gets both in one `OPENCODE_CONFIG_CONTENT`). Rust-side
`validate_mcp_url` rejects anything but http/https even if the client-side
check in `strata.js` is bypassed (verified live: a `file://` URL is refused
before any process spawns). Live-verified end-to-end: a session launched
with both PC control and Strata attached got both entries in its written
MCP config, the header chip renders/hides correctly, and the Settings field
persists.
**v2.1.1 (2026-10-17, Claude).** Repo-wide bug scan after v2.1.0: fixed the
`Ctrl+Alt+G` team-chat shortcut being silently dropped (`KeyG` was missing
from `isAppShortcut`'s regex in `public/app.js`), cleaned up a handful of
clippy lints (`unused_mut`, `bool::then` → `then_some`, `sort_by` →
`sort_by_key`-style, a manual `is_file().then()` chain) with no behavior
change. Confirmed `cargo test --lib` crashes with
`STATUS_ENTRYPOINT_NOT_FOUND` on this box on *both* the new code and clean
`aacfcdd` — pre-existing local toolchain/test-harness breakage (likely from a
rustc update), not introduced here; the real binary builds and runs fine, so
verification relied on a dedicated unit test plus a manual build/run check
instead of the full suite. Someone with a healthy toolchain should confirm
`cargo test` is actually green.
PC control extended to OpenCode (and `deepseek`, which shares the OpenCode
binary) — the only other free-tier CLI besides Claude Code/Codex that we could
verify supports MCP: `opencode mcp` is a real subcommand, and the installed
`opencode.exe` strings contain `OPENCODE_CONFIG_CONTENT`, which OpenCode merges
over its own config at startup. `AgentDef::mcp_style()` gained `McpStyle::OpenCode`;
`mcp_attach_args` returns an env var (`OPENCODE_CONFIG_CONTENT={"mcp":{"ezcli":
{"type":"remote","url":...,"enabled":true}}}`) instead of CLI args; `SpawnArgs`
now carries a per-session `env: Vec<(String,String)>` that `pty_mgr::session_command`
applies after the nested-session-var cleanup. `agents.json`'s `opencode` entry
now ships `"mcp": "opencode"`; `merge_builtin` migrates existing users' stock
`opencode` entries from `"none"`. No frontend change needed — `pc_control` in
`AgentOut` already derives from `mcp_style().is_some()`, so the PC-control
toggle just lights up for OpenCode/DeepSeek. Gemini CLI (`--extensions`/
settings-based MCP) and Ollama (no CLI tool support at all) were investigated
but not wired up — left for a follow-up since they need more plumbing (Gemini:
a generated extension dir; Ollama: no path at all today).

Then PC control became *real*: the MCP server used to expose only a read-only
`screenshot`, so an attached model could see but not act. New `src/input.rs`
injects input via Win32 `SendInput`/`SetCursorPos` and the server gained
`move_mouse`, `click`, `scroll`, `type_text`, `press_key` (coordinates share
the screenshot tool's reported screen size). New `src/browser.rs` adds an
in-app browser the model drives: a second webview window (label `pc-browser`,
deliberately **outside** the capabilities manifest so the loaded page has no
ezCLI command access) plus tools `browser_navigate`, `browser_screenshot`
(a `PrintWindow` capture of just that window — `PW_RENDERFULLCONTENT` or the
WebView2 surface comes back black; needs the new `Win32_Storage_Xps` feature),
`browser_click`/`type`/`key`/`scroll`/`nav`. `mcp_server` now routes three tool
families (screenshot / control / browser) through three hooks behind the one
consent guard; the consent dialog and toggle tooltip were updated to say
mouse/keyboard control is included. `capture.rs` gained `window_client(hwnd)`.
Scroll direction was unified: positive dy = down, positive dx = right, for both
`scroll` and `browser_scroll`.

Scan results this session: all JS passes `node --check` and is loaded by
index.html; every `hooks.*` push target exists and is emitted; every frontend
`invoke(...)` command is registered in `generate_handler!`; `agents.json` is
valid; no panics/`unwrap` outside tests or the standard Tauri `.run().expect`.
**Live-verified after the scan.** The installed app held the single-instance
lock (it's keyed by `tauri.conf.json`'s `identifier`, not the exe path), so a
second debug build couldn't open while it was running. Rather than close the
user's live session, built a copy with a throwaway identifier
(`com.aryansingh.ezcli.livetest`, never committed — reverted + rebuilt
immediately after) so it ran as a fully independent instance, own WebView2
profile, alongside the real app. Drove the real `ezcli-mcp` HTTP server
directly (same transport a CLI uses) with a live Claude Code session's actual
token, bypassing the model so it cost no API usage: `initialize` → `tools/list`
(all 13 tools present) → `screenshot` (real 1920x1080 desktop, downscaled to
1280x720) → `move_mouse` → `scroll` no-op → a malformed call correctly
rejected with -32602 → `browser_navigate` (opened `pc-browser`, loaded
example.com) → `browser_screenshot` (`PrintWindow` capture, not black —
confirms `PW_RENDERFULLCONTENT` works on the WebView2 surface) → `browser_nav`
back. Also navigated to a second real site and ran `browser_scroll`; hit a
Google CAPTCHA there (incidental, unrelated to this code — did not attempt to
solve it). Cleaned up the test session/instance/temp files afterward.
**v2.1.0 (2026-10-17, Claude).** Done: free-only models (Ollama Cloud filtered in
Rust, OpenCode zero-cost text models + a fixed 12-model baseline, Step 5 Preview
is paid so it is an opt-in Settings toggle), first-run dialog fixed, composer
submit via bracketed paste + CLI-prompt guard (Codex's update prompt defaults to
"Update now"), importer rewritten (junk hidden, Codex added, lazy parse), Sessions
sheet + permanent local memory + native resume (`claude --session-id/--resume`,
`codex resume`), team chat (`team.js`, `group.rs`, per-agent `headless` recipes,
failover via `fallbackModels`), VS Code extension parser fix (fork session).
A parallel session also added `usage_live.rs`/`usage.js` (live usage from CLI files).
NOT done: GitHub sign-in sync of sessions and handoffs into the user's repo (needs
an OAuth app client id from Aryan; plan: device flow, `gh auth token`, or pasted
token; private repo `ezcli-memory`; scrub secrets before upload). Gemini one-shot
and Ollama team turns are untested (no auth / no local model). Freebuff has no
one-shot mode and lists paid models only inside its own picker.
**v2.0.0 — the 18-feature release + liquid glass (2026-10-16, Claude).**

Aryan asked for every proposed feature in one release, then a liquid glass
look, then release + new screenshots. Architecture: new backend modules
(`features.rs` commands, `health.rs`, `transcripts.rs`, `updater.rs`,
`remote.rs` + `remote_page.html`, `tray.rs`; `pty_mgr` keeps a 256 KB output
`Tail` per PTY). Frontend features are separate scripts in `public/features/`
that plug into `hooks` in app.js (`boot/output/idle/exit/launched/closing/
tabs/view/shortcut`) or wrap global function declarations (`selectSpace`,
`applyTheme`, `renderChanges`, `sendComposer`, `renderHome`, `fitActive` —
keep these as `function` declarations, not consts). `attachPty()` was split
out of `launch()` so a second window can adopt a running PTY.
- Window-creating commands (`open_window`, `open_web_chat`, `notify`) MUST be
  async: sync versions deadlock the main thread on Windows (verified).
- Compare = several real sessions with a shared `compareGroup`, grid layout,
  "Send to all" broadcasts typed text (attachments only to the focused one).
- Updater installs only when the release has `<installer>.sha256` and the
  download matches; `release.yml` now produces those, plus macOS DMG, Linux
  deb/AppImage (Tauri CLI .tgz on Linux) and the `vscode-ezcli` .vsix.
- Remote view: off by default, 128-bit token path, LAN HTTP, typing is a
  second confirmed switch and resets when the view stops.
- Web chat windows (`web-*`) are deliberately outside capabilities.
- Antigravity desktop app ships no CLI; `%LOCALAPPDATA%\agy\bin` is now a
  well-known PATH dir. Aryan has not installed the CLI yet.
- Liquid glass (`features/glass.css|js`, default; Settings has Solid):
  backdrop blur + `url(#liquid-lens)` SVG displacement on small controls,
  aurora backdrop, transparent xterm (`allowTransparency` at construction).
Tests: 70 Rust (10 opt-in ignored), 12 Node, 5 extension. CDP-verified every
feature live except: real phone connection to remote view (server tested from
Rust), installing an update (no checksummed release existed before 2.0.0), and
macOS/Linux runtime (CI builds only).

**v1.4.0 — full bug pass, price labels, live Codex models (2026-10-16, Claude).**

Bug pass: clippy (style lints only), 56 Rust + 12 Node tests, impeccable
detector clean, CDP smoke over settings/usage/import/themes/every model
menu/explorer and a live launch of every installed agent (no prompts).
Fixed: git porcelain now `-z` (spaced/unicode paths) and `-unormal` (an
untracked folder is one row; cli-gui reported 7,304 files), git runs with
CREATE_NO_WINDOW + `effective_path()`, untracked-folder diff shows a file
count; child PTYs drop Claude Code nested-session env markers
(`NESTED_SESSION_VARS` in pty_mgr.rs); console-host titles are ignored for
tab names; terminal refits via ResizeObserver when the composer grows
(v1.3.1); `ollama list` cloud aliases (`:cloud`/`-cloud`) are excluded from
Ollama Local. New: `modelPricing` in agents.json (Ollama Local + Freebuff
free; Ollama Cloud free list = gpt-oss:120b, gemma4:31b, nemotron-3-ultra —
Ollama does NOT publish this; based on a Sep 2026 third-party probe, edit when
it changes). Codex models come from `codex debug models` (`visibility:"list"`
only); stock configs with the old gpt-5 list migrate.
Not done: the GitHub repo sidebar still shows a cached `@claude` contributor;
API contributors = Aryansingh0783 only and no commit carries a trailer.

**v1.3.0 — images and videos in chat (`612d442`, 2026-10-16, Claude).**

Aryan: "does not have option to add video and images in chat". New
`src-tauri/src/media.rs` (`save_pasted_image`, `stage_attachment`,
`extract_video_frames`, startup prune of `~/.ezcli/attachments` >7 days) and a
rewritten attachment block in `public/app.js` (Attach button for every agent
whose `imageTransport` isn't `none`, Ctrl+V of images, `tauri://drag-drop`).
Routes, each verified live over CDP without submitting a prompt:
- Claude Code / Claude / Codex (`PASTE_ATTACH_AGENTS`): each path is sent as
  its own bracketed paste; both CLIs show `[Image #n]` in their composer
  (Codex attached 7 at once). Falls back to quoted path text if bracketed
  paste is off. Claude was tested in `F:\WORK` because it shows a trust prompt
  in untrusted folders; do not accept that prompt on Aryan's behalf.
- OpenCode / Gemini: `@relative` mention; files outside the folder or with
  spaces are copied into `<cwd>/.ezcli-attachments/` (self `.gitignore` `*`,
  sanitised names).
- Ollama: plain absolute path in the prompt (multimodal models only).
- Video: Gemini native `@video`; others get 6 ffmpeg frames (`ffprobe`
  duration, mid-slice timestamps, ≤1280px JPG). Missing ffmpeg → toast with
  `winget install Gyan.FFmpeg`. Opt-in test `real_ffmpeg_samples_frames_from_a_clip` passes.
Not verified: a real model answer about an image (needs a paid/cloud prompt or
a local vision model download — ask Aryan first). Antigravity untested (not
installed), keeps quoted path text.

**v1.2.2 — clearer "not installed" state (`e71ac23`, 2026-10-16, Claude).**

Acceptance pass of Codex's v1.2.1 work: 12 Node + 44 Rust tests green,
design detector clean, debug build launches, live CDP check shows every
installed CLI detected (incl. Ollama at `E:\Programs\Ollama`). Remaining gap
from Aryan's friend's report ("all agents not installed" while the desktop
apps were installed): Claude Code/Claude/Codex had no `install` hint and the
toast said "point agents.json at its executable". Now `agents.json` carries
`npm install -g @anthropic-ai/claude-code` / `npm install -g @openai/codex`,
`merge_builtin` adds a missing hint to unchanged stock entries, and the
toast names the missing command, says a desktop app is not the CLI, and
copies the install command on click. GUIDE troubleshooting updated; README's
stale `ezCLI_1.0.0` MSI name fixed. 45 Rust tests pass.

Still open: live Ollama Cloud prompt test needs Aryan to run `ollama signin`
himself first (ignored test
`live_ollama_cloud_answers_through_the_ezcli_launch_path` spends cloud quota).

**Fresh model/session routing — COMPLETE (`5946989`, 2026-10-15).**

Aryan reported that changing a Model pill appeared to do nothing and every
new chat reopened the same provider-side conversation. This was two connected
launch-flow bugs, not a model-provider failure:

- The active-session Model menu previously changed only the pill's local
  metadata. CLI model flags are launch-time options, so the already running
  process continued on its original model.
- ezCLI persisted a mode per agent. Selecting Continue/Resume once meant all
  later tabs inherited provider-global commands such as Codex `resume --last`,
  Claude/OpenCode/Freebuff `--continue`, or Gemini `--resume latest`. A
  parked tab could do the same after an app restart. Those commands do not
  identify an ezCLI tab; they reopen the CLI's latest external conversation.

The repaired behavior is:

- Choosing another model in a session confirms the consequence, terminates
  the previous PTY, and launches a fresh CLI process with the chosen model.
  Terminal scrollback stays visible locally, separated by a clear new-session
  marker. The success toast appears only after the replacement process is
  actually running.
- Built-in Continue/Resume modes now declare `resumesSession: true`. Legacy or
  custom configs without that field are conservatively recognized from their
  ids/arguments. At boot, stale saved Continue/Resume choices are reset for
  both preferences and parked snapshots. An explicit Continue/Resume choice
  from the home screen is honored for one tab only, then the next new chat
  returns to a fresh mode. Duplicate/reopen paths also start fresh.
- A per-session launch epoch prevents an older asynchronous `start_session`
  result, data event, error, or Stop action from overwriting a newer model
  switch or leaving an orphaned PTY alive.
- Rust now refuses a stale static model id instead of silently omitting its
  model flag and running the provider default. Dynamic catalogs still require
  a backend-fetched selected model, so Ollama Local/Cloud cannot bypass their
  explicit live-catalog selection requirement.

Validation for `5946989`:

- `node --check public/app.js` and `node --check public/session-routing.js`;
  `node --test test\\usage-parser.test.cjs test\\session-routing.test.cjs`:
  **12 passed / 0 failed**.
- `powershell -ExecutionPolicy Bypass -File scripts\\test-rust.ps1`:
  **44 passed / 0 failed / 7 deliberately ignored** (the ignored checks use
  real installed CLIs, screen capture, or paid/cloud usage).
- `cargo tauri build --debug --no-bundle` passed at
  `E:\rust\target-ezcli-path-build\debug\ezcli.exe`; `WebView2Loader.dll` is
  already beside it. `git diff --check` and agents.json parsing passed.
- No sign-in, model prompt, provider/cloud use, push, tag, release, or
  publication occurred. `threejs-animation-multiple-preview/` remains an
  unrelated untracked workspace and was not touched.

**Windows CLI discovery and launch repair — COMPLETE (`3b82671`, 2026-10-15).**

This fixes the exact report where a CLI is installed but ezCLI shows it as
missing. A desktop app launched through Explorer inherits the PATH that existed
at sign-in; after npm, WinGet, a native CLI installer, or a custom Ollama
install, that inherited PATH can be stale until the user signs out and in.
On this machine, `E:\Programs\Ollama\ollama.exe` existed and the fresh HKCU
registry PATH contained `E:\Programs\Ollama`, while the running process PATH
did not.

- `agents::effective_path()` now reads the expanded machine and user registry
  PATH values afresh, adds conventional per-user CLI-install directories, then
  retains the inherited PATH as a fallback. It removes duplicate directories
  case-insensitively and always prioritizes the fresh sources.
- ezCLI uses that same computed PATH both to discover a CLI and to launch its
  interactive PTY/catalog process. Therefore an npm shim such as `claude.cmd`
  or `opencode.cmd` can find `node` even if the desktop process started before
  npm changed PATH.
- `.cmd`/`.bat` shims now run through the trusted system `cmd.exe` with
  `/d /v:off /c call`, which works with a CLI path containing spaces even when
  Windows 8.3 aliases are disabled. Since `cmd.exe` reparses these tokens, the
  launcher explicitly rejects paths/options with CMD control characters rather
  than executing an unintended command.
- Validation: `scripts\test-rust.ps1` passed **42 passed / 0 failed / 7
  ignored**. The new normal (offline) PTY test models a stale PATH, discovers a
  fake `.cmd` CLI from fresh sources, and proves its dependency is found through
  the child PATH. `git diff --check` and `node --check public/app.js` passed.
  A fresh debug build completed at
  `E:\rust\target-ezcli-path-build\debug\ezcli.exe`.
- No sign-in, model prompt, download, Ollama Cloud usage, push, tag, release,
  or publication occurred. The live Cloud-answer test is deliberately ignored
  and requires both `EZCLI_LIVE_OLLAMA_TEST=1` and an explicit
  `EZCLI_OLLAMA_TEST_MODEL` alias.

**Distribution note — v1.2.1 is live (2026-10-15).** GitHub Actions run
[`38779517478`](https://github.com/Aryansingh0783/ezCLI/actions/runs/38779517478)
completed successfully for annotated tag `v1.2.1` at `715efa8`; it built,
uploaded, and attached exactly `ezCLI_1.2.1_x64_en-US.msi` (2,076,672 bytes,
SHA-256 `e31997ce1b4ff4ef4d1bdca679330952b1d31073ad0c289fb563b47d73f65839`).

The briefly published `v1.2.0` GitHub release was **retracted** before this
replacement was cut. Its application build was correctly v1.2.0, but the old
workflow restored a cached target directory then chose the first `*.msi`, which
was a stale v1.1.0 installer. `715efa8` now clears only cached MSI output,
requires a tag/configured-version match, and selects the exact versioned MSI;
the source tag remains immutable but has no published release. Do not retag it.

**Claude review of Codex's 7fac9ef..b949304 (2026-10-15, Opus 5.5): correct and
careful, with one real bug, now fixed.**
- BUG FIXED `f67b41b`: npm `.cmd` shims were launched as `cmd.exe /d /s /c
  <path>`. `/s` strips the quotes around a shim path with a space, so for any
  Windows user whose username has a space NO npm CLI (Claude Code, Codex,
  OpenCode, Gemini, Freebuff) could start. Now `cmd.exe /d /c <8.3 short path>`.
  Real-PTY tests cover a plain path, a spaced path, and a quoted spaced argument.
- Verified independently: Rust 39/39 + live Ollama Cloud catalog (18 aliases) +
  real OpenCode shim start; Node 7/7; `git diff --check`.
- Verified true (web): Gemini CLI no longer serves personal Google accounts;
  Antigravity CLI `agy` is the replacement (antigravity.google/docs/cli/install).
- Reviewed safe: catalog fetch (System32 curl, fixed URL, `--disable`, caps),
  remote-name allowlisting before argv, DXGI probe release order, innerHTML sites.
- Cosmetic `b188b64`: Ollama notice rendered literal backticks.
- First look at the REAL fresh build (`E:\rust\target-ezcli-ollama-cloud\debug\ezcli.exe`,
  built with f67b41b+b188b64), via screenshots:
  - OK: all 10 agents listed; Free badges on OpenCode / Antigravity / Ollama
    Local / Freebuff, none on Gemini CLI; uninstalled agents greyed "not
    installed"; parked tabs from a previous run restored; home hero + pills intact.
  - FIXED `d221a62`: Model pill value was clipped mid-word (`nemotron-3-ultra-`);
    the value span inherited display:flex, which disables text-overflow. Now it
    ellipsizes and the full value shows on hover. Needs a rebuild to see it.
  - UNCONFIRMED: clicking the Model pill showed no menu within ~3 s. The check
    was interrupted (Aryan began using the PC), so re-test before calling it a
    bug: it awaits `opencode models` (~1.5 s) before opening.
  - Note: `open_application "Ezcli"` launches the INSTALLED v1.1.0 MSI, not the
    debug build. Focus the debug window by PID instead.
  - Aryan's older debug window (pid 21880) still runs; its title shows the npm
    cmd title-pollution bug that b949304 fixed. Left untouched.

**Post-PR 4c — Cloud-first Ollama, PC guidance, and truthful agent capability
UX (CODE COMPLETE in `b949304`; human desktop click-through still needed).**

Aryan's latest direction was to detect the user's PC and route Ollama use to
Cloud models rather than silently limiting choices by local GPU capacity. The
implementation deliberately does **not** install software, sign a user in,
download a model, launch a paid/cloud model without a user choice, or read an
API key.

- `src-tauri/src/system_profile.rs` returns only coarse, read-only facts: logical
  CPU threads, total RAM, and the largest non-software GPU's dedicated VRAM. On
  this PC it returned **16 CPU threads, 31 GiB RAM, NVIDIA GeForce RTX 5070,
  11,943 MiB VRAM**. Missing DXGI/RAM information fails closed to `null`; it
  cannot prevent the app from launching.
- `Ollama Local` and `Ollama Cloud` are separate agents. Local lists only
  existing `ollama list` models. Cloud gets the live public catalog from
  `https://ollama.com/api/tags`, derives the exact signed-in CLI alias, then
  launches only `ollama run <chosen-alias>`. For example,
  `gemma4:31b` maps to `gemma4:31b-cloud`, while `kimi-k3` maps to
  `kimi-k3:cloud`.
- The Cloud menu must have an explicit fresh model choice before a PTY may
  launch. A stale saved choice is rejected in both the frontend and Rust; a
  failed start retains the user's typed prompt, and switching an active tab to
  Cloud first obtains/validates the destination model so it cannot terminate
  the current CLI prematurely.
- Cloud inference is remote, so detected hardware never filters its catalog.
  Entries with nonzero published sizes are shown before unreported-size entries
  only as a browsing hint, **not** as a quality/coding ranking or auto-choice.
  Ollama account access and quota are enforced by the user's signed-in CLI.
- Cloud catalog retrieval uses only `%SystemRoot%\System32\curl.exe` with a
  fixed, bounded URL/argument list—not a `curl` resolved from a user-writable
  PATH. On a non-Windows build it retains the existing PATH resolver.
- The agent set also now includes Antigravity (`agy`) as the personal Google
  route. Gemini CLI stays available for API-key, Vertex AI, or enterprise
  configurations; its retired personal-Google flow is explicitly explained.
- The composer offers a local `@path` **image reference** picker only for
  OpenCode and Gemini. It does not upload image data, and its provider-side
  vision handling still needs a real UI/CLI click-through. The UI deliberately
  hides unimplemented clipboard/launch-time image controls for Claude,
  Antigravity, Codex, and Ollama rather than pretending they work.
- The app filters shell executable titles (for example `cmd.exe`) so a Windows
  npm shim cannot overwrite a session tab with `C:\WINDOWS\system32\cmd.exe`.
- README now documents the free/backend matrix, Cloud versus Local boundary,
  manual `ollama signin`, and image-reference limits. The global Codex plugin
  warning from the incompatible `code-modernization` Claude hooks schema was
  addressed outside this repo by disabling only that plugin in Codex's config;
  its backup is `C:\Users\Aryan\.codex\config.toml.ezcli-plugin-warning.bak`.

Validation completed for `b949304`:

- `node --check public/app.js`, JSON parse, and `git diff --check` pass.
- `powershell -ExecutionPolicy Bypass -File scripts\test-rust.ps1`: **36 pass,
  6 ignored**.
- Opt-in live public-catalog test:
  `scripts\test-rust.ps1 --ignored --nocapture real_ollama_cloud`: **18 Cloud
  aliases** returned and parsed. It neither installs Ollama nor signs in nor
  calls a model.
- `cargo tauri build --debug --no-bundle` passed with the external mingw path,
  producing `E:\rust\target-ezcli-ollama-cloud\debug\ezcli.exe` with
  `WebView2Loader.dll` beside it. The currently open
  `E:\rust\target\debug\ezcli.exe` is an older binary; it does not hot-reload
  these source changes.

Exact next validation (human desktop click-through): close the older debug app,
launch the new separate build, choose **Ollama Cloud**, confirm the detected-PC
advice and live Model menu, select an alias, then run `ollama signin` yourself
and send a short prompt. Ollama was not installed or authenticated during this
work. No push, tag, release, or publication occurred. Do not claim universal
Claude plugins/connectors or provider-model retraining: those require
provider-specific authentication/contracts and a separate explicit product
decision.

**PR 4b — PC control over MCP, attached only while granted (COMPLETE; historical
design record)** (Claude, 2026-10-15). Aryan chose this over always-on tools so PC control costs
zero tokens unless switched on.

Design (verified against the installed CLIs, see `claude --help`, `codex mcp add --help`):
- `src-tauri/src/capture.rs` (new, cfg(windows)): GDI BitBlt of the primary
  monitor -> BGRA -> RGB, downscaled to max 1280 px wide (image tokens are the
  cost), PNG via the `png` 0.17 crate already in Cargo.lock. `windows` 0.62 with
  Gdi features as a direct dep (also already in the lock). Non-Windows: error.
- `src-tauri/src/mcp_server.rs` (new): one loopback HTTP listener on
  `127.0.0.1:0`, started at app launch. Streamable-HTTP MCP, JSON responses only
  (no SSE; GET/DELETE -> 405). Endpoint `POST /mcp/<token>`; token = 128-bit
  random hex per granted PTY, mapped to the PTY id. Host header must be loopback.
  Methods: initialize, notifications/initialized (202), ping, tools/list,
  tools/call. First and only tool: `screenshot` (read-only). Every call goes
  through `lib.rs::pc_control_allowed` (grant AND live PTY).
- Launch wiring: `start_session` gets `pc_control: bool`. When true, the backend
  (never the frontend) generates the token, grants the new PTY id, and appends:
  - Claude Code: `--mcp-config <%TEMP%\ezcli-mcp\<pty>.json>` (file holds the
    URL incl. token; deleted on revoke/exit).
  - Codex: `-c mcp_servers.ezcli.url=http://127.0.0.1:<port>/mcp/<token>`.
  Per-agent style from an optional agents.json field `mcp` ("claude" | "codex" |
  "none"); default inferred from the command name so existing user configs work.
- Frontend: the PC-control chip now RELAUNCHES the session with/without PC
  control (confirm dialog says it restarts the CLI). Revoke = relaunch without.
- Input injection (click/type) comes after screenshot is validated end to end.

**Aryan's top priority (2026-10-15): free users must get a working coding
agent with every ezCLI feature.** Verified fact: Claude Code itself does NOT
run on the Claude Free plan (Anthropic server-side gate; pricing page lists it
"No" on Free). ezCLI must NOT try to bypass that. Agreed route for free users:
- **PR 4c (next after 4b): free agents.** Add to agents.json + detection +
  first-run wizard routing: **Gemini CLI** (free w/ Google account, MCP-capable),
  **Freebuff** (`npm i -g freebuff`, free/ad-supported), **local model** via an
  open-source agent + Ollama, and keep **Codex** labeled "may be free on
  ChatGPT Free (limited)". Wizard must route a user with no paid plan to one of
  these instead of a paywall error. Verify each CLI's real flags/MCP support
  with `--help` before writing its entry.
- Claude for free users = claude.ai chat via the experimental web backend (PR 5).
- **"Access to all the free models" (Aryan, 2026-10-15):** serve this through ONE
  multi-provider open-source agent (OpenCode, npm `opencode-ai`) rather than a
  CLI per model: OpenRouter's free `:free` models (one free key), Ollama local
  models, Gemini. Fill the Model pill from live catalogs (OpenRouter public
  model list filtered to $0 pricing; `ollama list`) instead of a hardcoded list.
  A catalog fetch is not telemetry, but make it explicit (refresh button), never
  per-turn.
**Historical planning snapshot — superseded by the later approved global npm
installs:** gemini / freebuff / opencode / aider / ollama were NOT installed
here (only claude + codex). npm versions seen: freebuff 0.2.27,
  @google/gemini-cli 0.64.0, opencode-ai 1.19.0. Installing them to read real
  `--help` output needs Aryan's approval (downloads). Ollama is a large separate
  installer plus multi-GB models: detect it, don't install it.

**PR 4b status: COMPLETE.** End-to-end verified (`dae31d6`, Aryan approved the
token spend): live Claude Code called `screenshot` through the server, 1 counted
call, replied `1280x720`. Codex attach not yet run end to end.

**PR 4c: COMPLETE — free agents + live-model catalogs** (Claude implementation;
Codex validation and launcher repair, 2026-10-15). Installed with Aryan's
approval: opencode, gemini, freebuff (global npm).
- [x] Backend `8c7f92d`: agents.json entries (flags from real --help), built-in
  merge into existing configs, `modelsFrom` catalogs (`agent_models` command,
  validated provider/model lines, start_session only accepts fetched ids),
  detection routes no-paid-plan users to a free agent. 19/19 Rust tests; live
  OpenCode catalog returned 10 key-free models.
- [x] Frontend `56773cd`: catalog-backed Model menu, Free badges, onboarding
  reason + copyable install commands. No new detector findings.
- [x] Local app build fixed (`ab02532`): crate-type is now rlib only; the
  mobile cdylib hit the GNU 65,535-export limit. Build output:
  `E:\rust\target\debug\ezcli.exe` (built; launches and opens the "ezCLI" window;
  later validation is recorded below).
- [x] Real debug build and launch: `cargo tauri build --debug --no-bundle`
  succeeded after `7fac9ef`; `E:\rust\target\debug\ezcli.exe` is responsive
  with `WebView2Loader.dll` already beside it. The host's desktop automation
  bridge cannot enumerate this Tauri window, so it could not perform a visual
  click-through on this machine. The source now keeps the home hero and Agent /
  Model / Mode pills, adds an Effort pill when a CLI supports it, frames the
  first-run configuration, constrains long model labels, and keeps a live-model
  menu inside the viewport.
- [x] Live OpenCode checks: `opencode models` returned ten catalog entries;
  npm's `.cmd` shim started successfully through the same native PTY path as
  ezCLI; `opencode/deepseek-v4.1-flash-free` answered the short prompt with
  `EZCLI-OK` at reported cost `$0`. The programmatic route validates the exact
  agent command and PTY path, not a substituted model provider.
- [x] README free-user section + backend matrix (`ecac5b8`): availability,
  install commands, live-catalog behaviour, and the Claude Code/Codex-only PC
  control boundary are documented.
- [x] Launcher repair (`7fac9ef`): Windows `.cmd`/`.bat` npm shims are launched
  through `cmd.exe`; inherited `NO_COLOR` is removed before forcing terminal
  colour; old built-in configs receive safe effort options without replacing a
  custom command; the Claude chat preset is always denied PC control.
- [x] To re-see onboarding, set `onboarded:false` in localStorage `ezcli.v2`.
  On this machine all three free CLIs are installed, so install rows are
  intentionally absent; they appear only for a missing free CLI.
Gemini requires a Google sign-in; Freebuff completes its own setup on first use.

Steps:
1. [x] capture.rs (`55ac632`). Real capture verified: 1920x1080 -> 1280x720,
   184 KB PNG, 0.19 s (`test-rust.ps1 --ignored --nocapture real_screen`).
2. [x] mcp_server.rs (`3f8e52b`). Hooks-based so tests run the real listener
   over loopback HTTP with stub guard/capture. 13/13 Rust tests pass.
3. [x] launch wiring (`e0a6333`) + frontend relaunch flow (`c627479`).
   15/15 Rust tests, node check + 7 parser tests pass.
4. [x] loopback protocol test with real HTTP; live Claude Code screenshot run
   completed in `dae31d6` with Aryan's approved model-token spend
5. [x] README permissions model (`ffea610`)

**Earlier this session — Claude picked up PR 4 (Opus 5.5).** Review of Codex PRs 1–4 done.
Working now, in order:
1. [x] Fix PR 3 import truncation (`7bf51d0`): collect path+mtime for every
   transcript, sort newest-first, then cap at 600.
2. [x] Harden PR 4 on the Rust side (`7bf51d0`): grants refused for non-live
   PTYs, `kill_session` revokes, `lib.rs::pc_control_allowed` requires grant AND
   live process. Future native actions must call that guard, not `allowed()`.
3. [x] Local: DONE. All PRs 1–4 Rust compiles with 0 errors / 0 warnings;
   6/6 Rust unit tests pass via `scripts\test-rust.ps1`. Cargo.lock synced
   (`8fa5716`, no new deps — it predated dialog/opener + 1.1.0).
   CI: in progress (run 38719087611, workflow_dispatch on main, no release).
   Original plan, approved by Aryan — BOTH build paths:
   a. Local: niXman mingw-w64 `x86_64-16.2.0-release-posix-seh-ucrt-rt_v14-rev1.7z`
      (102.9 MB) extracted to `%LOCALAPPDATA%\mingw-builds\mingw64` (outside the
      repo), its `bin` prepended to PATH for cargo; plus `rustup component add
      rustfmt`. Then `cargo test` + `cargo check` in `src-tauri`. Updating
      `Cargo.lock` is legitimate here (it predates the 1.1.0 bump + opener plugin).
   b. CI: push local commits to origin/main and `gh workflow run release.yml`
      on main (no tag => attach-to-release step is skipped). Approved by Aryan.
No native PC-control action until Rust builds and tests pass.

**Previous state — PR 4: local PC-control permission foundation** (Codex, 2026-10-15)

Prerequisites complete: PR 1 (`c951ecb`), PR 2 (`58ce7b9`), and PR 3
(`fa212ab feat: add read-only Claude Code chat import`).

Goal: establish explicit, per-session, revocable local-control permission state
before any action reaches the host. The capability must be visibly disabled by
default, backend-independent, and never grant itself from a prompt or CLI output.

Files expected to be touched:
- `src-tauri/src/pc_control.rs` (new) — permission state and deliberately
  narrow local-control command surface.
- `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml`, and `capabilities/` — command
  wiring and only the minimum required native permission/dependency changes.
- `public/app.js`, `public/index.html`, `public/styles.css` — visible session
  permission chip and revoke flow, preserving the home hero/pills.
- `README.md` — exact permission boundary and supported actions.

Steps:
1. [x] Audit the existing session lifecycle and Tauri ACL/capability boundary;
   identify where permission state can be tied to the app's session id.
2. [x] Define minimal, testable grant/revoke semantics and a deny-by-default
   command guard. Do not install an input/screenshot crate before this boundary
   is explicit.
3. [x] Add a per-session UI chip with an intentional grant confirmation and
   immediate revoke, with no home-screen redesign.
4. [ ] Add only the action implementations that can be validated locally, then
   document exact OS/dependency limitations without faking a control run.
5. [ ] Validate, commit code, and refresh this handoff checkpoint.

Checkpoint committed in `c47486e` (with handoff commits `1e033a9` and
`9f6b034`): `src-tauri/src/pc_control.rs` defines a
deny-by-default `DashSet` grant store plus a unit test; `lib.rs` exposes only
`set_pc_control`; and the session header now has a visible grant/revoke chip.
The frontend keys consent to the current live PTY id and revokes it on process
exit, tab close, and relaunch. No input injection, screenshots, shell command,
or dependency change has been added yet.

Native-library audit: current Enigo supports Windows input simulation but its
current 0.6.1 release requires Rust 1.87; ezCLI declares Rust 1.77. Do not add
that release without an explicit Rust-version upgrade decision. The current
Tauri shell also cannot run Rust validation because the committed lock needs an
update under `--locked` and its GNU toolchain lacks `rustfmt`.

Known local validation limit: Rust builds currently stop before compilation
because `Cargo.lock` needs an update under `--locked`, and `rustfmt` is missing
from the active GNU toolchain. Preserve this limit unless it is safely resolved;
do not commit unrelated lockfile churn.

Exact next step: read `pty_mgr.rs`, `lib.rs`, `Cargo.toml`, and the Tauri
capability manifest to establish the permission boundary and action constraints.
Then review `enigo` and screenshot capture support for this exact Windows GNU
toolchain before choosing a narrow first native action; do not claim PC control
works until an action has been locally validated.

Shipped before this PR: v1.1.0 (MSI on the release). `main` was @ `fd455be`
when PR 1 started; latest tag `v1.1.0`.

## 6. Session log (append one line per working session)

- 2026-10-15 — Claude (Opus 4.8): shipped v1.1.0 (session persistence, promoted
  model picker, usage view, home-folder fix, polish). Captured the approved
  Next-Iteration plan above. PRs 1–6 not yet started.
- 2026-10-15 — Codex: completed PR 1 in `c951ecb`; added privacy-preserving
  backend detection, an optional modeless first-run picker, and per-session
  backend switching. Local frontend checks passed; Rust build is blocked by the
  known GNU toolchain gap, so no release/CI run was started.
- 2026-10-15 — Codex: completed PR 2 in `58ce7b9`; added a responsive
  active-session usage strip that reads only recognized PTY telemetry, plus
  seven parser tests. Home hero and Agent/Model/Mode controls remain unchanged;
  no live Tauri build was possible on this machine.
- 2026-10-15 — Codex: completed PR 3 in `fa212ab`; added read-only Claude Code
  discovery, normalization, opaque in-memory import ids, and a Settings-based
  preview picker. Other stores remain unavailable pending real-format evidence;
  Rust compilation could not start because of the pre-existing lock/toolchain
  issue, so no build or release was attempted.
- 2026-10-15 — Codex: checkpointed PR 4 in `c47486e`; added explicit,
  per-live-PTY PC-control consent with confirmation and automatic revocation.
  No host-control action or dependency was added. Tree is clean and work is
  now handed back to Claude for the next validated native-action decision.
- 2026-10-15 — Claude (Opus 5.5): reviewed Codex PRs 1–4 (sound); fixed import
  truncation (newest-first) and made PC-control revocation backend-enforced.
  Got local Rust builds working (mingw-w64 outside repo + `scripts\test-rust.ps1`)
  and a non-release CI build (green). Shipped PR 4b: loopback MCP server + real
  screen capture, attached only while granted; verified end to end with live
  Claude Code (`dae31d6`). Built PR 4c backend + frontend (free agents, live
  model catalogs, free-user routing). Handed off mid-4c: local debug app build
  was running (`cargo tauri build --debug --no-bundle`), app not yet launched.
  Local `main` is ahead of origin from `748237d` onward; NOT pushed.
- 2026-10-15 — Codex: completed PR 4c implementation validation and repaired
  the launcher configuration UX. `7fac9ef` adds supported Claude/Codex effort
  levels, a framed first-run agent/model/effort chooser, viewport-safe model
  menus, Windows npm-shim PTY launch support, and the Claude Code/Codex-only
  PC-control boundary. The debug build at `E:\rust\target\debug\ezcli.exe`
  builds and launches; 24 Rust tests pass (five real-environment checks are
  intentionally ignored by default); `opencode models` returned 10 entries;
  and a live free OpenCode prompt returned `EZCLI-OK` at reported `$0` cost.
  `ecac5b8` documents free users and the backend matrix. The local desktop
  automation bridge could not enumerate the Tauri window, so final visual
  click-through remains a human sign-off. No push, tag, release, or publication
  was performed.
- 2026-10-15 — Codex: committed `b949304` for Cloud-first Ollama routing and
  read-only PC-profile guidance. Cloud aliases come from the live public Ollama
  catalog and require an explicit signed-in CLI launch; hardware informs only
  Local-versus-Cloud guidance. Hardened stale-model/session-switch behavior,
  fixed the system-curl catalog client, added Antigravity/Gemini migration UX,
  and kept image references truthful. Standard Rust tests: 36 pass, 6 ignored;
  live catalog test returned 18 aliases; a separate debug build succeeded.
  No Ollama install/sign-in/model call, push, tag, release, or publication.
- 2026-10-15 — Claude (Opus 5.5): reviewed Codex's PR 4c follow-ups and Cloud
  Ollama work (sound). Fixed npm shim launch for user paths with spaces
  (`f67b41b`), Ollama notice markup (`b188b64`). 39/39 Rust tests.
- 2026-10-15 — Codex: completed interrupted Windows CLI-discovery work in
  `3b82671`. ezCLI now refreshes the registry PATH and standard CLI directories
  before detection, gives that exact PATH to spawned PTYs/catalogs, and safely
  launches spaced npm `.cmd` shims without relying on 8.3 names. Hermetic
  stale-PATH/child-dependency coverage plus the full suite passed (42 pass,
  7 deliberate opt-in skips); a separate v1.2.0 debug build succeeded at
  `E:\rust\target-ezcli-path-build\debug\ezcli.exe`. No cloud prompt, sign-in,
  release, push, tag, or publication occurred. The unrelated untracked
  `threejs-animation-multiple-preview/` directory was preserved.
- 2026-10-15 — Codex: committed `5946989` to make active model changes launch
  a fresh, selected-model PTY rather than merely relabeling the session. Fixed
  provider-global Continue/Resume carry-over across new/parked tabs, added
  launch-epoch race protection, and rejected stale static model ids in Rust.
  Validation: 12 Node tests and 44 Rust tests pass (7 opt-in tests ignored),
  plus a successful debug Tauri build at
  `E:\rust\target-ezcli-path-build\debug\ezcli.exe`. No provider use or
  publication; the unrelated Three.js preview remains untracked.
- 2026-10-15 — Codex: published the corrected v1.2.1 GitHub release after
  retracting an immediately detected faulty v1.2.0 release asset. The first
  tag workflow built ezCLI 1.2.0 correctly but attached a stale cached 1.1.0
  MSI due to an ambiguous collector. `715efa8` makes the cache safe and the
  selection/tag-version checks exact; `v1.2.1` then completed in GitHub Actions
  run `38779517478` with `ezCLI_1.2.1_x64_en-US.msi` attached. Release
  validation: 12 Node tests, 44 Rust tests (7 deliberate opt-in skips), local
  debug Tauri build, and the production Windows/MSVC MSI build passed.
- 2026-10-16 — Claude: reviewed Codex's v1.2.1 work (tests/build/live CDP all
  good), fixed the missing-CLI message and install hints, docs debt, released
  v1.2.2 (run `38800667079`).
- 2026-10-16 — Claude: image/video attachments for all capable agents
  (paste, drop, picker, ffmpeg frames), 49 Rust + 12 Node tests, released v1.3.0
  (run `38802386115`).
- 2026-10-16 — Claude: README refresh + composer/terminal overlap fix (v1.3.1),
  full bug pass, Free/Paid labels, live Codex catalog (v1.4.0, run
  `38849923535`).
- 2026-10-16 — Claude: v2.0.0: all 18 proposed features, VS Code extension,
  macOS/Linux builds, liquid glass theme, new README screenshots.
- 2026-10-17 — Claude: v2.1.0: free-only models, composer/CLI-prompt fixes,
  rewritten importer, Sessions sheet + local memory + native resume, team
  chat, VS Code extension parser fix.
- 2026-10-17 — Claude: v2.1.1: repo-wide bug scan (fixed the dropped
  `Ctrl+Alt+G` team-chat shortcut, a handful of clippy lints), PC control
  extended to OpenCode/DeepSeek via `OPENCODE_CONFIG_CONTENT`. Flagged that
  `cargo test --lib` crashes on this box on both old and new code
  (pre-existing toolchain issue, not from this change) — needs a clean-toolchain
  confirmation before trusting the suite again.
- 2026-10-17 — Claude: v2.1.1 cont.: real PC control (mouse+keyboard input
  injection, `src/input.rs`) replacing screenshot-only, and an agent-driven
  in-app browser (`src/browser.rs`, `pc-browser` sandboxed webview) with
  navigate/screenshot/click/type/key/scroll/nav MCP tools. Unified scroll
  direction. Full static scan clean (JS/hooks/commands/agents.json/panics).
  Pushed, tagged (`v2.1.1`), released on all platforms, and finished the
  long-pending contributor-attribution cleanup (force-push + retag v2.1.0 +
  delete `v2-dev`/`v2.1-dev`). Live-verified every new MCP tool afterward
  against a real Claude Code session, without touching the user's running
  app (throwaway `identifier` so the debug build ran as an independent
  instance) — screenshot, move_mouse, scroll, malformed-input rejection,
  browser_navigate/screenshot/scroll/nav all confirmed working.
- 2026-10-18 — Claude: investigated Aryan's "agents broken, no models
  working" report; could not reproduce (all tested agents launch fine with
  populated models) — most likely a CLI trust/login prompt being mistaken
  for a hang, still open pending repro details. Added opt-in Strata support
  (third-party MCP server, user-supplied URL only, never auto-installed —
  Aryan explicitly chose the opt-in-only design when asked). Live-verified.
- 2026-10-18 — Claude: v2.1.2: in-app agent installer (confirm-first dialog,
  live streamed log, Install button next to Copy). Confirmed Antigravity's
  desktop app is installed here but its standalone CLI never was — not an
  ezCLI detection bug. Disclosed a testing mistake that ran a real
  `npm install -g` against Aryan's global packages (harmless outcome,
  verified immediately) while checking an error path.
- 2026-10-18 — Claude: v2.1.3: root-caused "agents broken, no models
  working" to OpenCode dropping the --verbose flag the catalog fetch
  depended on. Rewrote the parser around the plain model list's -free
  suffix convention, dropped --verbose from agents.json, added a migration
  for existing configs. Live-verified the fix.
- 2026-10-18 — Claude: v2.1.4: fixed interactive OpenCode/DeepSeek launch
  (the bigger half of "none of the models are working" — `-m` isn't a
  valid top-level opencode flag, only `opencode run`'s; 13 of 14 models
  were unusable), via OPENCODE_CONFIG_CONTENT's model key instead. Also
  fixed codex's --full-auto, removed upstream; replaced with
  --approve-for-me. Both confirmed against the real CLIs and live-verified
  through the app's own PTY.
- 2026-10-18 — Claude: v2.1.5: full live QA pass, all 8 agents genuinely
  work (confirmed Antigravity is now installed and working; traced a
  scary-looking screenshot artifact to legitimate CLI output, not a bug).
  Per Aryan's explicit request, made Strata opt-out instead of opt-in: on
  by default for every compatible session once a URL is configured, chip
  is now a per-tab opt-out. Live-verified with zero toggle interaction.
- 2026-10-19 — Claude: v2.1.6: Arch Linux / CachyOS install support
  (`packaging/arch/PKGBUILD` + `.SRCINFO`). Started Docker Desktop (was
  installed but not running) and actually built/installed/ran the
  package in a real archlinux container — real download, real checksum,
  real `pacman -U`, real GTK/WebKit init under Xvfb+D-Bus, `namcap`-clean
  after fixing the one real finding (missing LICENSE file).
- 2026-10-19 — Claude: added AGENTS.md (docs-only, no release) so a user
  can hand an AI agent this repo link to install ezCLI on Arch-based
  systems, including SteamOS's distrobox-based path (researched against
  Valve/Igalia's own docs, since its read-only root rules out a plain
  pacman install). Validated the SteamOS command block for real in a
  distrobox-equivalent (passwordless sudo) Arch container; the
  distrobox CLI itself isn't testable from this Windows box.
- 2026-10-19 — Claude: v2.1.7: generalized the single-Strata-URL field into
  a full **Connectors** list (any number of custom MCP servers, name + URL
  each), per Aryan's request to approach Claude Desktop's connectors UX for
  the part ezCLI can do safely (no pre-built OAuth SaaS connectors). Backend
  reused the existing multi-entry MCP-attach mechanism unchanged; added
  name slugification with collision handling. Live-verified via CDP against
  a running debug build (multi-connector attach, disabled filtering, header
  chip, real on-disk MCP config contents) and verified the old-prefs
  migration by exercising its logic in isolation. `agents.rs`'s separate
  "do not commit" Codex fix remains untouched and uncommitted.

---

## Handoff protocol (READ THIS)

The point of this protocol is to survive an **abrupt cutoff** (usage runs out
mid-PR, no chance to write a goodbye). Three safety nets make that recoverable:

1. **The working tree on disk is the ground truth.** A cutoff ends the
   assistant's session, not the files in `F:\WORK\cli-gui`. Half-written code is
   still there — `git status` + `git diff` show every uncommitted line.
2. **§5 is updated BEFORE and DURING work, committed, not just at the end.**
3. **Commit small and often**, so `git log` narrates what already landed.

**Before you START a PR (or a meaningful chunk):**
1. Set **§5** to `IN PROGRESS — PR n`, list the files you're about to touch and
   the first concrete step. Commit just this file:
   `git commit -m "handoff: start PR n"`.

**At each checkpoint while working (every ~30–60 min or per sub-step):**
1. Commit code progress with a clear message (WIP commits are fine:
   `WIP PR n: <what works, what's stubbed>`).
2. Refresh **§5** with done / half-done / next, and commit it.

**When you stop gracefully:**
1. Finalize **§5** (branch, what's done, what's half-done, exact next step).
2. Append a line to **§6 Session log**.
3. If uncommitted work remains, either commit it as `WIP` or say in §5 exactly
   what's on disk and why it isn't committed.
4. Commit this file. Do NOT add co-author/attribution lines.

**When you PICK UP work (abrupt cutoff or not):**
1. Read this whole file.
2. `git log --oneline -15`, then `git status`, then `git diff` — reconcile the
   real tree against §5. If §5 says "IN PROGRESS PR n" and `git diff` shows
   half-written files, resume those; the diff IS the state.
3. If a WIP commit is the last thing, continue from there. Keep PRs small.
