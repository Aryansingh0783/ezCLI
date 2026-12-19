/* Contrast check. For every screen and palette it measures each visible piece of text against the colour it sits
 * on (walking up to the first opaque background, layering translucent ones, and counting the opacity of every
 * ancestor), and lists the text a person could not read. Under 3:1 is a failure, under 4.5:1 is weak (--weak).
 *
 *   npm run build && PW_CHROME=/path/to/chrome node scripts/contrast.mjs [palette,...] [--weak]
 *
 * Exit code 1 when anything is under 3:1. A screen whose dialog does not open also fails the run.
 *
 * It skips disabled controls (exempt, and dimmed on purpose).
 * It measures: text nodes, including text below the fold inside scrolling panels; text drawn by ::before and
 * ::after; and, in the page behind a MODAL dialog, nothing (the backdrop covers it). It reports, but cannot judge,
 * text over a gradient or picture (the "unmeasured" count). Terminal output is drawn on a canvas, so its colours are
 * tested separately in src/core/term-themes.test.ts. */
import { chromium } from 'playwright';
import { agents, mockScript, serve } from './ui-smoke.mjs';

const args = process.argv.slice(2);
const weak = args.includes('--weak');
const named = args.find((a) => !a.startsWith('--'));
const PALETTES = (named || 'hermes,hermes-black,hermes-light,claude,claude-dark,daylight,mist,grape,sunset,forest,midnight,nebula,ocean').split(',');
const DARK = new Set(['midnight', 'nebula', 'ocean', 'claude-dark', 'hermes', 'hermes-black']);
const LOCAL_MODEL = 'M:\\AI\\models\\Qwen3.8-27B-Uncensored-Q4_K_M.gguf';
/** Each screen: the sidebar button, a name, and the dialog that button must open. */
const SCREENS = [
  ['modelsBtn', 'models', 'dialog.models-sheet'],
  ['settingsBtn', 'settings', '#settingsSheet'],
  ['createBtn', 'create', '#createSheet'],
  ['helpBtn', 'keys', '#helpSheet']
];

/** Opens a screen and insists that ITS dialog opened, not just any dialog. */
async function openScreen(page, btn, dialog) {
  const el = await page.$('#' + btn);
  if (!el) throw new Error(`#${btn} is not on the page`);
  await el.click({ timeout: 3000 });
  try {
    await page.waitForSelector(`${dialog}[open]`, { timeout: 3000 });
  } catch {
    throw new Error(`#${btn} was clicked but ${dialog} did not open`);
  }
  await page.waitForTimeout(350);
}

const srv = await serve();
const url = `http://127.0.0.1:${srv.address().port}/`;
const browser = await chromium.launch(process.env.PW_CHROME ? { executablePath: process.env.PW_CHROME } : {});

/** Runs in the page. Returns { bad: [{ sel, text, ratio }], unmeasured } for text that is too faint. */
const SCAN = () => {
  const parse = (c) => {
    const m = c.match(/rgba?\(([^)]+)\)|color\(srgb ([^)]+)\)/);
    if (!m) return null;
    if (m[1]) { const p = m[1].split(/[ ,/]+/).map(Number); return [p[0], p[1], p[2], p.length > 3 ? p[3] : 1]; }
    const p = m[2].split(/[ /]+/).map(Number);
    return [p[0] * 255, p[1] * 255, p[2] * 255, p.length > 3 ? p[3] : 1];
  };
  const lum = ([r, g, b]) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
  const blend = (fg, bg, a) => [fg[0] * a + bg[0] * (1 - a), fg[1] * a + bg[1] * (1 - a), fg[2] * a + bg[2] * (1 - a)];
  const label = (e) => {
    let s = e.tagName.toLowerCase();
    if (e.id) s += '#' + e.id;
    if (e.classList.length) s += '.' + [...e.classList].slice(0, 2).join('.');
    const p = e.parentElement;
    if (p) { let t = p.tagName.toLowerCase(); if (p.id) t += '#' + p.id; else if (p.classList.length) t += '.' + p.classList[0]; s = t + ' > ' + s; }
    return s;
  };
  const scrollable = (e) => { for (let a = e.parentElement; a; a = a.parentElement) { const o = getComputedStyle(a); if (/(auto|scroll)/.test(o.overflowY) && a.scrollHeight > a.clientHeight + 2) return true; } return false; };
  const modal = document.querySelector('dialog[open]:modal');
  const bad = new Map();
  let unmeasured = 0;

  /** The ratio of `color` as drawn by element `e` against what is behind it, or null when it cannot be judged. */
  const ratioFor = (e, color) => {
    let alpha = 1;
    let base = null;
    const layers = [];
    let image = false;
    for (let a = e; a; a = a.parentElement) {
      const s = getComputedStyle(a);
      alpha *= Number(s.opacity);
      if (!base) {
        if (s.backgroundImage !== 'none') image = true;
        const c = parse(s.backgroundColor);
        if (c && c[3] > 0) { if (c[3] >= 0.98) base = c; else layers.push(c); }
      }
    }
    if (alpha < 0.1) return undefined; // faded out on purpose (shown on hover): a layout choice, not a contrast problem
    if (image) return null;
    let bg = base || parse(getComputedStyle(document.body).backgroundColor) || [255, 255, 255, 1];
    for (let i = layers.length - 1; i >= 0; i--) bg = blend(layers[i], bg, layers[i][3]);
    const fg0 = parse(color);
    if (!fg0) return undefined;
    const fg = blend(fg0, bg, fg0[3] * alpha);
    const L1 = lum(fg), L2 = lum(bg);
    return (Math.max(L1, L2) + 0.05) / (Math.min(L1, L2) + 0.05);
  };
  const visible = (e) => {
    if (e.closest('.xterm, [hidden], [inert], script, style')) return false;
    if (e.closest(':disabled')) return false; // an inactive control is exempt from contrast rules, and is dimmed on purpose
    if (modal && !modal.contains(e)) return false;
    const cs = getComputedStyle(e);
    if (cs.visibility === 'hidden' || cs.display === 'none') return false;
    const r = e.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return false;
    // below the fold is fine inside a scrolling panel; outside the window and not scrollable is not on screen
    if ((r.bottom < 0 || r.top > innerHeight || r.right < 0 || r.left > innerWidth) && !scrollable(e)) return false;
    return true;
  };
  const note = (e, text, color) => {
    const ratio = ratioFor(e, color);
    if (ratio === undefined) return;
    if (ratio === null) { unmeasured++; return; }
    const sel = label(e);
    const prev = bad.get(sel);
    if (!prev || prev.ratio > ratio) bad.set(sel, { sel, text: text.slice(0, 28), ratio: Math.round(ratio * 100) / 100 });
  };

  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n; (n = walker.nextNode()); ) {
    const text = n.nodeValue.trim();
    const e = n.parentElement;
    if (!text || !e || e.tagName === 'OPTION' || !visible(e)) continue;
    note(e, text, getComputedStyle(e).color);
  }
  // text drawn by CSS, such as a label on a button or a counter
  for (const e of document.body.querySelectorAll('*')) {
    for (const which of ['::before', '::after']) {
      const c = getComputedStyle(e, which);
      const content = c.content;
      if (!content || content === 'none' || content === 'normal' || !/^"[^"]*[A-Za-z0-9][^"]*"$/.test(content)) continue;
      if (!visible(e)) continue;
      note(e, content.slice(1, -1), c.color);
    }
  }
  return { bad: [...bad.values()], unmeasured };
};

async function fresh(palette) {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.addInitScript(mockScript(agents));
  await page.addInitScript(([p, dark]) => { try { localStorage.setItem('ezcli.v2', JSON.stringify({ palette: p, theme: dark ? 'dark' : 'light', hermesLook: true })); } catch { /* no storage */ } }, [palette, DARK.has(palette)]);
  await page.goto(url);
  await page.waitForTimeout(600);
  for (const t of ['text=/explore on my own/', 'text=/^Not now$/']) { const e = await page.$(t); if (e) await e.click({ timeout: 1500 }).catch(() => {}); }
  await page.waitForTimeout(250);
  return page;
}

let failures = 0;
for (const palette of PALETTES) {
  const found = new Map();
  let unmeasured = 0;
  const note = (screen, r) => {
    unmeasured += r.unmeasured;
    for (const f of r.bad) if (f.ratio < (weak ? 4.5 : 3)) { if (!found.has(f.sel) || found.get(f.sel).ratio > f.ratio) found.set(f.sel, { ...f, screen }); }
  };
  let page = await fresh(palette);
  note('home', await page.evaluate(SCAN));
  for (const [btn, name, dialog] of SCREENS) {
    await openScreen(page, btn, dialog);
    note(name, await page.evaluate(SCAN));
    if (name === 'models') {
      for (const tab of ['mine', 'lmstudio']) {
        await page.click(`[data-tab="${tab}"]`);
        await page.waitForTimeout(250);
        note(`models/${tab}`, await page.evaluate(SCAN));
      }
    }
    await page.keyboard.press('Escape');
    await page.waitForTimeout(120);
  }
  await page.close();
  page = await fresh(palette);
  await page.evaluate(async (m) => { await window.ezcli.createSession('gguf', { modelId: m }); }, LOCAL_MODEL);
  await page.waitForTimeout(1300);
  note('session', await page.evaluate(SCAN));
  await page.close();
  const rows = [...found.values()].sort((a, b) => a.ratio - b.ratio);
  failures += rows.filter((r) => r.ratio < 3).length;
  console.log(`\n${palette}: ${rows.length ? rows.length + ' unreadable' : 'ok'}  (${unmeasured} text elements over a gradient or picture were not judged)`);
  for (const r of rows.slice(0, 12)) console.log(`  ${String(r.ratio).padEnd(5)} ${r.screen.padEnd(12)} ${r.sel}  "${r.text}"`);
}
await browser.close();
srv.close();
console.log(failures ? `\n${failures} text element(s) under 3:1` : '\nno text under 3:1');
process.exit(failures ? 1 : 0);
