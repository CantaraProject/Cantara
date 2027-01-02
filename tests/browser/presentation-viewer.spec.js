// The drawing of PowerPoint and OpenDocument slides: `office_viewer.js` and the
// library behind it, in an empty page.
//
// Like `pdf-loading.spec.js`, this needs neither of the servers the config
// starts. What it cannot get here is the presentation with a slide for each
// layer, which Rust makes; any presentation will do for how it is opened,
// drawn and put together.

import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import path from 'node:path';

const ROOT = path.resolve(__dirname, '..', '..');
const ORIGIN = 'http://office.test';
const LIBRARY = '/lib/office.mjs';
const TYPES = { '.mjs': 'text/javascript', '.js': 'text/javascript', '.wasm': 'application/wasm' };
const PAGE = `<!DOCTYPE html><html><head><script src="/office_viewer.js"></script></head><body>
<div id="page" class="office-page" data-office="deck" style="position: relative; width: 640px; height: 360px;">
  <canvas data-layer="a" data-index="0" style="position: absolute; width: 100%; height: 100%;"></canvas>
  <canvas data-layer="b" data-index="1" style="position: absolute; width: 100%; height: 100%;"></canvas>
</div>
<canvas id="still" style="width: 320px; height: 180px;"></canvas></body></html>`;

/// Serves the page, the library and the presentation, and counts how often the
/// presentation is asked for.
async function serve(page, file, { answers = true } = {}) {
  const asked = { times: 0 };
  await page.route(`${ORIGIN}/**`, (route) => {
    const { pathname } = new URL(route.request().url());
    if (pathname === '/') return route.fulfill({ body: PAGE, contentType: 'text/html' });
    if (pathname === '/deck') {
      asked.times += 1;
      return answers
        ? route.fulfill({ body: readFileSync(path.join(ROOT, 'testfiles', file)) })
        : route.fulfill({ status: 404 });
    }
    const from = pathname === '/office_viewer.js'
      ? path.join(ROOT, 'assets/office_viewer.js')
      : path.join(ROOT, 'node_modules/cantara-office', path.basename(pathname));
    return route.fulfill({
      body: readFileSync(from),
      contentType: TYPES[path.extname(from)],
    });
  });
  await page.goto(`${ORIGIN}/`);
  return asked;
}

const acquire = (page, url, times = 1) =>
  page.evaluate(
    ([url, times, library]) =>
      Promise.all(
        Array.from({ length: times }, () => window.cantaraOffice.acquire('deck', url, library)),
      ),
    [url, times, LIBRARY],
  );

/// How much of a canvas has something on it, from 0 to 1.
const covered = (page, selector) =>
  page.locator(selector).evaluate((canvas) => {
    if (!canvas.width) return 0;
    const { data } = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height);
    let count = 0;
    for (let i = 3; i < data.length; i += 4) if (data[i] > 0) count += 1;
    return count / (data.length / 4);
  });

for (const file of ['Animated.pptx', 'Animated.odp']) {
  test(`the layers of ${file} are drawn, and only the first has paper under it`, async ({ page }) => {
    await serve(page, file);
    expect(await acquire(page, '/deck')).toEqual([{ ok: true }]);
    await expect(page.locator('#page')).not.toHaveAttribute('data-drawn');

    const drawn = await page.evaluate(() => window.cantaraOffice.draw('page', []));
    expect(drawn).toEqual({ drawn: true });
    await expect(page.locator('#page')).toHaveAttribute('data-drawn', '');
    expect(await covered(page, '[data-index="0"]')).toBe(1);
    expect(await covered(page, '[data-index="1"]')).toBeGreaterThan(0);
  });
}

test('a page that was turned past is not drawn to the end', async ({ page }) => {
  await serve(page, 'Animated.pptx');
  await acquire(page, '/deck');
  const drawn = await page.evaluate(() => {
    const drawing = window.cantaraOffice.draw('page', []);
    document.getElementById('page').remove();
    return drawing;
  });
  expect(drawn).toEqual({ drawn: false });
});

test('however many ask for a presentation, it is read once', async ({ page }) => {
  const asked = await serve(page, 'Animated.pptx');
  const answers = await acquire(page, '/deck', 5);
  expect(answers).toEqual(Array(5).fill({ ok: true }));
  expect(asked.times).toBe(1);

  // A file that was saved again has another address.
  await acquire(page, '/deck?v=2');
  expect(asked.times).toBe(2);
});

test('a presentation without an address is handed over by one of those who ask', async ({ page }) => {
  await serve(page, 'Animated.pptx', { answers: false });
  const base64 = readFileSync(path.join(ROOT, 'testfiles/Animated.pptx')).toString('base64');
  const answers = await page.evaluate(
    async ([base64, library]) => {
      const viewer = window.cantaraOffice;
      const first = await viewer.acquire('deck', '/deck', library);
      const second = viewer.acquire('deck', null, library);
      const opened = await viewer.open('deck', base64, library);
      return [first, await second, opened];
    },
    [base64, LIBRARY],
  );
  expect(answers).toEqual([{ wanted: true }, { ok: true }, { ok: true }]);
});

test('a damaged file is an error and not an endless wait', async ({ page }) => {
  await serve(page, 'Banner.png');
  expect(await acquire(page, '/deck')).toEqual([{ wanted: true }]);
  const opened = await page.evaluate(
    (library) => window.cantaraOffice.open('deck', btoa('no presentation'), library),
    LIBRARY,
  );
  expect(opened.ok).toBe(false);
  expect(opened.error).not.toBe('');
});

test('a thumbnail and a picture are the layers put together as they stand', async ({ page }) => {
  await serve(page, 'Animated.pptx');
  await acquire(page, '/deck');
  const result = await page.evaluate(async () => {
    const layer = (index, bottom, changes = {}) => ({
      index, bottom, origin: [0.5, 0.5], offset: [0, 0], rotation: 0, scale: [1, 1], opacity: 1,
      ...changes,
    });
    const viewer = window.cantaraOffice;
    const still = await viewer.still('still', 'deck', [layer(0, true)]);
    const moved = [layer(0, true), layer(1, false, { offset: [0.2, 0], rotation: 20 })];
    const plain = await viewer.picture('deck', [layer(0, true)], 400);
    const composed = await viewer.picture('deck', moved, 400);
    const size = await new Promise((resolve) => {
      const image = new Image();
      image.onload = () => resolve([image.naturalWidth, image.naturalHeight]);
      image.src = plain.data;
    });
    return { still, size, same: plain.data === composed.data };
  });
  expect(result).toEqual({ still: { drawn: true }, size: [400, 225], same: false });
  expect(await covered(page, '#still')).toBe(1);
});
