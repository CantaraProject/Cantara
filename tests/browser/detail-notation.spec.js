// The notes of a song in the detail view.

import { test, expect } from '@playwright/test';
import { openLibrary } from './library.js';
import { WEB } from '../../playwright.config.js';

test.use({ baseURL: WEB });

/// Both have a melody, and not the same one.
const SONGS = ['Amazing Grace', 'Sei nicht stolz auf das, was du bist'];

test('the notes follow when another song is opened', async ({ page }) => {
  await openLibrary(page);

  const words = page.locator('.detail-song-notation svg');
  const open = (title) =>
    page.locator('.selection_item').filter({ hasText: title }).last().click();

  await open(SONGS[1]);
  await page.locator('.detail-tabs button').nth(1).click();
  await expect(words.first()).toContainText('stolz');

  await open(SONGS[0]);
  await expect(words.first()).toContainText('grace');
  await expect(words.first()).not.toContainText('stolz');

  // And back, so that a tune drawn before is drawn again.
  await open(SONGS[1]);
  await expect(words.first()).toContainText('stolz');
});

test('the notes have room around them and stay inside it', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await openLibrary(page);
  await page.locator('.selection_item').filter({ hasText: SONGS[1] }).last().click();
  await page.locator('.detail-tabs button').nth(1).click();
  await expect(page.locator('.detail-song-notation .abcjs-staff').first()).toBeAttached();

  const { left, right } = await page.locator('.detail-song-notation').evaluate((sheet) => {
    const around = sheet.getBoundingClientRect();
    const drawn = [...sheet.querySelectorAll('svg path, svg text')].map((node) => node.getBoundingClientRect());
    return {
      left: Math.min(...drawn.map((box) => box.left)) - around.left,
      right: around.right - Math.max(...drawn.map((box) => box.right)),
    };
  });
  expect(left).toBeGreaterThan(6);
  expect(right).toBeGreaterThan(6);
});

test('the title is above the notes once the settings say so', async ({ page }) => {
  const title = page.locator('.detail-notation-title');
  const openNotes = async () => {
    await page.locator('.selection_item').filter({ hasText: SONGS[1] }).last().click();
    await page.locator('.detail-tabs button').nth(1).click();
    await expect(page.locator('.detail-song-notation')).toBeVisible();
  };
  await openLibrary(page);
  await openNotes();
  await expect(title).toHaveCount(0);

  await page.goto('/Cantara/settings');
  await page.locator('#settings-notation-title').check();
  await openLibrary(page);
  await openNotes();
  await expect(title).toHaveText(SONGS[1]);
});

test('the notes can be written out as they are sung, and stay that way', async ({ page }) => {
  const sheets = page.locator('.detail-song-notation svg');
  const layout = (name) => page.locator('.notes-layout').getByRole('button', { name });
  const openNotes = async () => {
    await openLibrary(page);
    await page.locator('.selection_item').filter({ hasText: SONGS[0] }).last().click();
    await page.locator('.detail-tabs button').nth(1).click();
    await expect(sheets.first()).toContainText('grace');
  };
  await openNotes();
  await expect(sheets).toHaveCount(1);

  // A staff for each verse, one below the other, as large as chosen.
  await layout(/Wie gesungen|As sung/).click();
  const parts = page.locator('.sung-part');
  await expect(parts).toHaveCount(3);
  await expect(parts.locator('svg')).toHaveCount(3);
  await expect(parts.nth(2)).toContainText('Through');
  const tops = await parts.evaluateAll((all) => all.map((part) => part.getBoundingClientRect().top));
  expect(tops).toEqual([...tops].sort((a, b) => a - b));
  expect(new Set(tops).size).toBe(3);

  // A setting, and not only of this song.
  await openNotes();
  await expect(parts).toHaveCount(3);

  await layout(/Kompakt|Compact/).click();
  await expect(parts).toHaveCount(0);
  await expect(sheets).toHaveCount(1);
});
