// What a search result says about itself beside its name: what kind of element
// it is, whether there are notes for it, and where it lies.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openLibrary, search } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

const hit = (page, name) => page.locator('.search-result', { hasText: name });

/// One element of each kind the bundled library has.
for (const [query, name, kind] of [
  ['amazing', 'Amazing Grace', 'Song'],
  ['banner', 'Banner', 'Picture'],
  ['multipage', 'MultiPage', 'Presentation file (PDF)'],
  ['animated', 'Animated', 'Presentation file (PPTX)'],
  ['example', 'example', 'Markdown'],
]) {
  test(`a hit is marked as what it is: ${kind}`, async ({ page }) => {
    await openLibrary(page);
    await search(page, query);
    const mark = hit(page, name).getByRole('img', { name: kind, exact: true }).first();
    await expect(mark).toBeVisible();
    await expect(mark.locator('svg')).toBeVisible();
  });
}

for (const width of [1280, 360]) {
  test(`the marks stand around the name in a window ${width} wide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await openLibrary(page);
    await search(page, 'Sei nicht stolz');
    const song = hit(page, 'Sei nicht stolz').first();
    const box = (part) => song.locator(part).boundingBox();
    const [type, title, notes, source] = [
      await box('.search-result-type'),
      await box('.search-result-title'),
      await box('.notes-mark'),
      await box('.source-mark'),
    ];
    expect(type.x + type.width).toBeLessThanOrEqual(title.x);
    expect(title.x + title.width).toBeLessThanOrEqual(notes.x);
    expect(notes.x + notes.width).toBeLessThanOrEqual(source.x);
    expect(source.x + source.width).toBeLessThanOrEqual(width);
    // All of them on the first line of the name.
    for (const mark of [type, notes, source]) expect(Math.abs(mark.y - title.y)).toBeLessThan(4);
    await expect(song.locator('.source-mark')).toHaveAttribute('title', 'In the cloud');
  });
}

test('a hit without notes has no clef', async ({ page }) => {
  await openLibrary(page);
  await search(page, 'banner');
  await expect(hit(page, 'Banner').locator('.source-mark')).toBeVisible();
  await expect(hit(page, 'Banner').locator('.notes-mark')).toHaveCount(0);
});
