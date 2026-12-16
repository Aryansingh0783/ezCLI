/* Contrast check. For every screen and palette it measures each visible piece of text against the colour it
 * sits on (walking up to the first opaque background, and counting the opacity of every ancestor), and lists the
 * text a person could not read. Text under 3:1 is reported as a failure, under 4.5:1 as weak.
 *
 *   npm run build && PW_CHROME=/path/to/chrome node scripts/contrast.mjs [palette,...] [--weak]
 * Exit code 1 when anything is under 3:1, so it can gate a change; a screen that fails to open also fails the run.
 *
 * What it does not see: text drawn by ::before/::after, text outside the first viewport, the terminal canvas, and text
 * over a gradient or picture (those are skipped, not judged). A pass means "no measurable text under 3:1", not "every
 * pixel of text was checked". */
import { chromium } from 'playwright';
import { agents, mockScript, serve } from './ui-smoke.mjs';

const args = process.argv.slice(2);
const weak = args.includes('--weak');
const named = args.find((a) => !a.startsWith('--'));
const PALETTES = (named || 'claude,claude-dark,daylight,mist,grape,sunset,forest,midnight,nebula,ocean').split(',');
const DARK = new Set(['midnight', 'nebula', 'ocean', 'claude-dark']);
const LOCAL_MODEL = 'M:\\AI\\models\\Qwen3.8-27B-Uncensored-Q4_K_M.gguf';

/** Opens a screen by its sidebar button and insists that its dialog really opened, so a broken button fails the run
 *  instead of the next picture (or the next scan) quietly showing whatever was on screen before. */
async function openScreen(page, btn) {
  const el = await page.$('#' + btn);
  if (!el) throw new Error(`#${btn} is not on the page`);
  await el.click({ timeout: 3000 });
  try {
    await page.waitForSelector('dialog[open]', { timeout: 3000 });
  } catch {
    throw new Error(`#${btn} was clicked but no dialog opened`);
  }
  await page.waitForTimeout(350);
}

const srv = await serve();
const url = `http://127.0.0.1:${srv.address().port}/`;
const browser = await chromium.launch(process.env.PW_CHROME ? { executablePath: process.env.PW_CHROME } : {});

/** Runs in the page: [{ sel, text, ratio }] for every readable-text element that is too faint. */
const SCAN = () => {
  const parse = (c) => { const m = c.match(/rgba?\(([^)]+)\)|color\(srgb ([^)]+)\)/); if (!m) return null; if (m[1]) { const p = m[1].split(/[ ,/]+/).map(Number); return [p[0], p[1], p[2], p.length > 3 ? p[3] : 1]; } const p = m[2].split(/[ /]+/).map(Number); return [p[0] * 255, p[1] * 255, p[2] * 255, p.length > 3 ? p[3] : 1]; };
  const lum = ([r, g, b]) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
  const blend = (fg, bg, a) => [fg[0] * a + bg[0] * (1 - a), fg[1] * a + bg[1] * (1 - a), fg[2] * a + bg[2] * (1 - a)];
  const label = (e) => { let s = e.tagName.toLowerCase(); if (e.id) s += '#' + e.id; if (e.classList.length) s += '.' + [...e.classList].slice(0, 2).join('.'); const p = e.parentElement; if (p) { let t = p.tagName.toLowerCase(); if (p.id) t += '#' + p.id; else if (p.classList.length) t += '.' + p.classList[0]; s = t + ' > ' + s; } return s; };
  const bad = [];
  const seen = new Set();
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n; (n = walker.nextNode()); ) {
    const text = n.nodeValue.trim();
    const e = n.parentElement;
    if (!text || !e || ['SCRIPT', 'STYLE', 'OPTION'].includes(e.tagName)) continue;
    const r = e.getBoundingClientRect();
    if (r.width < 2 || r.height < 2 || r.bottom < 0 || r.top > innerHeight || r.right < 0 || r.left > innerWidth) continue;
    // hidden, or inside the terminal canvas, or covered by a backdrop (the page behind an open dialog)
    if (e.closest('.xterm, [hidden], [inert]')) continue;
    const dialog = document.querySelector('dialog[open]');
    if (dialog && !dialog.contains(e)) continue;
    const cs = getComputedStyle(e);
    if (cs.visibility === 'hidden' || cs.display === 'none') continue;
    let alpha = 1;
    let base = null; // the first opaque background going up
    const layers = []; // translucent backgrounds above it, innermost first
    let hasImage = false;
    for (let a = e; a; a = a.parentElement) {
      const s = getComputedStyle(a);
      alpha *= Number(s.opacity);
      if (!base) {
        if (s.backgroundImage !== 'none') hasImage = true;
        const c = parse(s.backgroundColor);
        if (c && c[3] > 0) { if (c[3] >= 0.98) base = c; else layers.push(c); }
      }
    }
    if (hasImage) continue; // a gradient or picture sits behind it; not measurable here
    if (alpha < 0.1) continue; // faded out on purpose (shown on hover); that is a layout choice, not a contrast problem
    let bg = base || parse(getComputedStyle(document.body).backgroundColor) || [255, 255, 255, 1];
    for (let i = layers.length - 1; i >= 0; i--) bg = blend(layers[i], bg, layers[i][3]);
    const fg0 = parse(cs.color);
    if (!fg0) continue;
    const fg = blend(fg0, bg, fg0[3] * alpha);
    const L1 = lum(fg), L2 = lum(bg);
    const ratio = (Math.max(L1, L2) + 0.05) / (Math.min(L1, L2) + 0.05);
    const key = label(e) + '|' + Math.round(ratio * 10);
    if (seen.has(key)) continue;
    seen.add(key);
    bad.push({ sel: label(e), text: text.slice(0, 28), ratio: Math.round(ratio * 100) / 100 });
  }
  return bad;
};

async function fresh(palette) {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.addInitScript(mockScript(agents));
  await page.addInitScript(([p, dark]) => { try { localStorage.setItem('ezcli.v2', JSON.stringify({ palette: p, theme: dark ? 'dark' : 'light' })); } catch { /* no storage */ } }, [palette, DARK.has(palette)]);
  await page.goto(url);
  await page.waitForTimeout(600);
  for (const t of ['text=/explore on my own/', 'text=/^Not now$/']) { const e = await page.$(t); if (e) await e.click({ timeout: 1500 }).catch(() => {}); }
  await page.waitForTimeout(250);
  return page;
}

let failures = 0;
for (const palette of PALETTES) {
  const found = new Map();
  const note = (screen, list) => { for (const f of list) if (f.ratio < (weak ? 4.5 : 3)) { const k = f.sel; if (!found.has(k) || found.get(k).ratio > f.ratio) found.set(k, { ...f, screen }); } };
  let page = await fresh(palette);
  note('home', await page.evaluate(SCAN));
  for (const btn of ['modelsBtn', 'settingsBtn', 'createBtn']) {
    await openScreen(page, btn);
    note(btn.replace('Btn', ''), await page.evaluate(SCAN));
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
  console.log(`\n${palette}: ${rows.length ? rows.length + ' unreadable' : 'ok'}`);
  for (const r of rows.slice(0, 12)) console.log(`  ${String(r.ratio).padEnd(5)} ${r.screen.padEnd(8)} ${r.sel}  "${r.text}"`);
}
await browser.close();
srv.close();
console.log(failures ? `\n${failures} text element(s) under 3:1` : '\nno text under 3:1');
process.exit(failures ? 1 : 0);
