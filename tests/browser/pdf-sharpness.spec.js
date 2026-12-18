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
  '/MultiPage.pdf': ['testfiles/MultiPage.pdf', 'application/pdf'],
};

const MAX_PAGE_PIXELS = 16 * 1024 * 1024;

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

  test('rounds a capped bitmap down instead of past the pixel limit', async ({ page }) => {
    await serve(page);
    const size = await page.evaluate((max) => {
      // The review case: a 4:3 page at 1920×1440 CSS pixels and density 3,
      // after the area cap has brought the fractional bitmap onto the limit.
      const shownW = 1920;
      const shownH = 1440;
      let sharpness = 3;
      const area = shownW * shownH * sharpness * sharpness;
      sharpness *= Math.sqrt(max / area);
      const viewportW = shownW * sharpness;
      const viewportH = shownH * sharpness;
      return {
        rounded: Math.round(viewportW) * Math.round(viewportH),
        fitted: window.cantaraPdf.bitmapSize(viewportW, viewportH),
        // Uncapped sizes keep ordinary rounding, including an export that is
        // itself larger than the cap.
        plain: window.cantaraPdf.bitmapSize(1920.4, 1080.6),
        // Both the rounded and the floored size are over the cap, so this stays
        // on ordinary rounding — the export path, which is allowed to be larger.
        huge: window.cantaraPdf.bitmapSize(8192.6, 3000.6),
      };
    }, MAX_PAGE_PIXELS);

    expect(size.rounded).toBeGreaterThan(MAX_PAGE_PIXELS);
    expect(size.fitted.width * size.fitted.height).toBeLessThanOrEqual(MAX_PAGE_PIXELS);
    expect(size.fitted.width).toBeLessThanOrEqual(8192);
    expect(size.fitted.height).toBeLessThanOrEqual(8192);
    expect(size.plain).toEqual({ width: 1920, height: 1081 });
    expect(size.huge).toEqual({ width: 8193, height: 3001 });
  });
});

test.describe('a scrolling PDF on a high-density screen', () => {
  test.use({ viewport: { width: 412, height: 700 }, deviceScaleFactor: 3 });

  test('releases a scrolled-away page and draws it again on the way back', async ({ page }) => {
    await serve(page);
    const opened = await page.evaluate(async () => {
      document.body.innerHTML = `
        <div id="doc" style="width: 360px; height: 220px; overflow: auto;">
          <canvas data-page="1"></canvas>
          <canvas data-page="2"></canvas>
          <canvas data-page="3"></canvas>
        </div>`;
      const bytes = new Uint8Array(await (await fetch('/MultiPage.pdf')).arrayBuffer());
      let binary = '';
      for (const byte of bytes) binary += String.fromCharCode(byte);
      await window.cantaraPdf.open('multi', btoa(binary), '/pdf.min.mjs', '/pdf.worker.min.mjs');
      return await window.cantaraPdf.setupScroll('doc', 'multi');
    });
    expect(opened.ok).toBe(true);

    await page.waitForFunction(() => {
      const canvas = document.querySelector('[data-page="1"]');
      return canvas && canvas.width > 1 && canvas.dataset.drawnAt;
    });

    await page.evaluate(() => {
      const doc = document.getElementById('doc');
      doc.scrollTop = doc.scrollHeight;
      doc.dispatchEvent(new Event('scroll'));
    });

    await page.waitForFunction(() => {
      const away = document.querySelector('[data-page="1"]');
      const here = document.querySelector('[data-page="3"]');
      return away && away.width === 1 && !away.dataset.drawnAt
        && here && here.width > 1 && here.dataset.drawnAt;
    });

    const retained = await page.evaluate(() => {
      const canvases = [...document.querySelectorAll('canvas[data-page]')];
      const away = document.querySelector('[data-page="1"]').getBoundingClientRect();
      return {
        // The CSS box stays, so the scrollbar does not jump when the bitmap goes.
        awayHeight: away.height,
        // Only the pages near the viewport keep a backing store.
        large: canvases.filter((canvas) => canvas.width > 1).length,
      };
    });
    expect(retained.awayHeight).toBeGreaterThan(100);
    expect(retained.large).toBeLessThan(3);

    await page.evaluate(() => {
      const doc = document.getElementById('doc');
      doc.scrollTop = 0;
      doc.dispatchEvent(new Event('scroll'));
    });

    await page.waitForFunction(() => {
      const canvas = document.querySelector('[data-page="1"]');
      const box = canvas.getBoundingClientRect();
      // Drawn again at the screen's density, not as a 1×1 stand-in.
      return canvas.width > 1 && canvas.dataset.drawnAt && canvas.width / box.width > 2.5;
    });
  });
});
