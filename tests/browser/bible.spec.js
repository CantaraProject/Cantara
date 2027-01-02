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
  await field.fill('joh3');
  await expect(field).not.toHaveAttribute('aria-invalid', 'true');
  await field.fill('JOH 3,17');
  await page.locator('#bible-add').click();
  await expect(page.locator('#selected-items-list > .selected-item')).toContainText('Johannes 3,17');
});

test('square brackets are left out of the text where that is chosen', async ({ page }) => {
  await page.goto('/Cantara/settings');
  const verses = [{ book_num: 43, chapter: 3, verse: 16, text: 'Also [hat] Gott' }];
  await page.locator('#bible-file').setInputFiles({
    name: 'THREE.bible.json',
    mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify({ translation: { id: 'THREE', language: 'de' }, verses })),
  });
  await expect(page.locator('.bible-modules li')).toHaveCount(1);
  await openSelection(page);
  await page.locator('.selection-sidebar-item').last().click();
  const preview = page.locator('.bible-picker .bible-text');
  await expect(preview).toContainText('Also [hat] Gott');
  const box = page.locator('.bible-display label', { hasText: /square brackets|Eckige Klammern/ }).locator('input');
  await box.check();
  await expect(preview).toContainText('Also hat Gott');

  await page.locator('#bible-add').click();
  await page.locator('#selected-items-list > .selected-item').click();
  const slide = page.locator('.bible-slide').first();
  await expect(slide).toContainText('Also hat Gott');
  // And back, in the running order.
  await box.last().uncheck();
  await expect(slide).toContainText('Also [hat] Gott');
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

  // On a narrow screen the columns are ragged. Below each other the
  // translations have the whole width, and are justified as one alone is.
  await page.setViewportSize({ width: 600, height: 800 });
  const verse = page.locator('.bible-parallel p').first();
  await expect(verse).toHaveCSS('text-align', 'start');
  await page.locator('.bible-reader-tools > select').last().selectOption('stacked');
  await expect(verse).toHaveCSS('text-align', 'justify');
  await page.setViewportSize({ width: 1280, height: 720 });

  // The one that is open, with the other button: it is alone again.
  await page.locator('.selection_item', { hasText: 'ONE' }).click({ button: 'right' });
  await expect(page.locator('.selection_item-active')).toHaveCount(1);
  await expect(header.locator('.bible-page-translation')).toHaveText('Bible ONE');

  await page.locator('.selection_item', { hasText: 'TWO' }).click();
  await expect(page.locator('.selection_item-active')).toHaveCount(1);
  await expect(header.locator('h2')).toHaveText('John');
  await expect(header.locator('.bible-page-translation')).toHaveText('Bible TWO');
});

test('a translation without the chapter is not in its heading', async ({ page }) => {
  await openPicker(page);
  await page.goto('/Cantara/settings');
  const gospel = translation('NEW', 'en', 0);
  const content = JSON.parse(gospel.buffer.toString());
  content.verses = content.verses.filter((verse) => verse.book_num === 43);
  await page.locator('#bible-file').setInputFiles([{ ...gospel, buffer: Buffer.from(JSON.stringify(content)) }]);
  await expect(page.locator('.bible-modules li')).toHaveCount(3);
  await openSelection(page);
  await page.locator('.selection-sidebar-item').last().click();
  await page.locator('#view-mode-toggle').click();
  await page.locator('.selection_item', { hasText: 'ONE' }).click();
  await page.locator('.bible-beside summary').click();
  await page.locator('.bible-beside label', { hasText: 'NEW' }).locator('input').check();
  await page.locator('.bible-beside summary').click();

  const names = page.locator('.bible-page-translation');
  await page.locator('#bible-reader-book').selectOption('43');
  await expect(names).toContainText('Bible NEW');
  await page.locator('#bible-reader-book').selectOption('19');
  await expect(names).toHaveText('Bible ONE');
});

test('the first of two translations is unticked, and nothing breaks', async ({ page }) => {
  const failures = [];
  page.on('pageerror', (error) => failures.push(error.message));
  page.on('console', (message) => {
    if (message.text().includes('panicked')) failures.push(message.text());
  });

  await openPicker(page);
  const ticks = page.locator('.bible-translations input');
  await ticks.nth(1).check();
  await page.locator('#bible-reference').fill('Joh 3,1-4');
  const preview = page.locator('.bible-text').first();
  await expect(preview).toContainText('de john 4.');
  await expect(preview).toContainText('en john 4.');

  await ticks.nth(0).uncheck();
  await expect(preview).not.toContainText('de john');
  await expect(preview).toContainText('en john 4.');
  await ticks.nth(0).check();
  await expect(preview).toContainText('de john 4.');
  await ticks.nth(1).uncheck();
  await expect(preview).not.toContainText('en john');
  expect(failures).toEqual([]);
});

for (const language of ['en', 'fa', 'ar']) {
  test(`the list of translations to compare is not cut off (${language})`, async ({ page }) => {
    await openPicker(page);
    await page.goto('/Cantara/settings');
    await page.locator('#settings-language').selectOption(language);
    await openSelection(page);
    await page.locator('.selection-sidebar-item').last().click();
    await page.locator('#view-mode-toggle').click();
    await page.locator('.selection_item', { hasText: 'ONE' }).click();
    await page.locator('.bible-beside summary').click();

    // As long as the names of real translations are.
    const list = page.locator('.bible-beside ul');
    await list.locator('label').first().evaluate((label) => {
      label.append(' with a name that is rather long');
    });
    const inside = await list.evaluate((element) => {
      const box = element.getBoundingClientRect();
      for (let pane = element.parentElement; pane; pane = pane.parentElement) {
        if (getComputedStyle(pane).overflowX === 'visible') continue;
        const edge = pane.getBoundingClientRect();
        if (box.left < edge.left || box.right > edge.right) return false;
      }
      return box.left >= 0 && box.right <= innerWidth;
    });
    expect(inside).toBe(true);
  });
}
