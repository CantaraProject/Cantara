// A PowerPoint and an OpenDocument presentation in the application itself:
// shown in one tab and led from another, and exported to PowerPoint.

import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { WEB } from '../../playwright.config.js';
import { openLibrary, openSelection, search } from './library.js';

// What PptxGenJS itself writes with, so it is always there.
const JSZip = createRequire(createRequire(__filename).resolve('pptxgenjs'))('jszip');

test.use({ baseURL: WEB, locale: 'en-US' });

/// Goes to the presentations in the list, and takes one.
async function takeAnimated(page, format) {
  await page.locator('.selection-sidebar-item').nth(4).click();
  // The two fixtures have the same name but for the ending, which the list
  // leaves out; the PowerPoint file comes second.
  const found = page.locator('.selection_item', { hasText: 'Animated' });
  await expect(found).toHaveCount(2);
  await found.nth(format === 'odp' ? 0 : 1).click();
}

const next = (presentation) =>
  presentation.locator('.presentation').click({ position: { x: 100, y: 100 } });

const up = (presentation) => presentation.locator('.office-page').first();

async function at(presentation, page, step) {
  await expect(up(presentation)).toHaveAttribute('data-page', String(page));
  await expect(up(presentation)).toHaveAttribute('data-step', String(step));
  await expect(up(presentation)).toHaveAttribute('data-drawn', '');
}

for (const format of ['odp', 'pptx']) {
  test(`${format}: next plays the effects first and then turns the page`, async ({ page, context }) => {
    await openSelection(page);
    await takeAnimated(page, format);
    const opened = context.waitForEvent('page');
    await page.getByRole('button', { name: /start presentation/i }).click();
    const presentation = await opened;
    await expect(up(presentation)).toHaveAttribute('data-office', new RegExp(`\\.${format}$`));

    await at(presentation, 1, 0);
    for (const [number, step] of [[2, 0], [2, 1], [2, 2], [2, 3], [3, 0]]) {
      await next(presentation);
      await at(presentation, number, step);
    }

    // The console in the first tab has come along, and leads back.
    await expect(page.locator('.slide-counter')).toHaveText(/^\s*3 \/ 4/);
    await page.getByRole('button', { name: 'Previous', exact: true }).click();
    await at(presentation, 2, 3);
    await expect(page.locator('.slide-counter')).toHaveText(/^\s*2 \/ 4/);
  });
}

test('a presentation is found by its words and shown in the library', async ({ page }) => {
  await openLibrary(page);
  await search(page, 'thanksgiving');
  await page.locator('.search-result-title', { hasText: 'Animated' }).first().click();
  await expect(page.locator('.office-scroll-page canvas').first()).toBeVisible();
  await expect
    .poll(() => page.locator('.office-scroll-page canvas').first().evaluate((canvas) => canvas.width))
    .toBeGreaterThan(300);
});

test('the PowerPoint export takes the slides over as they are', async ({ page }, testInfo) => {
  // A web build gets PptxGenJS from elsewhere, which is not what is tested.
  await page.route(/cdn\.jsdelivr\.net.*pptxgen/, (route) =>
    route.fulfill({ path: 'node_modules/pptxgenjs/dist/pptxgen.bundle.js' }));
  await openSelection(page);
  await page.locator('.selection_item', { hasText: 'Alas' }).first().click();
  await takeAnimated(page, 'pptx');
  await page.getByRole('button', { name: /^export/i }).first().click();
  await page.locator('.export-menu-modal').getByText('PowerPoint', { exact: true }).click();
  const download = page.waitForEvent('download');
  await page.locator('.export-menu-actions').getByRole('button').last().click();
  const file = path.join(testInfo.outputDir, 'export.pptx');
  await (await download).saveAs(file);

  const deck = await JSZip.loadAsync(readFileSync(file));
  const names = Object.keys(deck.files).filter((name) => /^ppt\/slides\/slide\d+\.xml$/.test(name));
  const slides = await Promise.all(names.map((name) => deck.file(name).async('string')));

  const title = slides.filter((slide) => slide.includes('Harvest Festival'));
  expect(title, 'the text is text and not a picture of it').toHaveLength(1);
  expect(slides.some((slide) => slide.includes('did my Savior'))).toBe(true);
  // Two of the pages of the original have effects.
  expect(slides.filter((slide) => slide.includes('<p:timing')).length).toBeGreaterThanOrEqual(2);
  // One slide for each page, whatever happens on it.
  const listed = (await deck.file('ppt/presentation.xml').async('string')).match(/<p:sldId /g);
  expect(listed).toHaveLength(names.length);
});
