// Passages of the Bible in the web build: a translation added in the settings,
// a passage put into the running order, and a chapter to read.
//
// See `docs/specs/0015-bible-passages.md`. How a passage is divided and how
// verses are counted is tested in `crates/cantara-bible`; this is about the
// way from the file to the slide.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openSelection } from './library.js';

test.use({ baseURL: WEB });

/// A translation with Psalm 51 and John 3. `titles` is how many verses the
/// title of the psalm takes, which is what the numbering is recognised by.
function translation(id, language, titles) {
  const verses = [];
  for (let verse = 1; verse <= 19 + titles; verse++) {
    verses.push({ book_num: 19, chapter: 51, verse, text: `${language} psalm ${verse - titles}.` });
  }
  for (let verse = 1; verse <= 36; verse++) {
    verses.push({ book_num: 43, chapter: 3, verse, text: `${language} john ${verse}.` });
  }
  return {
    name: `${id}.bible.json`,
    mimeType: 'application/json',
    buffer: Buffer.from(
      JSON.stringify({ translation: { id, name: `Bible ${id}`, abbreviation: id, language }, verses }),
    ),
  };
}

/// Adds both translations in the settings and opens the Bible in the selection.
async function openPicker(page) {
  await page.goto('/Cantara/settings');
  await page.locator('#bible-file').setInputFiles([translation('ONE', 'de', 2), translation('TWO', 'en', 0)]);
  await expect(page.locator('.bible-modules li')).toHaveCount(2);
  await openSelection(page);
  await page.locator('.selection-sidebar-item').last().click();
  await expect(page.locator('#bible-reference')).toBeVisible();
}

test('the same text stands side by side where the verses are counted differently', async ({ page }) => {
  await openPicker(page);
  await page.locator('.bible-translations input').nth(1).check();

  await page.locator('#bible-reference').fill('Ps 51,3-4');
  await page.locator('#bible-add').click();
  await expect(page.locator('#selected-items-list > .selected-item')).toContainText('Psalm 51,3–4');

  await page.locator('#selected-items-list > .selected-item').click();
  const columns = page.locator('.bible-slide-beside').first().locator('.bible-version');
  await expect(columns).toHaveCount(2);
  await expect(columns.nth(0)).toContainText('de psalm 1.');
  await expect(columns.nth(0)).toContainText('Psalm 51,3–4');
  await expect(columns.nth(1)).toContainText('en psalm 1.');
  await expect(columns.nth(1)).toContainText('Psalm 51:1–2');
});

test('a title is a slide of its own and a heading stands above the text', async ({ page }) => {
  await openPicker(page);
  await page.locator('#bible-reference').fill('Joh 3,16');
  await page.locator('.bible-title-field').fill('Sermon');
  await page.locator('.bible-heading-field').fill('Love');
  await page.locator('#bible-add').click();
  // The next passage has its own.
  await expect(page.locator('.bible-title-field')).toHaveValue('');

  await page.locator('#selected-items-list > .selected-item').click();
  await expect(page.locator('.presentation', { hasText: 'Sermon' }).first()).toBeVisible();
  const heading = page.locator('.bible-heading-field').last();
  await expect(heading).toHaveValue('Love');
  await page.locator('.bible-title-field').last().fill('');
  await expect(page.locator('.bible-slide .bible-heading').first()).toHaveText('Love');
  await heading.fill('Grace');
  await expect(page.locator('.bible-slide .bible-heading').first()).toHaveText('Grace');
});

test('what is no passage is said to be none', async ({ page }) => {
  await openPicker(page);
  const field = page.locator('#bible-reference');
  await field.fill('nowhere 3');
  await expect(field).toHaveAttribute('aria-invalid', 'true');
  await field.fill('Joh 3,16');
  await expect(field).not.toHaveAttribute('aria-invalid', 'true');
});

test('a chapter is read, and the size of its text is kept', async ({ page }) => {
  await openPicker(page);
  await page.locator('#view-mode-toggle').click();
  await page.locator('.selection_item', { hasText: 'ONE' }).click();
  await page.locator('#bible-reader-book').selectOption('43');
  await expect(page.locator('.bible-page')).toContainText('de john 16.');

  await page.locator('.bible-reader-tools .note-size-control button').last().click();
  await expect(page.locator('.bible-page')).not.toHaveAttribute('style', /100%/);
  const larger = await page.locator('.bible-page').getAttribute('style');
  await page.reload();
  await expect(page.locator('.bible-page')).toHaveAttribute('style', larger);
});

test('translations compared are all named and chosen, until one is clicked', async ({ page }) => {
  await openPicker(page);
  await page.locator('#view-mode-toggle').click();
  await page.locator('.selection_item', { hasText: 'ONE' }).click();
  await page.locator('#bible-reader-book').selectOption('43');
  await page.locator('.bible-beside summary').click();
  await page.locator('.bible-beside input').first().check();
  await page.locator('.bible-beside summary').click();

  const header = page.locator('.bible-page > header');
  // The translations here have no other chapter of John, so it is cited as
  // the whole book — in the language of each.
  await expect(header.locator('h2')).toHaveText('Johannes / John');
  await expect(header.locator('h2 span[lang="en"]')).toHaveText('John');
  await expect(header.locator('.bible-page-translation')).toContainText('Bible ONE');
  await expect(header.locator('.bible-page-translation')).toContainText('Bible TWO');
  await expect(page.locator('.selection_item-active')).toHaveCount(2);

  await page.locator('.selection_item', { hasText: 'TWO' }).click();
  await expect(page.locator('.selection_item-active')).toHaveCount(1);
  await expect(header.locator('h2')).toHaveText('John');
  await expect(header.locator('.bible-page-translation')).toHaveText('Bible TWO');
});
