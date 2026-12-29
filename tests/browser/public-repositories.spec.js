// Adding public song repositories, and finding their songs by the number they
// have in a hymnal.
//
// The two lists come from GitHub; here they come from the test, so that it
// does not depend on what they say today.

import { createRequire } from 'node:module';
import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { hits, openLibrary, search } from './library.js';

const JSZip = createRequire(createRequire(__filename).resolve('pptxgenjs'))('jszip');

test.use({ baseURL: WEB, locale: 'de-DE' });

const DIRECTORY =
  'https://raw.githubusercontent.com/CantaraProject/song-repository-directory/master';
const headers = { 'access-control-allow-origin': '*', 'access-control-allow-headers': '*' };

const entry = (number, language) => `- name: Sammlung ${number}
  languages: [${language}]
  description: Beschreibung ${number}
  url: https://github.com/church/songs-${number}
`;

/// Enough of them that the list has to scroll.
const REPOSITORIES = Array.from({ length: 60 }, (_, index) =>
  entry(index + 1, index === 41 ? 'cy' : 'de'),
).join('');

const HYMNARIES = `- key: de-test
  name: Testgesangbuch
  abbreviations: [TGB]
  description: Nur zum Testen
  year: 1999
`;

const SONG = `version: 0.1
title: Ein neues Lied
tags:
  author: Jemand
  reference.de-test: "258"
parts:
- type: stanza
  contents:
  - type: lyrics
    content: |
      Eine Zeile
`;

/// Answers for GitHub, for as long as `network.online` says so.
async function answerForGitHub(page, network = { online: true }) {
  const archive = await new JSZip()
    .file('wrapper-4f2ab9c/Ein neues Lied.song.yml', SONG)
    .generateAsync({ type: 'nodebuffer' });
  const answer = (body, contentType) => (route) =>
    network.online
      ? route.fulfill({ body, contentType, headers })
      : route.abort('internetdisconnected');
  await page.route(`${DIRECTORY}/repositories.yml`, answer(REPOSITORIES, 'text/plain'));
  await page.route(`${DIRECTORY}/hymnaries.yml`, answer(HYMNARIES, 'text/plain'));
  await page.route('https://api.github.com/repos/church/**', answer(archive, 'application/zip'));
}

const dialog = (page) => page.getByRole('dialog', { name: 'Öffentliche Liederverzeichnisse' });
const choices = (page) => dialog(page).locator('.public-repository');
const addButton = (page) =>
  page.getByRole('button', { name: 'Öffentliche Verzeichnisse hinzufügen' });

async function openSettings(page) {
  await page.goto('/Cantara/settings');
  await expect(addButton(page)).toBeVisible();
}

test('the button is to the left of the one for GitHub', async ({ page }) => {
  await answerForGitHub(page);
  await openSettings(page);
  const publicButton = await addButton(page).boundingBox();
  const github = await page
    .getByRole('button', { name: 'GitHub-Repository hinzufügen' })
    .boundingBox();
  expect(publicButton.x + publicButton.width).toBeLessThanOrEqual(github.x);
  expect(Math.abs(publicButton.y - github.y)).toBeLessThan(2);
  // No label is cut off.
  const cut = await page
    .locator('.repository-actions > button')
    .evaluateAll((all) => all.filter((it) => it.scrollHeight > it.clientHeight + 1).length);
  expect(cut).toBe(0);
});

test('a long list is searched, narrowed by language, and chosen from', async ({ page }) => {
  await answerForGitHub(page);
  await openSettings(page);
  await addButton(page).click();
  await expect(choices(page)).toHaveCount(60);

  // The list scrolls; the buttons below it stay in the window.
  const list = dialog(page).locator('.public-repositories-list');
  expect(await list.evaluate((it) => it.scrollHeight > it.clientHeight)).toBe(true);
  await expect(dialog(page).getByRole('button', { name: 'Abbrechen' })).toBeInViewport();
  const add = dialog(page).getByRole('button', { name: 'Ausgewählte hinzufügen' });
  await expect(add).toBeDisabled();

  const field = dialog(page).getByRole('searchbox');
  await expect(field).toBeFocused();
  await field.pressSequentially('walisisch');
  await expect(choices(page)).toHaveCount(1);
  await expect(choices(page)).toContainText('Sammlung 42');
  await expect(choices(page)).toContainText('Beschreibung 42');
  await expect(choices(page)).toContainText('Walisisch');
  await choices(page).click();

  await field.fill('');
  await dialog(page).getByLabel('Sprache', { exact: true }).selectOption('de');
  await expect(choices(page)).toHaveCount(59);
  await field.fill('Beschreibung 17');
  await choices(page).click();

  // What was chosen in the first search still is.
  await expect(dialog(page).getByRole('status')).toContainText('2 ausgewählt');
  await add.click();
  await expect(dialog(page)).toHaveCount(0);
  for (const number of [17, 42]) {
    await expect(page.locator('.listed-article', { hasText: `Sammlung ${number}` })).toContainText(
      `church/songs-${number}`,
    );
  }

  await addButton(page).click();
  const there = choices(page).filter({ hasText: 'Bereits hinzugefügt' });
  await expect(there).toHaveCount(2);
  await expect(there.first().getByRole('checkbox')).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(dialog(page)).toHaveCount(0);
});

test('the wizard offers them after the folder', async ({ page }) => {
  await answerForGitHub(page);
  await page.goto('/Cantara/wizard');
  const next = page.getByRole('button', { name: 'Weiter' });
  await next.click();
  await page.getByRole('button', { name: 'Ordner auswählen' }).click();
  await next.click();
  await expect(page.locator('.wizard-step')).toContainText(
    'Es besteht zusätzlich die Möglichkeit, öffentliche Liederverzeichnisse mit gemeinfreien ' +
      'Liedern und Werken hinzuzufügen und diese in Cantara zu verwenden.',
  );
  await expect(page.locator('.wizard-step')).not.toContainText('Hinzugefügt');
  await addButton(page).click();
  await choices(page).first().click();
  await dialog(page).getByRole('button', { name: 'Ausgewählte hinzufügen' }).click();
  await expect(page.locator('.wizard-step')).toContainText('Hinzugefügt: Sammlung 1');
  await next.click();
  await expect(page.locator('.wizard-step')).toContainText('Einrichtung ist nun abgeschlossen');
});

test('a song is found by its number in a hymnal, also without a network', async ({ page }) => {
  const network = { online: true };
  await answerForGitHub(page, network);
  await openSettings(page);
  await addButton(page).click();
  await choices(page).first().click();
  await dialog(page).getByRole('button', { name: 'Ausgewählte hinzufügen' }).click();
  await expect(page.locator('.listed-article', { hasText: 'Sammlung 1' })).toContainText('1 ');

  for (const online of [true, false]) {
    network.online = online;
    await openLibrary(page);
    await expect(page.locator('.selection_item', { hasText: 'Ein neues Lied' })).toHaveCount(1);
    await search(page, 'TGB 258');
    await expect(hits(page).first()).toContainText('Ein neues Lied');
    await expect(hits(page).first().locator('.hymnal-badge')).toHaveText('TGB 258');
    await page.keyboard.press('Enter');
    const hymnals = page.locator('.detail-song-hymnals');
    await expect(hymnals).toContainText('TGB');
    await expect(hymnals).toContainText('258');
    await expect(hymnals).toContainText('Testgesangbuch (1999)');
    await expect(page.locator('.detail-song-tags')).not.toContainText('reference');
  }
});
