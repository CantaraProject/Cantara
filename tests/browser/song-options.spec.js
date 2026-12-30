// What one song of the running order shows, chosen under "Specific".

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { middleOf, mouseDrag } from './gestures.js';
import { openSelection } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

const panel = (page) => page.locator('.song-options');
const rows = (page) => page.locator('#song-order-list > .song-order-row');
const labels = (page) => rows(page).locator('.song-options-part');
const press = (row, title) => row.getByTitle(title, { exact: true }).click();
const slide = (page) => page.locator('.presentation-preview');

/// Two verses in two languages with notes and chords, which no song of the
/// bundled library has.
const BILINGUAL = `version: 0.1
title: Zwei Sprachen
default_language: de
score:
  key: c major
  time: 4/4
parts:
- type: verse
  name: Strophe
  contents:
  - {type: voice, number: 1, content: "c4 d e f"}
  - {type: chords, number: 1, content: "c1"}
  - {type: lyrics, number: 1, language: de, content: "Ei -- ne Zei -- le"}
  - {type: lyrics, number: 1, language: en, content: "One lit -- tle line"}
  - {type: lyrics, number: 2, language: de, content: "Noch ei -- ne Zeile"}
  - {type: lyrics, number: 2, language: en, content: "Yet a -- no -- ther"}
`;

async function drop(page, name, content) {
  await page.evaluate(
    ({ name, content }) => {
      const target = document.querySelector('#selected-drop-zone');
      const transfer = new DataTransfer();
      transfer.items.add(new File([content], name));
      for (const type of ['dragover', 'drop']) {
        target.dispatchEvent(
          new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: transfer }),
        );
      }
    },
    { name, content },
  );
}

/// A refrain that comes back, and a short order beside the usual one.
const WITH_ORDERS = `version: 0.1
title: Mit Refrain
default_language: de
orders:
- verse-refrain-verse
- {name: Kurz, parts: [verse.1, refrain.1]}
parts:
- type: verse
  contents:
  - {type: lyrics, number: 1, language: de, content: "Erste Strophe"}
  - {type: lyrics, number: 2, language: de, content: "Zweite Strophe"}
- type: refrain
  contents:
  - {type: lyrics, language: de, content: "Der Refrain"}
`;

/// Opens the options of the only element in the running order. The preview
/// starts on the title; `turn` goes on to the next slide, where it stays
/// whatever is chosen.
async function openOptions(page) {
  await page.locator('.selected-item').click();
  await page.getByRole('button', { name: 'Specific' }).click();
  await expect(slide(page)).toBeVisible();
}

const turn = (page) => slide(page).click();

test('a verse that is taken out is not shown', async ({ page }) => {
  await openSelection(page);
  await page.locator('.selection_item', { hasText: 'Alas' }).first().click();
  await openOptions(page);

  await expect(rows(page).first()).toContainText('Alas! and did my Savior bleed');
  const all = await labels(page).allTextContents();
  expect(all.length).toBeGreaterThan(1);
  // This song has nothing else to choose.
  await expect(panel(page).locator('.song-options-languages')).toHaveCount(0);
  await expect(panel(page).locator('select')).toHaveCount(0);
  await expect(panel(page)).toContainText('contains no notes');

  await turn(page);
  await expect(slide(page)).toContainText('Alas! and did my Savior bleed');
  await press(rows(page).first(), 'Delete');
  await expect(rows(page)).toHaveCount(all.length - 1);
  await expect(slide(page)).not.toContainText('Alas! and did my Savior bleed');

  // The last one stays.
  for (let left = all.length - 1; left > 1; left -= 1) {
    await press(rows(page).first(), 'Delete');
    await expect(rows(page)).toHaveCount(left - 1);
  }
  await expect(rows(page).getByTitle('Delete', { exact: true })).toHaveCount(0);

  await panel(page).getByRole('button', { name: 'Reset' }).click();
  await expect(labels(page)).toHaveText(all);
  await expect(panel(page).getByRole('button', { name: 'Reset' })).toHaveCount(0);
});

test('the parts are listed as they are sung and put in any order', async ({ page }) => {
  await openSelection(page);
  await drop(page, 'Mit Refrain.song.yml', WITH_ORDERS);
  await openOptions(page);

  const order = panel(page).locator('.song-options-order select');
  const usual = ['Verse 1', 'Refrain', 'Verse 2', 'Refrain'];
  await expect(labels(page)).toHaveText(usual);
  await expect(order.locator('option')).toHaveText(['Default order', 'Kurz']);

  // One of the orders of the song. What it leaves out can be put back.
  await order.selectOption('Kurz');
  await expect(labels(page)).toHaveText(['Verse 1', 'Refrain']);
  await panel(page).locator('.song-options-left-out button', { hasText: 'Verse 2' }).click();
  await expect(labels(page)).toHaveText(['Verse 1', 'Refrain', 'Verse 2']);
  await expect(panel(page).locator('.song-options-left-out')).toHaveCount(0);
  await expect(order.locator('option:checked')).toHaveText('Custom order');

  // The arrows, and a copy.
  await press(rows(page).nth(2), 'Move up');
  await expect(labels(page)).toHaveText(['Verse 1', 'Verse 2', 'Refrain']);
  await press(rows(page).nth(2), 'Duplicate');
  await expect(labels(page)).toHaveText(['Verse 1', 'Verse 2', 'Refrain', 'Refrain']);

  // Dragged with the mouse, to the very top.
  const top = await rows(page).first().boundingBox();
  await mouseDrag(page, await middleOf(rows(page).nth(1)), {
    x: top.x + top.width / 2,
    y: top.y + 2,
  });
  await expect(labels(page)).toHaveText(['Verse 2', 'Verse 1', 'Refrain', 'Refrain']);
  await turn(page);
  await expect(slide(page)).toContainText('Zweite Strophe');

  // And with the keyboard.
  await rows(page).first().focus();
  await page.keyboard.press('Alt+ArrowDown');
  await expect(labels(page)).toHaveText(['Verse 1', 'Verse 2', 'Refrain', 'Refrain']);
  await rows(page).nth(3).getByTitle('Delete', { exact: true }).focus();
  await page.keyboard.press('Enter');
  await expect(labels(page)).toHaveText(['Verse 1', 'Verse 2', 'Refrain']);

  await order.selectOption('Default order');
  await expect(labels(page)).toHaveText(usual);
  await expect(order.locator('option')).toHaveText(['Default order', 'Kurz']);
  await expect(panel(page).getByRole('button', { name: 'Reset' })).toHaveCount(0);
});

test('languages, notes and chords are chosen for the song', async ({ page }) => {
  await openSelection(page);
  await drop(page, 'Zwei Sprachen.song.yml', BILINGUAL);
  await openOptions(page);

  const languages = panel(page).locator('.song-options-languages');
  const german = languages.getByLabel('de', { exact: true });
  const english = languages.getByLabel('en', { exact: true });
  await expect(german).toBeChecked();
  await expect(german).toBeDisabled();
  await expect(english).not.toBeChecked();
  await expect(panel(page).locator('.song-options-line')).toHaveText([
    'Eine Zeile',
    'Noch eine Zeile',
  ]);

  await english.check();
  await turn(page);
  await expect(slide(page)).toContainText('Eine Zeile');
  await expect(slide(page)).toContainText('One little line');
  await german.uncheck();
  await expect(slide(page)).toContainText('One little line');
  await expect(slide(page)).not.toContainText('Eine Zeile');

  // The verses are recognised in the language that is shown.
  await expect(panel(page).locator('.song-options-line').first()).toHaveText('One little line');

  const content = panel(page).locator('.song-options-content select');
  const chords = slide(page).locator('svg text', { hasText: /^C$/ });
  await content.selectOption('notes');
  await expect(slide(page).locator('svg').first()).toBeVisible();
  await expect(chords).toHaveCount(0);
  await content.selectOption('notes_and_chords');
  await expect(chords.first()).toBeVisible();
  await content.selectOption('text');
  await expect(slide(page)).toContainText('One little line');
  await expect(slide(page).locator('svg')).toHaveCount(0);
});

test('the team view shows the verses that are chosen', async ({ page }) => {
  await openSelection(page);
  await drop(page, 'Zwei Sprachen.song.yml', BILINGUAL);
  await openOptions(page);
  await press(rows(page).first(), 'Delete');

  await page.getByRole('button', { name: 'General' }).click();
  await page.getByRole('button', { name: 'Open the team view' }).click();
  await expect(page).toHaveURL(/\/teamview/);
  await page.getByRole('button', { name: 'Text', exact: true }).click();
  const text = page.locator('.team-stage .detail-song-text');
  await expect(text).toContainText('Noch eine Zeile');
  await expect(text).not.toContainText('Eine Zeile');
  // The second language is not chosen for the slides either.
  await expect(text).not.toContainText('Yet another');

  await page.getByRole('button', { name: 'Close the team view' }).click();
  await expect(page.locator('.selected-item')).toBeVisible();
});
