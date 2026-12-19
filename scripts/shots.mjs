/* Visual regression shots. Loads the built window (npm run build) in headless Chromium with the stand-in
 * backend the smoke test uses, then saves one PNG per screen x palette x window size, so a design change can be
 * checked by eye and compared against an earlier run with scripts/shots-diff.mjs.
 *
 *   npm run build && PW_CHROME=/path/to/chrome node scripts/shots.mjs <out-dir> [palette,palette,...]
 *   node scripts/shots-diff.mjs <before-dir> <after-dir>
 */
import fs from 'node:fs';
import path from 'node:path';
import { chromium } from 'playwright';
import { agents, mockScript, serve } from './ui-smoke.mjs';

const out = process.argv[2];
if (!out) throw new Error('usage: node scripts/shots.mjs <out-dir> [palette,...]');
fs.mkdirSync(out, { recursive: true });
// pictures left by an earlier run would be mistaken for this run's when two folders are compared
for (const f of fs.readdirSync(out)) if (f.endsWith('.png')) fs.rmSync(path.join(out, f));
const PALETTES = (process.argv[3] || 'hermes,hermes-black,hermes-light,claude,claude-dark,midnight,daylight').split(',');
const DARK = new Set(['midnight', 'nebula', 'ocean', 'claude-dark', 'hermes', 'hermes-black']);
const SIZES = [[1440, 900], [980, 700]];
const LOCAL_MODEL = 'M:\\AI\\models\\Qwen3.8-27B-Uncensored-Q4_K_M.gguf';

/** Opens a screen by its sidebar button and insists that its dialog really opened, so a broken button fails the run
 *  instead of the next picture (or the next scan) quietly showing whatever was on screen before. */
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
/** Each screen: the sidebar button, the picture name, and the dialog that button must open. */
const SCREENS = [
  ['modelsBtn', 'models', 'dialog.models-sheet'],
  ['settingsBtn', 'settings', '#settingsSheet'],
  ['createBtn', 'create', '#createSheet'],
  ['helpBtn', 'keys', '#helpSheet']
];

const srv = await serve();
const url = `http://127.0.0.1:${srv.address().port}/`;
const browser = await chromium.launch(process.env.PW_CHROME ? { executablePath: process.env.PW_CHROME } : {});

async function fresh(palette, w, h) {
  const page = await browser.newPage({ viewport: { width: w, height: h } });
  await page.addInitScript(mockScript(agents));
  await page.addInitScript(([p, dark]) => { try { localStorage.setItem('ezcli.v2', JSON.stringify({ palette: p, theme: dark ? 'dark' : 'light', hermesLook: true })); } catch { /* no storage */ } }, [palette, DARK.has(palette)]);
  await page.goto(url);
  await page.waitForTimeout(700);
  for (const t of ['text=/explore on my own/', 'text=/^Not now$/']) {
    const e = await page.$(t);
    if (e) await e.click({ timeout: 1500 }).catch(() => {});
  }
  await page.waitForTimeout(250);
  return page;
}

for (const palette of PALETTES) {
  for (const [w, h] of SIZES) {
    const tag = `${palette}-${w}`;
    const shot = (page, name) => page.screenshot({ path: path.join(out, `${name}-${tag}.png`) });

    let page = await fresh(palette, w, h);
    await shot(page, 'home');
    for (const [btn, name, dialog] of SCREENS) {
      await openScreen(page, btn, dialog);
      await shot(page, name);
      if (name === 'models') {
        for (const tab of ['mine', 'lmstudio', 'uncensored']) {
          await page.click(`[data-tab="${tab}"]`);
          await page.waitForTimeout(250);
          await shot(page, `models-${tab}`);
        }
      }
      await page.keyboard.press('Escape');
      await page.waitForTimeout(150);
    }
    await page.close();

    page = await fresh(palette, w, h);
    await page.evaluate(async (m) => { await window.ezcli.createSession('gguf', { modelId: m }); }, LOCAL_MODEL);
    await page.waitForTimeout(1500);
    await shot(page, 'session');
    await page.close();
  }
}
await browser.close();
srv.close();
console.log(`saved ${fs.readdirSync(out).length} screenshots to ${out}`);
