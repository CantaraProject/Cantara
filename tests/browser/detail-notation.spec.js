// The notes of a song in the detail view.

import { test, expect } from '@playwright/test';
import { openLibrary } from './library.js';
import { WEB } from '../../playwright.config.js';

test.use({ baseURL: WEB });

/// Both have a melody, and not the same one.
const SONGS = ['Amazing Grace', 'Sei nicht stolz auf das, was du bist'];

test('the notes follow when another song is opened', async ({ page }) => {
  // The web build loads the engraver from a CDN; the test brings its own.
  await page.route('**/abcjs-basic-min.js', (route) =>
    route.fulfill({ path: 'node_modules/abcjs/dist/abcjs-basic-min.js' }));
  await openLibrary(page);

  const words = page.locator('.detail-song-notation svg');
  const open = (title) =>
    page.locator('.selection_item').filter({ hasText: title }).last().click();

  await open(SONGS[1]);
  await page.locator('.detail-tabs button').nth(1).click();
  await expect(words.first()).toContainText('stolz');

  await open(SONGS[0]);
  await expect(words.first()).toContainText('maz');
  await expect(words.first()).not.toContainText('stolz');

  // And back, so that a tune drawn before is drawn again.
  await open(SONGS[1]);
  await expect(words.first()).toContainText('stolz');
});
