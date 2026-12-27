// The songs of the library as they are looked up and sung from: what the list
// says about them, how they are read, and files that come from elsewhere.

import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openLibrary, openSelection } from './library.js';

const JSZip = createRequire(createRequire(__filename).resolve('pptxgenjs'))('jszip');

test.use({ baseURL: WEB, locale: 'en-US' });

const entries = (page, text) => page.locator('.selection_item', { hasText: text });
const text = (page) => page.locator('.detail-song-text');

/// Opens the library with a repository that has `files`, by their names.
async function openWith(page, files) {
  const zip = new JSZip();
  for (const [name, content] of Object.entries(files)) zip.file(`songs/${name}`, content);
  const body = await zip.generateAsync({ type: 'nodebuffer' });
  const address = 'https://songs.example/more.zip';
  await page.route(address, (route) => route.fulfill({
    body,
    contentType: 'application/zip',
    headers: { 'access-control-allow-origin': '*', 'access-control-allow-headers': '*' },
  }));
  await openLibrary(page);
  await page.waitForFunction(() => localStorage.getItem('cantara-settings') !== null);
  await page.evaluate((RemoteZip) => {
    const settings = JSON.parse(localStorage.getItem('cantara-settings'));
    settings.repositories.push({
      name: 'More', removable: true, writing_permissions: false, repository_type: { RemoteZip },
    });
    localStorage.setItem('cantara-settings', JSON.stringify(settings));
  }, address);
  await page.reload();
}

const CLASSIC = '#title: Lobgesang\n\nLobe den Herren\n';
const yml = (title, line) => `version: 0.1
title: ${title}
parts:
  - type: stanza
    number: 1
    contents:
      - type: lyrics
        content: |
          ${line}
`;

test('a song that is there in both formats is one entry, unless they differ', async ({ page }) => {
  await openWith(page, {
    'Lobgesang.song': CLASSIC,
    'Lobgesang.song.yml': yml('Lobgesang', 'Lo -- be den Her -- ren'),
    'Danklied.song': '#title: Danklied\n\nDanket dem Herrn\n',
    'Danklied.song.yml': yml('Danklied', 'Danket dem Herren'),
  });
  await expect(entries(page, 'Lobgesang')).toHaveCount(1);
  await expect(entries(page, 'Danklied')).toHaveCount(2);

  // The newer one is what is opened, and it is read without its hyphens.
  await entries(page, 'Lobgesang').click();
  await expect(text(page).locator('pre')).toHaveText('Lobe den Herren');
});

test('no page shows a LilyPond command', async ({ page }) => {
  await openWith(page, {
    'Darum.song.yml': yml('Darum', '\\set ignoreMelismata = ##t Da -- \\unset ignoreMelismata rum sin -- gen'),
  });
  await entries(page, 'Darum').click();
  await expect(text(page).locator('pre')).toHaveText('Darum singen');
});

test('a song with notes is marked, is read in whole words, and can be made larger', async ({ page }) => {
  await openLibrary(page);
  await expect(entries(page, 'Alas').getByRole('img', { name: 'With notes' })).toHaveCount(0);
  const song = entries(page, 'Amazing Grace').filter({ has: page.getByRole('img', { name: 'With notes' }) });
  await expect(song).toHaveCount(1);
  await song.click();

  const stanza = text(page).locator('pre').first();
  await expect(stanza).toBeVisible();
  await expect(text(page)).not.toContainText('--');

  const size = () => stanza.evaluate((element) => parseFloat(getComputedStyle(element).fontSize));
  const before = await size();
  const control = page.getByRole('group', { name: 'Text size' });
  await control.getByRole('button', { name: 'Larger text' }).click();
  await expect.poll(size).toBeGreaterThan(before);
  await page.reload();
  await expect.poll(size).toBeGreaterThan(before);
  await control.getByRole('button', { name: 'Normal size' }).click();
  await expect.poll(size).toBe(before);
});

test('a part of a song is closer to its heading than to the next one', async ({ page }) => {
  await openLibrary(page);
  await entries(page, 'Amazing Grace').first().click();
  await expect(page.locator('.detail-song-part').nth(1)).toBeVisible();
  const [within, between] = await page.evaluate(() => {
    const [first, second] = document.querySelectorAll('.detail-song-part');
    const box = (element) => element.getBoundingClientRect();
    const label = first.querySelector('.detail-song-part-label');
    const words = first.querySelector('pre');
    return [
      box(first.querySelector('.detail-song-language-code')).top - box(label).bottom,
      box(second.querySelector('.detail-song-part-label')).top - box(words).bottom,
    ];
  });
  expect(within).toBeLessThan(8);
  expect(between).toBeGreaterThan(within);
  expect(between).toBeLessThan(28);
});

test('Ctrl+F goes to the search field from anywhere', async ({ page }) => {
  for (const open of [openLibrary, openSelection]) {
    const field = await open(page);
    await field.fill('grace');
    await page.locator('.selection_item').first().focus();
    await page.keyboard.press('Control+f');
    await expect(field).toBeFocused();
    // What was there before is replaced by what is typed next.
    await page.keyboard.type('alas');
    await expect(field).toHaveValue('alas');
  }
});

test('songs and pictures can be imported into the selection', async ({ page }) => {
  await openSelection(page);
  await page.locator('#import').click();
  await page.locator('.import-modal input[type="file"]').setInputFiles([
    { name: 'Von woanders.song', mimeType: 'text/plain', buffer: Buffer.from('#title: Von woanders\n\nEine Zeile\n') },
    { name: 'Bild.png', mimeType: 'image/png', buffer: readFileSync('testfiles/Banner.png') },
  ]);
  await expect(page.locator('.import-summary li')).toHaveText(['Von woanders.song', 'Bild.png']);
  await page.locator('#import-elements').click();
  await expect(page.locator('.import-modal')).toHaveCount(0);
  const order = page.locator('.swipe-panel').nth(1);
  await expect(order).toContainText('Von woanders');
  await expect(order).toContainText('Bild');
});
