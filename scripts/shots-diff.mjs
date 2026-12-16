/* Compares two folders of PNGs from scripts/shots.mjs and prints how much of each picture changed.
 *   node scripts/shots-diff.mjs <before-dir> <after-dir> [diff-out-dir]
 * With a third argument it also writes a red-highlight image for every picture that changed. */
import fs from 'node:fs';
import path from 'node:path';
import { chromium } from 'playwright';

const [a, b, outDir] = process.argv.slice(2);
if (!a || !b) throw new Error('usage: node scripts/shots-diff.mjs <before> <after> [diff-out]');
if (outDir) fs.mkdirSync(outDir, { recursive: true });
const list = (d) => fs.readdirSync(d).filter((f) => f.endsWith('.png'));
const names = [...new Set([...list(a), ...list(b)])].sort();
const browser = await chromium.launch(process.env.PW_CHROME ? { executablePath: process.env.PW_CHROME } : {});
const page = await browser.newPage();
const b64 = (p) => `data:image/png;base64,${fs.readFileSync(p).toString('base64')}`;
let changed = 0;
for (const n of names) {
  const pa = path.join(a, n);
  const pb = path.join(b, n);
  // a picture in only one folder is a change too; keep a copy of it so the diff folder shows what appeared or went
  if (!fs.existsSync(pa)) { console.log(`${n}: new`); changed++; if (outDir) fs.copyFileSync(pb, path.join(outDir, n.replace(/\.png$/, '.added.png'))); continue; }
  if (!fs.existsSync(pb)) { console.log(`${n}: removed`); changed++; if (outDir) fs.copyFileSync(pa, path.join(outDir, n.replace(/\.png$/, '.removed.png'))); continue; }
  const r = await page.evaluate(async ([x, y]) => {
    const load = (s) => new Promise((res) => { const i = new Image(); i.onload = () => res(i); i.src = s; });
    const [ia, ib] = await Promise.all([load(x), load(y)]);
    if (ia.width !== ib.width || ia.height !== ib.height) return { size: true };
    const draw = (i) => { const c = document.createElement('canvas'); c.width = i.width; c.height = i.height; const g = c.getContext('2d'); g.drawImage(i, 0, 0); return g.getImageData(0, 0, c.width, c.height); };
    const da = draw(ia), db = draw(ib);
    const out = new ImageData(da.width, da.height);
    let diff = 0;
    for (let k = 0; k < da.data.length; k += 4) {
      const d = Math.abs(da.data[k] - db.data[k]) + Math.abs(da.data[k + 1] - db.data[k + 1]) + Math.abs(da.data[k + 2] - db.data[k + 2]);
      if (d > 24) { diff++; out.data.set([255, 0, 0, 255], k); } else out.data.set([db.data[k], db.data[k + 1], db.data[k + 2], 70], k);
    }
    const c = document.createElement('canvas'); c.width = da.width; c.height = da.height; c.getContext('2d').putImageData(out, 0, 0);
    return { pct: (100 * diff) / (da.width * da.height), png: c.toDataURL('image/png') };
  }, [b64(pa), b64(pb)]);
  if (r.size) { console.log(`${n}: size changed`); changed++; continue; }
  if (r.pct > 0.01) {
    changed++;
    console.log(`${n}: ${r.pct.toFixed(2)}% changed`);
    if (outDir) fs.writeFileSync(path.join(outDir, n), Buffer.from(r.png.split(',')[1], 'base64'));
  }
}
console.log(changed ? `${changed} of ${names.length} pictures changed` : `all ${names.length} pictures identical`);
await browser.close();
