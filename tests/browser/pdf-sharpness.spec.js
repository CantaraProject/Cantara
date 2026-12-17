// A PDF page drawn at the resolution of the screen it is shown on.
//
// pdf.js draws a page into a canvas, and a canvas is a picture of a fixed
// number of pixels. The page used to be drawn at one canvas pixel per CSS
// pixel. On a desktop monitor the two are the same, so it looked right where
// Cantara was built. On a phone a CSS pixel is two or three of the screen's,
// so the browser stretched a small picture over the space and the text on a
// shared presentation's page came out blurred.
//
// This test needs neither of the servers the config starts: it loads
// `pdf_viewer.js` and pdf.js into an empty page from disk, the way a slide
// does, and asks what was drawn.

import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import path from 'node:path';

const ROOT = path.resolve(__dirname, '..', '..');
const ORIGIN = 'http://pdf.test';

const FILES = {
  '/pdf_viewer.js': ['assets/pdf_viewer.js', 'text/javascript'],
  '/pdf.min.mjs': ['node_modules/pdfjs-dist/build/pdf.min.mjs', 'text/javascript'],
  '/pdf.worker.min.mjs': ['node_modules/pdfjs-dist/build/pdf.worker.min.mjs', 'text/javascript'],
  '/Example.pdf': ['testfiles/Example.pdf', 'application/pdf'],
};

// The same nesting a picture slide puts a PDF page in, with the canvas's own
// inline style from `PdfPageCanvas`.
const PAGE = `<!DOCTYPE html><html><head><meta name="viewport" content="width=device-width, initial-scale=1">
<style>html, body { margin: 0; height: 100%; }
.presentation { position: absolute; inset: 0; display: grid; grid-template-rows: 1fr; }</style>
<script src="/pdf_viewer.js"></script></head><body>
<div class="presentation"><div style="height: 100%;">
  <div style="width: 100%; height: 100%; display: flex; align-items: center; justify-content: center;">
    <canvas id="page" style="display: block; max-width: 100%; max-height: 100%; visibility: hidden;"></canvas>
  </div>
</div></div></body></html>`;

async function serve(page) {
  await page.route(`${ORIGIN}/**`, async (route) => {
    const wanted = new URL(route.request().url()).pathname;
    if (wanted === '/') {
      return route.fulfill({ body: PAGE, contentType: 'text/html' });
    }
    const file = FILES[wanted];
    if (!file) return route.fulfill({ status: 404 });
    return route.fulfill({ body: readFileSync(path.join(ROOT, file[0])), contentType: file[1] });
  });
  await page.goto(`${ORIGIN}/`);
}

/// Opens the example document and shows its first page; what is on screen
/// afterwards, in canvas pixels and in CSS pixels.
async function showFirstPage(page) {
  return await page.evaluate(async () => {
    const bytes = new Uint8Array(await (await fetch('/Example.pdf')).arrayBuffer());
    let binary = '';
    for (const byte of bytes) binary += String.fromCharCode(byte);
    await window.cantaraPdf.open('example', btoa(binary), '/pdf.min.mjs', '/pdf.worker.min.mjs');
    const shown = await window.cantaraPdf.show('page', 'example', 1, '');
    const canvas = document.getElementById('page');
    const box = canvas.getBoundingClientRect();
    return {
      drawn: shown.drawn,
      pixels: { width: canvas.width, height: canvas.height },
      css: { width: box.width, height: box.height },
      viewport: { width: innerWidth, height: innerHeight },
    };
  });
}

test.describe('a PDF page on a high-density screen', () => {
  test.use({ viewport: { width: 412, height: 915 }, deviceScaleFactor: 3, isMobile: true, hasTouch: true });

  test('is drawn with a canvas pixel for every pixel of the screen', async ({ page }) => {
    await serve(page);
    const result = await showFirstPage(page);

    expect(result.drawn).toBe(true);
    // As wide as the phone, and no wider.
    expect(result.css.width).toBeLessThanOrEqual(result.viewport.width + 1);
    expect(result.css.width).toBeGreaterThan(result.viewport.width - 2);
    // Three canvas pixels to every CSS pixel, which is what makes it sharp.
    expect(result.pixels.width / result.css.width).toBeGreaterThan(2.9);
    expect(result.pixels.height / result.css.height).toBeGreaterThan(2.9);
  });
});

test.describe('a PDF page on an ordinary monitor', () => {
  test.use({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });

  test('is drawn exactly as large as it is shown, as before', async ({ page }) => {
    await serve(page);
    const result = await showFirstPage(page);

    expect(result.drawn).toBe(true);
    expect(Math.abs(result.pixels.width - result.css.width)).toBeLessThanOrEqual(1);
    expect(Math.abs(result.pixels.height - result.css.height)).toBeLessThanOrEqual(1);
  });

  test('is exported at the width asked for, whatever the screen', async ({ page }) => {
    await serve(page);
    await showFirstPage(page);
    const size = await page.evaluate(async () => {
      const result = await window.cantaraPdf.pageImage('example', 1, 1920);
      const picture = new Image();
      picture.src = result.data;
      await picture.decode();
      return { width: picture.width };
    });
    expect(size.width).toBe(1920);
  });
});
