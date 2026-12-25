// What one song of the running order shows, chosen under "Specific".

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openSelection } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

const panel = (page) => page.locator('.song-options');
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

/// Opens the options of the only element in the running order. The preview
/// starts on the title; `turn` goes on to the next slide, where it stays
/// whatever is chosen.
async function openOptions(page) {
  await page.locator('.selected-item').click();
  await page.getByRole('button', { name: 'Specific' }).click();
  await expect(slide(page)).toBeVisible();
}

const turn = (page) => slide(page).click();

test('a verse that is unticked is not shown', async ({ page }) => {
  await openSelection(page);
  await page.locator('.selection_item', { hasText: 'Alas' }).first().click();
  await openOptions(page);

  const verses = panel(page).locator('.song-options-parts input');
  await expect(verses.first()).toBeChecked();
  const count = await verses.count();
  expect(count).toBeGreaterThan(1);
  // This song has nothing else to choose.
  await expect(panel(page).locator('.song-options-languages')).toHaveCount(0);
  await expect(panel(page).locator('select')).toHaveCount(0);
  await expect(panel(page)).toContainText('contains no notes');

  await turn(page);
  await expect(slide(page)).toContainText('Alas! and did my Savior bleed');
  await verses.first().uncheck();
  await expect(slide(page)).not.toContainText('Alas! and did my Savior bleed');

  // The last one stays.
  for (let index = 1; index < count - 1; index += 1) await verses.nth(index).uncheck();
  await expect(verses.last()).toBeChecked();
  await expect(verses.last()).toBeDisabled();

  await panel(page).getByRole('button', { name: 'Reset' }).click();
  for (let index = 0; index < count; index += 1) await expect(verses.nth(index)).toBeChecked();
  await expect(panel(page).getByRole('button', { name: 'Reset' })).toHaveCount(0);
});

test('languages, notes and chords are chosen for the song', async ({ page }) => {
  // The web build loads the engraver from a CDN; the test brings its own.
  await page.route('**/abcjs-basic-min.js', (route) =>
    route.fulfill({ path: 'node_modules/abcjs/dist/abcjs-basic-min.js' }));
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

  const content = panel(page).locator('select');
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
  await panel(page).locator('.song-options-parts input').first().uncheck();

  await page.getByRole('button', { name: 'General' }).click();
  await page.getByRole('button', { name: 'Open the team view' }).click();
  await expect(page).toHaveURL(/\/team-view/);
  await page.getByRole('button', { name: 'Text', exact: true }).click();
  const text = page.locator('.team-stage .detail-song-text');
  await expect(text).toContainText('Noch eine Zeile');
  await expect(text).not.toContainText('Eine Zeile');
  // The second language is not chosen for the slides either.
  await expect(text).not.toContainText('Yet another');

  await page.getByRole('button', { name: 'Close the team view' }).click();
  await expect(page.locator('.selected-item')).toBeVisible();
});
