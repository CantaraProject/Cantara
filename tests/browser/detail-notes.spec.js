// Going from song to song in the detail view while the notes are shown.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openLibrary } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

test('a song without notes is opened as text after one with notes', async ({ page }) => {
  const errors = [];
  page.on('pageerror', (error) => errors.push(String(error)));
  // From here, as in the other tests: they do not wait for a network.
  await page.route('**/abcjs-basic-min.js', (route) =>
    route.fulfill({ path: 'node_modules/abcjs/dist/abcjs-basic-min.js' }));
  await openLibrary(page);
  const songs = page.locator('.selection_item');
  const withNotes = songs.filter({ hasText: 'Amazing Grace' }).last();
  const without = songs.filter({ hasText: 'Alas' }).first();
  const pane = page.locator('.detail-pane');
  const staff = pane.locator('.abc-notation-container svg');
  const notes = pane.locator('.detail-tabs').getByRole('button', { name: 'Notation' });

  await withNotes.click();
  await notes.click();
  await expect(staff).toBeVisible();

  // Back and forth: the notes are there again for a song that has some.
  for (let turn = 0; turn < 2; turn += 1) {
    await without.click();
    await expect(pane.locator('h3')).toContainText('Alas');
    await expect(pane.locator('.detail-song-text')).toContainText('Alas');
    await expect(staff).toHaveCount(0);
    await expect(notes).toHaveCount(0);

    await withNotes.click();
    await expect(pane.locator('h3')).toContainText('Amazing Grace');
    await expect(staff).toBeVisible();
    await expect(notes).toBeVisible();
  }
  expect(errors).toEqual([]);
});
