// The chords of a song from SongBeamer, which has no notes.
//
// Where they stand is tested in the song library, and how they are drawn in
// `chords.spec.js`. Here it is that they are offered at all: everything that is
// about chords was once only there for songs with notes.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openLibrary, openSelection } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

const TITLE = 'Songbeamer with chords';

const chordLines = (place) => place.locator('.chord-line');
/// The chords of the first line.
const chords = (place) => chordLines(place).first().locator('[data-chord]')
  .evaluateAll((pieces) => pieces.map((piece) => piece.dataset.chord));

test('the detail view has them, also in another key', async ({ page }) => {
  await openLibrary(page);
  await page.locator('.selection_item', { hasText: TITLE }).last().click();
  const tabs = page.locator('.detail-tabs button');
  await expect(tabs).toHaveText(['Text', 'Text with chords']);
  const text = page.locator('.detail-song-text');
  // The records of the file are nothing to read.
  await expect(text).toContainText('Ignaz Franz');
  await expect(text).not.toContainText('songbeamer_chords');

  await tabs.getByText('Text with chords').click();
  await expect.poll(() => chords(text)).toEqual(['F', 'C/E', 'Dm7', 'Bb']);
  await page.getByRole('button', { name: 'Half a tone higher' }).click();
  await expect.poll(() => chords(text)).toEqual(['Gb', 'Db/F', 'Ebm7', 'Cb']);
});

test('a slide and the console can show them', async ({ page, context }) => {
  await openSelection(page);
  await page.locator('.selection_item', { hasText: TITLE }).first().click();
  await page.locator('.selected-item').click();
  await page.getByRole('button', { name: 'Specific' }).click();
  const content = page.locator('.song-options-content select');
  await expect(content.locator('option')).toHaveCount(3);
  await content.selectOption('text_and_chords');
  const slide = page.locator('.presentation-preview');
  await slide.click();
  await expect.poll(() => chords(slide)).toEqual(['F', 'C/E', 'Dm7', 'Bb']);

  await content.selectOption('text');
  const opened = context.waitForEvent('page');
  await page.getByRole('button', { name: 'Start presentation' }).click();
  await opened;
  await page.bringToFront();
  const buttons = page.locator('.presenter-view-toggle button');
  const button = page.getByRole('button', { name: 'Text with chords' });
  await expect(button).toBeVisible();
  await expect(buttons.filter({ hasText: /^Notes$/ })).toHaveCount(0);
  const words = page.locator('.presenter-text-panel');
  await expect(chordLines(words)).toHaveCount(0);
  await button.click();
  await expect.poll(() => chords(words)).toEqual(['F', 'C/E', 'Dm7', 'Bb']);
});
