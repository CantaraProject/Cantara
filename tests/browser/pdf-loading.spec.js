// A PDF read from an address in pieces, rather than handed over whole.
//
// A document used to cross into the page as base64 inside a script, all of it
// before its first page was drawn, and a viewer of a shared presentation
// fetched all of it first. With a deck of photographs that was most of a
// minute of nothing on the screen.
//
// Like `pdf-sharpness.spec.js`, this needs neither of the servers the config
// starts: it loads `pdf_viewer.js` and pdf.js into an empty page from disk.

import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import path from 'node:path';

const ROOT = path.resolve(__dirname, '..', '..');
const ORIGIN = 'http://pdf.test';
const SCRIPTS = {
  '/pdf_viewer.js': 'assets/pdf_viewer.js',
  '/pdf.min.mjs': 'node_modules/pdfjs-dist/build/pdf.min.mjs',
  '/pdf.worker.min.mjs': 'node_modules/pdfjs-dist/build/pdf.worker.min.mjs',
};
const PAGE = `<!DOCTYPE html><html><head><script src="/pdf_viewer.js"></script></head><body>
<div class="presentation" style="width: 800px; height: 600px;"><canvas id="page"></canvas></div></body></html>`;

/// `testfiles/Example.pdf` with room after its end, so that it is worth
/// reading in pieces: readers look for the end within the last kilobyte, so
/// the padding goes in front of the table, as an object nothing refers to.
function largeDocument() {
  const original = readFileSync(path.join(ROOT, 'testfiles/Example.pdf'));
  const text = original.toString('latin1');
  const start = Number(/startxref\s+(\d+)\s+%%EOF\s*$/.exec(text)[1]);
  const padding = Buffer.concat([
    Buffer.from('9999 0 obj\n<</Length 2000000>>\nstream\n'),
    Buffer.alloc(2_000_000, 32),
    Buffer.from('\nendstream\nendobj\n'),
  ]);
  const tail = Buffer.from(
    text.slice(start).replace(/startxref\s+\d+/, `startxref\n${start + padding.length}`),
    'latin1',
  );
  return Buffer.concat([original.subarray(0, start), padding, tail]);
}

/// Serves the page, and the document the way `cantara-server` does. Collects
/// the pieces asked for.
async function serve(page, { document = largeDocument(), answers = true } = {}) {
  const asked = [];
  await page.route(`${ORIGIN}/**`, async (route) => {
    const url = new URL(route.request().url());
    if (url.pathname === '/') return route.fulfill({ body: PAGE, contentType: 'text/html' });
    if (SCRIPTS[url.pathname]) {
      const body = readFileSync(path.join(ROOT, SCRIPTS[url.pathname]));
      return route.fulfill({ body, contentType: 'text/javascript' });
    }
    if (url.pathname !== '/deck.pdf' || !answers) return route.fulfill({ status: 404 });
    const range = /bytes=(\d+)-(\d+)/.exec(route.request().headers().range ?? '');
    asked.push(range ? range[0] : 'whole');
    const from = range ? Number(range[1]) : 0;
    const to = range ? Math.min(Number(range[2]), document.length - 1) : document.length - 1;
    return route.fulfill({
      status: range ? 206 : 200,
      body: document.subarray(from, to + 1),
      headers: {
        'content-type': 'application/pdf',
        'accept-ranges': 'bytes',
        'content-length': String(to - from + 1),
        ...(range ? { 'content-range': `bytes ${from}-${to}/${document.length}` } : {}),
      },
    });
  });
  await page.goto(`${ORIGIN}/`);
  return asked;
}

const acquire = (page, url, times = 1) =>
  page.evaluate(
    ([url, times]) =>
      Promise.all(
        Array.from({ length: times }, () =>
          window.cantaraPdf.acquire('deck', url, 65536, '/pdf.min.mjs', '/pdf.worker.min.mjs'),
        ),
      ),
    [url, times],
  );

test('a document is read in pieces, once for everybody who asks', async ({ page }) => {
  const asked = await serve(page);
  // The console's overview asks for the same document once per slide.
  expect(await acquire(page, '/deck.pdf', 20)).toEqual(Array(20).fill({ ok: true }));

  const shown = await page.evaluate(() => window.cantaraPdf.show('page', 'deck', 1, ''));
  expect(shown.drawn).toBe(true);
  expect(asked.filter((piece) => piece === 'whole')).toHaveLength(1);
  expect(asked.some((piece) => piece !== 'whole')).toBe(true);
});

test('a document at another address is a new version of it', async ({ page }) => {
  const asked = await serve(page);
  await acquire(page, '/deck.pdf?v=1');
  await acquire(page, '/deck.pdf?v=1');
  expect(asked.filter((piece) => piece === 'whole')).toHaveLength(1);
  await acquire(page, '/deck.pdf?v=2');
  expect(asked.filter((piece) => piece === 'whole')).toHaveLength(2);
});

test('where nothing answers, one caller hands it over and the others wait', async ({ page }) => {
  await serve(page, { answers: false });
  const example = readFileSync(path.join(ROOT, 'testfiles/Example.pdf')).toString('base64');
  const answers = await page.evaluate(async (base64) => {
    const ask = () =>
      window.cantaraPdf.acquire('deck', '/deck.pdf', 65536, '/pdf.min.mjs', '/pdf.worker.min.mjs');
    let handedOver = 0;
    const answers = await Promise.all(
      Array.from({ length: 5 }, async () => {
        const answer = await ask();
        if (!answer.wanted) return answer.ok;
        handedOver += 1;
        // As the browser build does it: the bytes, not a text of them.
        window.cantaraPdf.give('deck', Uint8Array.from(atob(base64), (c) => c.charCodeAt(0)));
        return (await window.cantaraPdf.open('deck', null, '/pdf.min.mjs', '/pdf.worker.min.mjs')).ok;
      }),
    );
    return { handedOver, answers };
  }, example);
  expect(answers).toEqual({ handedOver: 1, answers: Array(5).fill(true) });
});

test('a caller that has no bytes lets the next one try', async ({ page }) => {
  await serve(page, { answers: false });
  const second = await page.evaluate(async () => {
    const ask = () =>
      window.cantaraPdf.acquire('deck', null, 65536, '/pdf.min.mjs', '/pdf.worker.min.mjs');
    await ask();
    const next = ask();
    window.cantaraPdf.abandon('deck');
    return await next;
  });
  expect(second).toEqual({ wanted: true });
});
