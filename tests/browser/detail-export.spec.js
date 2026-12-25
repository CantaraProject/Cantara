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
