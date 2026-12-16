import { state, invoke, isContinuationMode, freshModeId, modelSwitchPlan, $, ICONS, agent, allModels, chooseFolder, confirmDialog, copy, ellipsisLeft, esc, fetchCatalog, fmtAgo, invalidateLaunch, launch, modelLabel, modelPrice, openIn, pick, preferredTarget, prefs, renderAll, renderContext, renderHome, renderOnboardingConfig, renderView, resolveRequiredModel, savePrefs, selectSpace, snapshotParked } from '../app';

/* Pop-up menus (agent, model, mode, effort, project, open-in) and the usage sheet.
 * Split out of app.ts; behaviour is unchanged. */
export function openInMenu(anchor, path) {
  const cur = preferredTarget();
  openMenu(anchor, {
    title: 'Open in',
    items: state.openTargets.map((t) => ({ label: t.label, on: cur && t.id === cur.id, run: () => openIn(t.id, path) }))
  });
}

/* ------------------------------------------------------------------ menus */

/**
 * items: [{ label, hint, on, disabled, danger, run } | { sep: true }]
 * opts: { title, search (placeholder), empty, at: {x, y} }
 */
/** One row of a popup menu. A row with `sep` is a divider; a `disabled` row is a note, not a choice. */
export interface MenuItem {
  label?: string;
  hint?: string;
  badge?: string;
  on?: boolean;
  disabled?: boolean;
  sep?: boolean;
  run?: () => unknown;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  [extra: string]: any;
}
export interface MenuOptions {
  title?: string;
  items?: MenuItem[];
  search?: boolean | string;
  empty?: string;
  /** Open at this point (a right-click) instead of under the anchor. */
  at?: { x: number; y: number };
}
export function openMenu(anchor, { title, items, search, empty, at }: MenuOptions = {}) {
  const menu = $('menu');
  const draw = (q = '') => {
    const shown = items.filter((it) => it.sep || !q || it.label.toLowerCase().includes(q) || (it.hint || '').toLowerCase().includes(q));
    const real = shown.filter((it) => !it.sep);
    menu.querySelector('.menu-items').innerHTML = real.length
      ? shown
          .map((it) =>
            it.sep
              ? '<div class="menu-sep"></div>'
              : `<button class="header-menu-item ${it.on ? 'on' : ''} ${it.danger ? 'danger' : ''}" data-i="${items.indexOf(it)}" ${
                  it.disabled ? 'disabled' : ''
                } role="menuitem"><span class="header-menu-check">${ICONS.check}</span><span class="label">${esc(it.label)}</span>${
                  it.badge ? `<span class="${it.badge === 'Free' ? 'free-badge' : 'paid-badge'}">${esc(it.badge)}</span>` : ''
                }${it.hint ? `<span class="hint">${esc(it.hint)}</span>` : ''}</button>`
          )
          .join('')
      : `<div class="menu-empty">${esc(empty || 'Nothing here.')}</div>`;
  };
  menu.innerHTML =
    (title ? `<div class="menu-head">${esc(title)}</div>` : '') +
    (search && items.length ? `<input class="menu-search" placeholder="${esc(search)}" aria-label="${esc(search)}" />` : '') +
    '<div class="menu-items"></div>';
  draw();
  menu.hidden = false;
  $('scrim').hidden = false;

  // Fit each picker to the usable side of its anchor. A long live model
  // catalog must scroll inside a framed menu, never spill under the titlebar
  // or leave the selected control detached from its choices.
  const r = at
    ? { left: at.x, right: at.x, top: at.y, bottom: at.y }
    : anchor.getBoundingClientRect();
  const inset = 10;
  const gap = 6;
  const roomBelow = window.innerHeight - r.bottom - gap - inset;
  const roomAbove = r.top - gap - inset;
  const placeBelow = roomBelow >= Math.min(menu.scrollHeight, 260) || roomBelow >= roomAbove;
  const available = Math.max(120, placeBelow ? roomBelow : roomAbove);
  menu.style.maxHeight = `${available}px`;
  const left = Math.min(r.left, window.innerWidth - menu.offsetWidth - inset);
  const top = placeBelow
    ? Math.min(r.bottom + gap, window.innerHeight - menu.offsetHeight - inset)
    : Math.max(inset, r.top - gap - menu.offsetHeight);
  menu.style.left = `${Math.max(inset, left)}px`;
  menu.style.top = `${top}px`;

  menu.onclick = (e) => {
    const b = e.target.closest('[data-i]');
    if (!b || b.disabled) return;
    const it = items[Number(b.dataset.i)];
    closeMenu();
    it.run && it.run();
  };
  const input = menu.querySelector('.menu-search');
  if (input) {
    input.focus();
    input.addEventListener('input', () => draw(input.value.trim().toLowerCase()));
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        const first = menu.querySelector('[data-i]:not([disabled])');
        if (first) first.click();
      }
    });
  }
}
export function closeMenu() {
  $('menu').hidden = true;
  $('scrim').hidden = true;
  $('menu').onclick = null;
}

export function modeMenu(anchor) {
  const a = agent(prefs.agentId);
  if (!a) return;
  const p = pick(a);
  openMenu(anchor, {
    title: 'Mode',
    items: a.modes.map((m) => ({
      label: m.label,
      hint: isContinuationMode(a, m.id) ? 'Reopens the latest CLI conversation once' : '',
      on: m.id === p.mode,
      run: () => {
        p.mode = m.id;
        savePrefs();
        renderHome();
        renderOnboardingConfig();
      }
    }))
  });
}

export function effortMenu(anchor, forAgent?) {
  const a = forAgent || agent(prefs.agentId);
  const efforts = (a && a.efforts) || [];
  if (!a || efforts.length < 2) return;
  const p = pick(a);
  openMenu(anchor, {
    title: `${a.label} · Effort`,
    items: efforts.map((effort) => ({
      label: effort.label,
      on: effort.id === p.effort,
      run: () => {
        p.effort = effort.id;
        savePrefs();
        renderHome();
        renderOnboardingConfig();
      }
    }))
  });
}

/** Model picker for the currently selected agent. Lives on its own on the
 *  home screen (next to the agent pill) so changing model takes one click,
 *  not a submenu dive. */
export async function modelMenu(anchor, forAgent?) {
  const a = forAgent || agent(prefs.agentId);
  if (!a) return;
  if (a.dynamic_models && !state.catalogs[a.id] && (a.available || a.catalogAvailableWithoutCommand)) await fetchCatalog(a);
  const p = pick(a);
  const choose = (id) => {
    p.model = id;
    savePrefs();
    renderHome();
    renderOnboardingConfig();
  };
  const items: MenuItem[] = allModels(a).map((m) => ({
    label: m.label,
    hint: m.provider || '',
    badge: modelPrice(a, m.id),
    on: m.id === p.model,
    run: () => choose(m.id)
  }));
  if (a.id === 'ollama-cloud') {
    items.unshift(
      { label: 'Models that run on a free Ollama account', hint: 'Sign in once with "ollama signin"', disabled: true },
      { sep: true }
    );
  }
  const pricing = a.modelPricing;
  if (pricing && pricing.note && items.length) {
    items.push({ sep: true }, { label: pricing.note, disabled: true });
  }
  const emptyText = a.id === 'ollama-cloud'
    ? 'No cloud models were returned. Check your connection and refresh.'
    : a.id === 'ollama'
      ? 'No local models downloaded yet. Run "ollama pull <model>" in a terminal, then refresh. Cloud models are under Ollama Cloud.'
      : a.id === 'gguf'
        ? 'No model files (.gguf) found yet. Open Models in the sidebar to scan deeper or add a folder.'
      : a.id === 'lmstudio'
        ? 'No LM Studio models found. Download one in LM Studio, make sure the "lms" command works in a terminal (run "lms bootstrap" once), then refresh.'
        : 'No models were returned. Refresh after the CLI is ready.';
  if (!allModels(a).length) items.unshift({ label: emptyText, disabled: true });
  if (a.dynamic_models) {
    items.push({ sep: true });
    items.push({
      label: 'Refresh model list',
      hint: state.catalogs[a.id] ? `${state.catalogs[a.id].length} available` : '',
      run: async () => {
        await fetchCatalog(a);
        modelMenu(anchor, a);
      }
    });
  }
  openMenu(anchor, {
    title: `${a.label} · Model`,
    search: items.length > 8 ? 'Search models' : '',
    empty: emptyText,
    items
  });
}

/** Agent-only picker. Models get their own menu (modelMenu) now. */
export function agentOnlyMenu(anchor) {
  openMenu(anchor, {
    title: 'Agent',
    items: state.agents.map((a) => ({
      label: a.label,
      hint: a.available ? '' : 'not installed',
      on: a.id === prefs.agentId,
      disabled: !a.available,
      run: () => chooseAgent(a.id)
    }))
  });
}

export function chooseAgent(id) {
  prefs.agentId = id;
  savePrefs();
  renderHome();
  renderOnboardingConfig();
}

/** Switch a session to a different installed CLI. A running CLI must be
 * relaunched because processes cannot change their executable in place. */
export async function switchSessionAgent(s, id) {
  const next = agent(id);
  if (!s || !next || !next.available || next.id === s.agentId) return;
  // A required live model must be selected before we even ask the user to
  // replace their current process. If there is no valid choice, leave this
  // session exactly as it is and open the destination's model menu instead.
  const nextPick = pick(next);
  const nextModel = await resolveRequiredModel(next, nextPick.model, { quiet: true });
  if (next.requiresModelSelection && !nextModel) {
    toast(`Choose a live ${next.label} model, then switch this session again.`, 'error');
    await modelMenu($('headModel'), next);
    return;
  }
  const running = s.status === 'running' || s.status === 'starting';
  if (running) {
    const ok = await confirmDialog(
      `Switch to ${next.label}?`,
      'The current CLI process will stop and this session will relaunch with the selected backend.',
      'Switch and relaunch'
    );
    if (!ok) return;
  }

  invalidateLaunch(s);
  if (s.ptyId) await invoke('kill_session', { id: s.ptyId }).catch(() => {});
  const droppedImageRefs = Array.isArray(s.imageRefs) ? s.imageRefs.length : 0;
  const nextMode = freshModeId(next, nextPick.mode);
  s.agentId = next.id;
  s.modelId = nextModel || nextPick.model;
  s.modeId = nextMode;
  s.effortId = nextPick.effort;
  if (nextPick.mode !== nextMode) {
    nextPick.mode = nextMode;
    savePrefs();
  }
  // A path reference was selected for the previous agent's declared route.
  // Never carry it into a different backend by accident.
  s.imageRefs = [];
  s.command = '';
  s.working = false;
  if (s.id === state.activeId) {
    renderContext();
    renderView();
  }
  if (droppedImageRefs) toast('Removed attachments after switching agents; attach them again for this one.');
  if (s.status === 'parked') {
    renderAll();
    snapshotParked();
    return;
  }

  s.term.writeln(`\r\n\x1b[38;2;106;106;112m── switching to ${next.label} ──\x1b[0m\r\n`);
  await launch(s);
}

/**
 * A CLI model is a launch-time option. Changing it must create a new process,
 * and a resume/continue mode must not pull the old provider conversation into
 * that fresh-model launch. Keep terminal scrollback as a local record, but
 * insert an unmistakable boundary before the new process starts.
 */
export async function switchSessionModel(s, modelId) {
  const a = s && agent(s.agentId);
  if (!s || !a || !modelId || modelId === s.modelId) return false;
  const plan = modelSwitchPlan(a, s.modeId, modelId);
  const nextMode = plan.modeId;
  const running = s.status === 'running' || s.status === 'starting';
  const name = modelLabel(a, modelId);

  if (running) {
    const ok = await confirmDialog(
      `Switch to ${name}?`,
      `This ends the current ${a.label} conversation and starts a fresh ${name} session. Existing terminal history remains visible above the new-session marker.`,
      'Switch and start fresh'
    );
    if (!ok) return false;
  }

  invalidateLaunch(s);
  s.modelId = plan.modelId;
  s.modeId = nextMode;
  const p = pick(a);
  p.model = plan.modelId;
  if (isContinuationMode(a, p.mode)) p.mode = freshModeId(a, p.mode);
  savePrefs();

  if (s.status === 'parked') {
    renderAll();
    snapshotParked();
    return true;
  }

  if (s.ptyId) await invoke('kill_session', { id: s.ptyId }).catch(() => {});
  s.command = '';
  s.working = false;
  s.wantPcControl = false;
  s.connectorsOff = false;
  s.term.writeln(`\r\n\x1b[38;2;124;255;63m── new ${name} session (previous CLI conversation ended) ──\x1b[0m\r\n`);
  const started = await launch(s);
  if (started) toast(`Started a fresh ${name} session.`);
  return started;
}

export function projectMenu(anchor) {
  openMenu(anchor, {
    title: 'Space',
    items: [
      ...prefs.spaces.map((sp) => ({ label: sp.name, hint: ellipsisLeft(sp.path, 34), on: sp.id === prefs.activeSpace, run: () => selectSpace(sp.id) })),
      { sep: true },
      { label: 'Open folder…', run: chooseFolder }
    ]
  });
}

/* ----------------------------------------------------------- toasts, dialogs */

export function toast(msg, kind = '', onClick?, actionLabel?) {
  const el = document.createElement('div');
  el.className = `toast ${kind}`;
  const text = document.createElement('span');
  text.textContent = msg;
  el.appendChild(text);
  if (actionLabel) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'toast-action';
    b.textContent = actionLabel;
    el.appendChild(b);
  }
  el.addEventListener('click', () => {
    el.remove();
    onClick && onClick();
  });
  $('toasts').appendChild(el);
  // A toast with an action stays long enough to be used.
  setTimeout(() => el.remove(), actionLabel ? 7000 : kind === 'error' ? 7000 : 3500);
}

/** ezCLI drives command line tools. A provider's desktop app does not put
 * that command on PATH, which is the usual reason an agent shows as missing. */
export function notInstalledToast(a) {
  const cmd = a.command ? `"${a.command}"` : 'its command';
  if (a.install) {
    toast(`${a.label} CLI not found (${cmd}). A desktop app is not the CLI. Install it with: ${a.install}, then Reload agents in Settings. Click to copy.`, 'error', () => copy(a.install));
  } else {
    toast(`${a.label} CLI not found (${cmd}). Install the CLI so ${cmd} runs in a terminal, then Reload agents in Settings.`, 'error');
  }
}

export const tabCount = (n) => (n === 0 ? 'No tabs' : n === 1 ? '1 tab' : `${n} tabs`);

export function renderUsage() {
  const rows = state.agents.map((a) => {
    const live = state.sessions.filter((s) => s.agentId === a.id && s.status === 'running').length;
    const u = prefs.usage[a.id] || { sessions: 0, seconds: 0, lastAt: 0 };
    return { agent: a, live, past: u.sessions, seconds: u.seconds, lastAt: u.lastAt };
  });
  const fmtHMS = (s) => {
    if (!s) return '-';
    if (s < 60) return `${s}s`;
    const m = Math.floor(s / 60);
    if (m < 60) return `${m}m`;
    const h = Math.floor(m / 60);
    return `${h}h ${m % 60}m`;
  };
  $('usageTable').innerHTML = `
    <div class="usage-row usage-head">
      <span>Agent</span><span>Live</span><span>Past</span><span>Active time</span><span>Last used</span>
    </div>
    ${rows
      .map(
        (r) => `<div class="usage-row">
          <span class="usage-agent">${ICONS[r.agent.icon] || ICONS.term}${esc(r.agent.label)}</span>
          <span>${r.live || '-'}</span>
          <span>${r.past || '-'}</span>
          <span>${fmtHMS(r.seconds)}</span>
          <span>${r.lastAt ? fmtAgo(r.lastAt) : '-'}</span>
        </div>`
      )
      .join('')}`;
}
