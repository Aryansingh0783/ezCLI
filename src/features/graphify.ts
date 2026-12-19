import { $, active, confirmDialog, hooks, invoke, listen, prefs, savePrefs, space, state, toast } from '../app';
import { registerCommand } from './palette';
import { late } from '../late';
/* Graphify (third-party): install it, add its skill to every installed agent
 * that supports it, build a project's graph, and open it. Every command is
 * chosen by the backend from a fixed list and shown here before it runs. */

export const Graphify = {
  busy: false,
  autoSeen: new Set(),

  // Project folders ezCLI knows about; the backend keeps only those with a graph.
  projectPaths() {
    return [...new Set([...(prefs.spaces || []).map((x) => x.path), ...state.sessions.map((x) => x.cwd)].filter(Boolean))];
  },

  // Once per folder per app run: build (or refresh) its graph in the background,
  // then fold it into the second brain. Never installs anything by itself.
  auto(cwd) {
    if (!cwd || prefs.graphAuto === false || this.autoSeen.has(cwd)) return;
    this.autoSeen.add(cwd);
    // One build at a time: later projects wait their turn rather than being skipped.
    this.queue = (this.queue || Promise.resolve()).then(async () => {
      try {
        const r = await invoke('graphify_auto', { cwd });
        if (r === 'built') {
          this.lastBuilt.set(cwd, Date.now());
          await Brain.update(true);
        }
      } catch {
        /* best effort; the manual buttons report errors */
      }
    });
  },

  // Keep a project's graph fresh while its agents work. onIdle fires after each
  // burst of output (the agent has likely just edited files), so a short while
  // after work settles the graph rebuilds incrementally, the open graph window
  // reloads itself, and the second brain folds in the change. Throttled per
  // folder so it never runs back to back, and silent unless the graph is open.
  lastBuilt: new Map(),
  LIVE_COOLDOWN: 90_000,

  live(s) {
    if (!s || !s.cwd || prefs.graphAuto === false) return;
    const cwd = s.cwd;
    const now = Date.now();
    if (now - (this.lastBuilt.get(cwd) || 0) < this.LIVE_COOLDOWN) return;
    this.lastBuilt.set(cwd, now); // reserve the slot so idle bursts don't stack builds
    this.queue = (this.queue || Promise.resolve()).then(async () => {
      try {
        const r = await invoke('graphify_auto', { cwd });
        if (r === 'built') {
          this.lastBuilt.set(cwd, Date.now());
          const reloaded = await invoke('graph_reload_open').catch(() => false);
          if (typeof Brain !== 'undefined') Brain.update(true);
          if (reloaded && cwd === this.folder()) toast('Graph updated with the latest changes.');
        } else {
          // installed-but-busy or skipped: let it try again before the full cooldown
          this.lastBuilt.set(cwd, now - this.LIVE_COOLDOWN + 20_000);
        }
      } catch {
        this.lastBuilt.set(cwd, now - this.LIVE_COOLDOWN + 20_000);
      }
    });
  },

  folder() {
    const s = active();
    return (s && s.cwd) || space()?.path || null;
  },

  async refresh() {
    const el = $('graphifyStatus');
    if (!el) return;
    let st;
    try {
      st = await invoke('graphify_status', { cwd: this.folder() });
    } catch (e) {
      el.textContent = `Couldn't check Graphify: ${e}`;
      return;
    }
    const where = this.folder();
    el.textContent = !st.installed
      ? st.installer
        ? 'Not installed yet.'
        : 'Not installed. Graphify needs Python: install uv or Python 3 first.'
      : `Installed. ${st.agents.length ? `Can be added to: ${st.agents.join(', ')}.` : 'No installed agent supports it.'} ${
          where ? (st.graphHtml ? 'This project has a graph.' : 'This project has no graph yet.') : 'Open a project folder to build a graph.'
        }`;
    $('graphifyInstall').hidden = st.installed || !st.installer;
    $('graphifySetup').disabled = !st.installed || !st.agents.length;
    $('graphifyBuild').disabled = !st.installed || !where;
    $('graphifyOpen').disabled = !st.graphHtml;
  },

  async run(action, title, why, o: { plan?: 'brain_vault_plan'; run?: 'brain_vault_run'; args?: { paths: string[] }; where?: string; key?: string } = {}) {
    if (this.busy) return;
    let cmd;
    try {
      cmd = o.plan === 'brain_vault_plan' ? await invoke('brain_vault_plan', o.args) : await invoke('graphify_plan', { action, cwd: this.folder() });
    } catch (e) {
      toast(String(e), 'error');
      return;
    }
    const where = o.where ?? (action === 'build' ? ` in ${this.folder()}` : action === 'setup' ? ' (from a temporary folder, so your projects are untouched)' : '');
    if (!(await confirmDialog(title, `${why}\n\nezCLI will run${where}:\n${cmd}`, 'Run it'))) return;
    const log = $('graphifyLog');
    log.hidden = false;
    log.textContent = `> ${cmd}\nRunning… this can take a minute on a large project.\n`;
    this.busy = true;
    for (const id of ['graphifyInstall', 'graphifySetup', 'graphifyBuild']) $(id).disabled = true;
    $('graphifyStatus').textContent = `Running: ${title}…`;
    log.scrollIntoView({ block: 'center' });
    const unlisten = await listen(`install-out:${o.key || 'graphify'}`, (e) => {
      log.textContent += e.payload;
      log.scrollTop = log.scrollHeight;
    });
    try {
      const done = o.run === 'brain_vault_run' ? await invoke('brain_vault_run', o.args) : await invoke('graphify_run', { action, cwd: this.folder() });
      if (done.outputTail && !log.textContent.includes(done.outputTail.trim().slice(-200))) log.textContent += `\n${done.outputTail}`;
      const ok = done.code === 0 && !done.cancelled && !done.timedOut;
      log.textContent += ok ? '\n✓ Done.' : `\n✗ Finished with exit code ${done.code ?? 'none'}${done.timedOut ? ' (timed out)' : ''}.`;
      toast(ok ? `${title}: done.` : `${title} failed, see the log in Settings.`, ok ? undefined : 'error');
    } catch (e) {
      log.textContent += `\n✗ ${e}`;
      toast(String(e), 'error');
    } finally {
      unlisten();
      this.busy = false;
      this.refresh();
      if (typeof Brain !== 'undefined') Brain.refresh();
    }
  }
};

hooks.boot.push(() => {
  if (!$('graphifyStatus')) return;
  $('graphifyInstall').addEventListener('click', () =>
    Graphify.run('install', 'Install Graphify', 'Downloads Graphify (PyPI package "graphifyy") with your Python tool installer.')
  );
  $('graphifySetup').addEventListener('click', () =>
    Graphify.run('setup', 'Add Graphify to my agents', "Runs Graphify's own installer for each of your installed agents, adding its skill to your user profile.")
  );
  $('graphifyBuild').addEventListener('click', () =>
    Graphify.run('build', 'Build graph', "Indexes this project's code locally (no API key, nothing uploaded) into a graphify-out folder.")
  );
  $('graphifyOpen').addEventListener('click', async () => {
    try {
      await invoke('graphify_open', { cwd: Graphify.folder() });
    } catch (e) {
      toast(String(e), 'error');
    }
  });
  $('settingsBtn')?.addEventListener('click', () => Graphify.refresh());
  Graphify.refresh();
});

// Refresh the graph a short while after an agent settles from a burst of work.
hooks.idle.push((s) => Graphify.live(s));

registerCommand({
  group: 'App',
  label: 'Build this project\'s knowledge graph',
  run: () => {
    $('settingsSheet').showModal();
    Graphify.refresh();
    requestAnimationFrame(() => {
      $('graphifyBuild')?.dispatchEvent(new CustomEvent('ezcli:reveal', { bubbles: true }));
      $('graphifyBuild')?.scrollIntoView({ block: 'center' });
    });
  }
});

const Brain = {
  busy: false,

  async refresh() {
    const el = $('brainStatus');
    if (!el) return;
    let st;
    try {
      st = await invoke('brain_status', { paths: Graphify.projectPaths() });
    } catch (e) {
      el.textContent = `Couldn't check the second brain: ${e}`;
      return;
    }
    const n = `${st.projects} project${st.projects === 1 ? '' : 's'} with a graph`;
    el.textContent = st.projects ? `${n}. ${st.built ? 'The second brain is ready.' : 'Press Update second brain to build it.'}` : 'No project has a graph yet. One is built automatically when you start a session in a project folder.';
    $('brainUpdate').disabled = !st.projects || this.busy;
    $('brainGraph').disabled = !st.built;
    $('brainObsidian').disabled = !st.projects;
    $('brainObsidian').textContent = st.hasVault ? (st.obsidian ? 'Open in Obsidian' : 'Open notes folder') : 'Export notes for Obsidian';
    this.hasVault = st.hasVault;
    $('brainInstallObsidian').hidden = st.obsidian;
    this.vault = st.vault;
  },

  async update(quiet = false) {
    if (this.busy) return;
    this.busy = true;
    try {
      const r = await invoke('brain_run', { paths: Graphify.projectPaths() });
      if (!quiet) toast(`Second brain updated: ${r.projects} project${r.projects === 1 ? '' : 's'}${r.skipped.length ? `, skipped ${r.skipped.length} (${r.skipped[0]})` : ''}.`);
    } catch (e) {
      if (!quiet) toast(String(e), 'error');
    } finally {
      this.busy = false;
      this.refresh();
    }
  },

  async notes() {
    if (!this.hasVault) {
      const args = { paths: Graphify.projectPaths() };
      await Graphify.run('vault', 'Export notes for Obsidian', "Writes one Markdown note per concept for each project, into ~/.ezcli/second-brain/vault. Large projects are left out.", {
        plan: 'brain_vault_plan', run: 'brain_vault_run', args, key: 'graphify-vault', where: ''
      });
      await this.refresh();
      return;
    }
    return this.open('obsidian');
  },

  async open(what) {
    try {
      await invoke('brain_open', { what });
    } catch (e) {
      toast(String(e), 'error');
    }
  }
};

hooks.boot.push(() => {
  if (!$('brainStatus')) return;
  const auto = $('graphAuto');
  auto.checked = prefs.graphAuto !== false;
  auto.addEventListener('change', () => {
    prefs.graphAuto = auto.checked;
    savePrefs();
  });
  $('brainUpdate').addEventListener('click', () => Brain.update());
  $('brainGraph').addEventListener('click', () => Brain.open('graph'));
  $('brainObsidian').addEventListener('click', () => Brain.notes());
  $('brainInstallObsidian').addEventListener('click', () =>
    Graphify.run('obsidian', 'Install Obsidian', 'Installs Obsidian, a free notes app that opens the second-brain vault as a linked graph. It is optional: the graph also opens inside ezCLI.')
  );
  $('brainBtn')?.addEventListener('click', async () => {
    const st = await invoke('brain_status', { paths: Graphify.projectPaths() }).catch(() => null);
    if (st && st.built) return Brain.open('graph');
    $('settingsSheet').showModal();
    $('brainStatus')?.dispatchEvent(new CustomEvent('ezcli:reveal', { bubbles: true }));
    Brain.refresh();
    toast(st && st.projects ? 'Press "Update second brain" to merge your projects.' : 'No project graphs yet. Start a session in a project folder.');
  });
  $('settingsBtn')?.addEventListener('click', () => Brain.refresh());
  Brain.refresh();
});

registerCommand({ group: 'App', label: 'Second brain', run: () => $('brainBtn').click() });

Object.assign(late, { Graphify });
