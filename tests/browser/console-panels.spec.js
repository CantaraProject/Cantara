// The text view of the presenter console: the notes in it, and the bar between
// the words and the preview.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openSelection } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

const words = (page) => page.locator('.presenter-text-panel');
const preview = (page) => page.locator('.presenter-preview').first();
const bar = (page) => page.locator('.presenter-panels > .splitter');
const counter = (page) => page.locator('.slide-counter');
const box = (locator) => locator.boundingBox();

/// Starts a song with notes. The console stays in this tab.
async function startSong(page, context) {
  // From here, as in the other tests: they do not wait for a network.
  await page.route('**/abcjs-basic-min.js', (route) =>
    route.fulfill({ path: 'node_modules/abcjs/dist/abcjs-basic-min.js' }));
  await openSelection(page);
  await page.locator('.selection_item', { hasText: 'Amazing Grace' }).last().click();
  const opened = context.waitForEvent('page');
  await page.getByRole('button', { name: 'Start presentation' }).click();
  await opened;
  await page.bringToFront();
  await expect(words(page)).toBeVisible();
}

async function drag(page, x, y) {
  const at = await box(bar(page));
  const from = [at.x + at.width / 2, at.y + at.height / 2];
  await page.mouse.move(...from);
  await page.mouse.down();
  // The size of the page is asked for first.
  await page.waitForTimeout(200);
  await page.mouse.move(from[0] + x, from[1] + y, { steps: 5 });
  await page.mouse.up();
}

test('songs are shown with their notes if wanted', async ({ page, context }) => {
  await startSong(page, context);
  await expect(words(page).locator('svg')).toHaveCount(0);
  const notes = page.locator('.presenter-header').getByRole('button', { name: 'Notes' });
  await notes.click();
  await expect(notes).toHaveAttribute('aria-pressed', 'true');
  await expect(words(page).locator('.abc-notation-container svg').first()).toBeVisible();
  await expect(words(page)).toContainText('zing');

  // The current slide is marked and stays in view while the staffs are drawn.
  for (let step = 0; step < 3; step += 1) await page.keyboard.press('ArrowRight');
  await expect(counter(page)).toContainText('4 /');
  const current = words(page).locator('.presenter-slide-item.active');
  await expect(current).toHaveCount(1);
  await expect(current).toBeInViewport();

  await notes.click();
  await expect(words(page).locator('svg')).toHaveCount(0);
});

test('the bar divides the words and the preview', async ({ page, context }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await startSong(page, context);
  const before = { words: await box(words(page)), preview: await box(preview(page)) };

  await drag(page, 200, 0);
  await expect.poll(async () => (await box(words(page))).width).toBeGreaterThan(before.words.width + 150);
  const after = await box(preview(page));
  expect(after.width).toBeLessThan(before.preview.width - 100);
  // The slide in it is as large as the box.
  const slide = await box(preview(page).locator('.presentation').first());
  expect(Math.abs(slide.width - after.width)).toBeLessThan(2);

  // The next arrow key means the slide again and not the bar.
  const position = (await box(bar(page))).x;
  await page.keyboard.press('ArrowRight');
  await expect(counter(page)).toContainText('2 /');
  expect((await box(bar(page))).x).toBe(position);

  await bar(page).dblclick();
  await expect.poll(async () => Math.abs((await box(words(page))).width - before.words.width)).toBeLessThan(2);
});

test('on a phone the bar lies between them and goes up and down', async ({ page, context }) => {
  await startSong(page, context);
  await page.setViewportSize({ width: 390, height: 844 });
  const lies = await box(bar(page));
  expect(lies.width).toBeGreaterThan(lies.height);
  const above = await box(words(page));
  expect((await box(preview(page))).y).toBeGreaterThan(above.y + above.height);
  expect((await box(preview(page))).width).toBeLessThanOrEqual(390);

  for (const button of await page.locator('.view-toggle-btn').all()) {
    const at = await box(button);
    expect(at.x + at.width).toBeLessThanOrEqual(390);
  }

  await drag(page, 0, -120);
  await expect.poll(async () => (await box(words(page))).height).toBeLessThan(above.height - 90);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});
