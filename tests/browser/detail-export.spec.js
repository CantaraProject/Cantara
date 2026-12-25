// What the detail view does with the open element beside showing it: putting
// it into the running order, and exporting it.

import { readFile } from 'node:fs/promises';
import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openLibrary } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

const SONG = 'Sei nicht stolz auf das, was du bist';

test.beforeEach(async ({ page }) => {
  await page.route('**/abcjs-basic-min.js', (route) =>
    route.fulfill({ path: 'node_modules/abcjs/dist/abcjs-basic-min.js' }));
  await openLibrary(page);
});

const open = (page, title) =>
  page.locator('.selection_item').filter({ hasText: title }).last().click();

/// Exports the open element as `kind` and hands back the file.
async function exported(page, kind) {
  await page.locator('#detail-export').click();
  await page.locator(`[data-export="${kind}"]`).click();
  const download = page.waitForEvent('download');
  await page.locator('.element-export .primary').click();
  const file = await download;
  await expect(page.locator('.element-export')).toHaveCount(0);
  return { name: file.suggestedFilename(), bytes: await readFile(await file.path()) };
}

test('the open element is put into the running order', async ({ page }) => {
  await open(page, SONG);
  const add = page.locator('#detail-add-to-selection');
  await expect(add).toHaveText('Add to selection');
  await add.click();
  await expect(add).toHaveText('Add to selection (1)');

  await page.locator('#view-mode-toggle').click();
  await expect(page.locator('.selected-item, .selected_item').filter({ hasText: SONG })).toHaveCount(1);
});

for (const kind of ['pdf-notes', 'pdf-text']) {
  test(`a song becomes a PDF: ${kind}`, async ({ page }, testInfo) => {
    await open(page, SONG);
    const { name, bytes } = await exported(page, kind);
    await testInfo.attach(name, { body: bytes, contentType: 'application/pdf' });

    expect(name).toBe(`${SONG}.pdf`);
    expect(bytes.subarray(0, 5).toString()).toBe('%PDF-');
    // A page with nothing on it is a tenth of this.
    expect(bytes.length).toBeGreaterThan(150_000);
  });
}

test('a song is exported in the key it is seen in', async ({ page }) => {
  await open(page, SONG);
  await page.locator('.detail-tabs button').nth(1).click();
  const higher = page.locator('.transpose-control').getByRole('button', { name: 'Half a tone higher' });
  await higher.click();
  await higher.click();
  await expect(page.locator('.transpose-key')).toHaveText('E (+2)');

  const { name, bytes } = await exported(page, 'abc');
  expect(name).toBe(`${SONG}.abc`);
  expect(bytes.toString()).toContain('\nK:E\n');
});

test('the key is kept while other songs are looked at, and goes into the running order', async ({ page }) => {
  await open(page, SONG);
  await page.locator('.detail-tabs button').nth(1).click();
  const higher = page.locator('.transpose-control').getByRole('button', { name: 'Half a tone higher' });
  // Twice at the same place: a button that moves away puts another one there.
  const before = await higher.boundingBox();
  await higher.click();
  await expect(page.locator('.transpose-key').first()).toHaveText('Eb (+1)');
  expect((await higher.boundingBox()).x).toBeCloseTo(before.x, 0);
  await higher.click();

  await page.locator('#searchinput').fill('MultiPage');
  await page.locator('.search-result').first().click();
  await expect(page.locator('.detail-header')).toContainText('MultiPage');
  await open(page, SONG, { again: true });
  await page.locator('.detail-tabs button').nth(1).click();
  await expect(page.locator('.transpose-key').first()).toHaveText('E (+2)');

  await page.locator('#detail-add-to-selection').click();
  await page.locator('#view-mode-toggle').click();
  await page.locator('.selected-item, .selected_item').filter({ hasText: SONG }).click();
  await page.getByRole('button', { name: 'Specific' }).click();
  await expect(page.locator('.transpose-key').first()).toHaveText('E (+2)');
});

test('the paper of a PDF can be chosen, and is offered again', async ({ page }) => {
  await open(page, SONG);
  await page.locator('#detail-export').click();
  await page.locator('[data-export="pdf-notes"]').click();
  await page.locator('#export-paper').selectOption('a5');
  await page.locator('#export-orientation').selectOption('landscape');
  await page.locator('.element-export .note-size-control').getByRole('button', { name: 'Larger notes' }).click();
  await page.locator('.element-export .export-menu-actions .outline').click();

  const { bytes } = await exported(page, 'pdf-notes');
  expect(bytes.toString('latin1')).toContain('/MediaBox [0 0 595.28 419.53]');
});

test('larger notes are broken into more systems, smaller ones into the same', async ({ page }) => {
  await open(page, SONG);
  await page.locator('.detail-tabs button').nth(1).click();
  const systems = page.locator('.detail-song-notation .abcjs-staff-wrapper');
  await expect(systems.first()).toBeVisible();
  const usual = await systems.count();
  const height = async () => (await systems.first().boundingBox())?.height ?? Infinity;
  const usualHeight = await height();

  const size = page.locator('.note-size-control');
  for (let step = 0; step < 4; step += 1) {
    await size.getByRole('button', { name: 'Larger notes' }).click();
  }
  await expect(size.locator('output')).toHaveText('200 %');
  await expect.poll(() => systems.count()).toBeGreaterThan(usual);

  await size.getByRole('button', { name: 'Normal size' }).click();
  await expect.poll(() => systems.count()).toBe(usual);
  for (let step = 0; step < 5; step += 1) {
    await size.getByRole('button', { name: 'Smaller notes' }).click();
  }
  await expect(size.locator('output')).toHaveText('50 %');
  await expect.poll(height).toBeLessThan(usualHeight * 0.7);
  expect(await systems.count()).toBe(usual);
});

test('an element that is no song is exported as its file', async ({ page }) => {
  await page.locator('#searchinput').fill('MultiPage');
  await page.locator('.search-result').first().click();
  await expect(page.locator('.detail-header')).toContainText('MultiPage');

  await page.locator('#detail-export').click();
  await expect(page.locator('[data-export]')).toHaveCount(1);
  await page.locator('.element-export .outline').click();

  const { name, bytes } = await exported(page, 'source');
  expect(name).toBe('MultiPage.pdf');
  expect(bytes.equals(await readFile('testfiles/MultiPage.pdf'))).toBe(true);
});
