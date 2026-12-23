// How a design sets text: the box behind the words, where lines divide. The markup tests say the settings reach the
// slide; what they do to it is the browser's to say.

import { test, expect } from '@playwright/test';
import { show, next, open, ADDRESSES } from './service.js';
import { WEB } from '../../playwright.config.js';

test.use({ viewport: { width: 1920, height: 1080 } });

const box = (stage) => stage.locator('.slide-content-box');
const sizeOf = async (locator) => {
  await expect(locator).toBeVisible();
  return locator.boundingBox();
};
const service = async (page, request, name, slide = 0) => {
  await show(request, name);
  for (let moved = 0; moved < slide; moved++) await next(request);
  return open(page, ADDRESSES.congregation);
};

test('the box is as wide as the words, with the same room around them', async ({ page, request }) => {
  const stage = await service(page, request, 'boxed verse');
  await expect(stage).toContainText('Amen');
  const short = await sizeOf(box(stage));
  expect(short.width).toBeLessThan(900);
  // In the middle, where the words are.
  expect(Math.abs(short.x + short.width / 2 - 960)).toBeLessThan(2);

  await next(request);
  await expect(stage).toContainText('Barmherzigkeit');
  const long = await sizeOf(box(stage));
  expect(long.width).toBeGreaterThan(short.width);
  expect(long.x).toBeGreaterThanOrEqual(0);
  expect(long.x + long.width).toBeLessThanOrEqual(1920);
});

test('a box of one width does not change from slide to slide', async ({ page, request }) => {
  const stage = await service(page, request, 'wide boxed verse');
  await expect(stage).toContainText('Amen');
  const first = await sizeOf(box(stage));
  await next(request);
  await expect(stage).toContainText('Barmherzigkeit');
  expect((await sizeOf(box(stage))).width).toBe(first.width);
});

test('a long line is divided in two halves instead of leaving a word behind', async ({ page, request }) => {
  await page.setViewportSize({ width: 1100, height: 900 });
  const widths = async (name, line) => {
    const stage = await service(page, request, name, 1);
    await expect(stage).toContainText('Barmherzigkeit');
    return stage.locator(line).first().evaluate((element) => {
      const range = document.createRange();
      range.selectNodeContents(element.firstChild);
      const text = element.firstChild.nodeType === 3 ? element.firstChild : element.querySelector('p').firstChild;
      range.selectNodeContents(text);
      return [...range.getClientRects()].map((rect) => rect.width);
    });
  };
  const plain = await widths('plain verse', '.main-content p');
  const balanced = await widths('boxed verse', '.verse-line');
  expect(plain.length).toBeGreaterThan(1);
  expect(balanced.length).toBeGreaterThan(1);
  const raggedness = (lines) => Math.min(...lines) / Math.max(...lines);
  expect(raggedness(balanced)).toBeGreaterThan(raggedness(plain));
});

test('justified words are divided where their language allows', async ({ page, request }) => {
  // Too narrow for the longest word.
  await page.setViewportSize({ width: 420, height: 900 });
  const stage = await service(page, request, 'justified verse', 1);
  const verse = stage.locator('.main-content p');
  await expect(verse).toHaveAttribute('lang', 'de');
  await expect(verse).toContainText('Barm\u00adher\u00adzig\u00adkeit');
  const { client, scroll } = await verse.evaluate((element) => ({
    client: element.clientWidth,
    scroll: element.scrollWidth,
  }));
  expect(scroll).toBeLessThanOrEqual(client);
});

test('a document scrolls inside its box', async ({ page, request }) => {
  const stage = await service(page, request, 'boxed document');
  const around = await sizeOf(box(stage));
  expect(around.y).toBeGreaterThanOrEqual(0);
  expect(around.y + around.height).toBeLessThanOrEqual(1080);
  const document = stage.locator('.markdown-slide');
  expect(await document.evaluate((element) => element.scrollHeight > element.clientHeight)).toBe(true);
});

test('the editor shows the box in its preview while it is being set', async ({ page }) => {
  await page.goto(`${WEB}/Cantara/settings/design/0`);
  const preview = page.locator('.slide-content-box').first();
  const shown = page.getByLabel('Show a box behind the text');
  await expect(shown).toBeVisible();
  await expect(preview).toHaveCount(0);

  await shown.check();
  await expect(preview).toBeVisible();
  await page.getByLabel('Rounding of the corners').fill('60');
  await expect(preview).toHaveCSS('border-radius', '60px');

  // Switched off and on again, it is the box it was.
  await shown.uncheck();
  await expect(preview).toHaveCount(0);
  await shown.check();
  await expect(preview).toHaveCSS('border-radius', '60px');
});
