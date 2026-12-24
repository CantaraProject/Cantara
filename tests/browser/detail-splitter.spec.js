// The bar between the list and the open element in the detail view.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openLibrary } from './library.js';

test.use({ baseURL: WEB });

const listWidth = async (page) =>
  (await page.locator('.detail-columns > .swipe-panel').first().boundingBox()).width;

async function drag(page, by) {
  const box = await page.locator('.splitter').boundingBox();
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await expect(page.locator('.splitter-held')).toHaveCount(1);
  await page.waitForTimeout(100);
  await page.mouse.move(x + by / 2, y, { steps: 4 });
  await page.mouse.move(x + by, y, { steps: 4 });
  await page.mouse.up();
  await expect(page.locator('.splitter-held')).toHaveCount(0);
}

test('the columns follow the bar, and stay that way', async ({ page }) => {
  await openLibrary(page);
  const before = await listWidth(page);

  await drag(page, -200);
  await expect.poll(async () => Math.abs(await listWidth(page) - (before - 200))).toBeLessThan(6);

  await openLibrary(page);
  await expect.poll(async () => Math.abs(await listWidth(page) - (before - 200))).toBeLessThan(6);

  await page.locator('.splitter').dblclick();
  await expect.poll(async () => Math.abs(await listWidth(page) - before)).toBeLessThan(6);
});

test('the bar can be moved with the keyboard, and not out of reach', async ({ page }) => {
  await openLibrary(page);
  const before = await listWidth(page);
  await page.locator('.splitter').focus();
  await page.keyboard.press('ArrowRight');
  await expect.poll(() => listWidth(page)).toBeGreaterThan(before + 10);

  await drag(page, 5000);
  const { width } = page.viewportSize();
  await expect.poll(() => listWidth(page)).toBeLessThan(width * 0.81);
});

test('a narrow window has no bar', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 800 });
  await openLibrary(page);
  await expect(page.locator('.splitter')).toBeHidden();
  await expect.poll(() => listWidth(page)).toBe(400);
});
