// A song in another key: for a look, for one presentation, and for good.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openLibrary, openSelection } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

/// Written in D major.
const SONG = 'Sei nicht stolz auf das, was du bist';
/// Written in F major.
const OTHER = 'Amazing Grace';

const key = (page) => page.locator('.transpose-key');
const press = (page, name) =>
  page.locator('.transpose-control').getByRole('button', { name, exact: true }).click();

test.beforeEach(async ({ page }) => {
  await page.route('**/abcjs-basic-min.js', (route) =>
    route.fulfill({ path: 'node_modules/abcjs/dist/abcjs-basic-min.js' }));
});

const openNotes = async (page, title) => {
  await page.locator('.selection_item').filter({ hasText: title }).last().click();
  await page.locator('.detail-tabs button').nth(1).click();
  await expect(page.locator('.detail-song-notation .abcjs-staff').first()).toBeAttached();
};
/// How many sharps and flats stand at the beginning of the first system.
const signs = (page) =>
  page.locator('.detail-song-notation .abcjs-staff-wrapper').first()
    .locator('.abcjs-key-signature path').count();

test('is moved in the detail view, and for this song alone', async ({ page }) => {
  await openLibrary(page);
  await openNotes(page, SONG);
  await expect(key(page)).toHaveText('D');
  await expect.poll(() => signs(page)).toBe(2);

  await press(page, 'Half a tone higher');
  await press(page, 'Half a tone higher');
  await expect(key(page)).toHaveText('E (+2)');
  await expect.poll(() => signs(page)).toBe(4);

  await openNotes(page, OTHER);
  await expect(key(page)).toHaveText('F');

  // Only looked at, so it is gone after a while.
  await openNotes(page, SONG);
  await press(page, 'Half a tone lower');
  await expect(key(page)).toHaveText(/^(D♭|Db|Eb) \(/);
  await press(page, 'Original key');
  await expect(key(page)).toHaveText('D');
});

test('is kept in the settings, used by both views, and taken back there', async ({ page }) => {
  await openLibrary(page);
  await openNotes(page, SONG);
  await press(page, 'Half a tone lower');
  await press(page, 'Half a tone lower');
  await press(page, 'Always show like this');
  await expect(page.getByRole('button', { name: 'Always show like this' })).toHaveCount(0);

  await page.reload();
  await expect(page.locator('.selection_item').first()).toBeVisible();
  await openNotes(page, SONG);
  await expect(key(page)).toHaveText('C (−2)');

  // The running order starts from it, and may differ for this one time.
  await openSelection(page);
  await page.locator('.selection_item').filter({ hasText: SONG }).last().click();
  await page.locator('.selected-item').click();
  await page.getByRole('button', { name: 'Specific' }).click();
  await expect(key(page)).toHaveText('C (−2)');
  await press(page, 'Half a tone higher');
  await expect(key(page)).toHaveText('Db (−1)');

  await page.goto('/Cantara/settings');
  const kept = page.locator('.transposition-row');
  await expect(kept).toContainText(SONG);
  await expect(kept).toContainText('−2');
  await kept.getByRole('button').click();
  await expect(kept).toHaveCount(0);
});

test('is what the slides are engraved in', async ({ page }) => {
  await openSelection(page);
  await page.locator('.selection_item').filter({ hasText: SONG }).last().click();
  await page.locator('.selected-item').click();
  await page.getByRole('button', { name: 'Specific' }).click();
  await page.locator('.song-options-content select').selectOption('notes');
  const slide = page.locator('.presentation-preview');
  await slide.click();
  const abc = () => slide.locator('[data-abc]').first().getAttribute('data-abc');
  await expect.poll(abc).toMatch(/^K:\s*D$/m);
  await press(page, 'Half a tone lower');
  await press(page, 'Half a tone lower');
  await expect.poll(abc).toMatch(/^K:\s*C$/m);
});
