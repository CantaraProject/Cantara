// Draws the film frame by frame: node render.cjs <work dir> <out dir> <fps> <workers> [t1,t2,...]
const {chromium} = require('@playwright/test');
const fs = require('fs');
const [,, work, out, fps, workers, list] = process.argv;
const timeline = JSON.parse(fs.readFileSync(`${work}/timeline.json`, 'utf8'));
const page = `file://${__dirname}/film.html?work=${encodeURIComponent('file://' + work)}`;
fs.mkdirSync(out, {recursive: true});
let times = list ? list.split(',').map(Number) : null, next = 0;

async function worker() {
  const browser = await chromium.launch({args: ['--allow-file-access-from-files']});
  const p = await browser.newPage({viewport: {width: 1920, height: 1080}});
  p.on('pageerror', e => { console.error(String(e)); process.exitCode = 1; });
  await p.goto(page);
  await p.evaluate(async t => { window.TIMELINE = t; await window.ready(); await window.render(0); }, timeline);
  const end = await p.evaluate(() => window.END);
  times ??= Array.from({length: Math.round(end * fps)}, (_, i) => i / fps);
  while (next < times.length) {
    const from = next;
    next += 15;
    for (let i = from; i < Math.min(from + 15, times.length); i++) {
      await p.evaluate(t => window.render(t), times[i]);
      await p.screenshot({path: `${out}/${String(i).padStart(5, '0')}.jpg`, type: 'jpeg', quality: 95});
    }
  }
  await browser.close();
}
Promise.all(Array.from({length: +workers}, worker)).catch(e => { console.error(e); process.exit(1); });
