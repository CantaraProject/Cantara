// Files put onto the server from the detail view.

import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { libraryWith, logIn } from './server.js';

test.use({ locale: 'en-US' });

const picture = readFileSync('testfiles/Banner.png');
const dialog = (page) => page.locator('.new-element-modal');

async function addFiles(page, library, files) {
  await page.locator('#new-element').click();
  await dialog(page).getByLabel(/Existing files/).check();
  await expect(dialog(page).getByRole('button', { name: 'Add', exact: true })).toBeDisabled();
  await dialog(page).locator('option', { hasText: library }).waitFor({ state: 'attached' });
  const label = await dialog(page).locator('option', { hasText: library }).textContent();
  await dialog(page).locator('select').selectOption({ label });
  await dialog(page).locator('#new-element-files').setInputFiles(files);
  await dialog(page).getByRole('button', { name: 'Add', exact: true }).click();
}

test('several files of different kinds are added, and none is replaced', async ({ page }) => {
  const there = '#title: Schon da\n\nWorte\n';
  const target = await libraryWith('Hochladen', { 'Schon da.song': there });
  await logIn(page);
  await expect(page.locator('.selection_item').first()).toBeVisible();

  await addFiles(page, 'Hochladen', [
    { name: 'Hochgeladen.png', mimeType: 'image/png', buffer: picture },
    { name: 'Schon da.song', mimeType: 'text/plain', buffer: Buffer.from('#title: Schon da\n\nAndere Worte\n') },
  ]);
  await expect(dialog(page)).toHaveCount(0);

  expect(await target.entryOf('Hochgeladen.png')).toBeTruthy();
  expect(await target.textOf('Schon da.song')).toContain('\nWorte');
  expect(await target.textOf('Schon da (2).song')).toContain('Andere Worte');
  // And it is in the list without anything being reloaded.
  await expect(page.locator('.selection_item', { hasText: 'Schon da' })).toHaveCount(2);
});

test('a file Cantara cannot show is named, and the dialog stays', async ({ page }) => {
  await libraryWith('Hochladen', {});
  await logIn(page);
  await addFiles(page, 'Hochladen', [
    { name: 'Tabelle.xlsx', mimeType: 'application/octet-stream', buffer: Buffer.from('x') },
  ]);
  await expect(dialog(page).getByRole('alert')).toContainText('Tabelle.xlsx');
});

test('an open element is uploaded into another library', async ({ page }) => {
  const from = await libraryWith('Quelle', { 'Reisendes Lied.song': '#title: Reisendes Lied\n\nUnterwegs\n' });
  const to = await libraryWith('Hochladen', {});
  await logIn(page);
  await page.locator('.selection_item', { hasText: 'Reisendes Lied' }).click();

  const picker = page.locator('.repository-picker');
  await picker.locator('summary').click();
  const option = picker.locator('option', { hasText: 'Hochladen' });
  await option.waitFor({ state: 'attached' });
  // Where it is already is not on offer.
  await expect(picker.locator('option', { hasText: 'Quelle' })).toHaveCount(0);
  await picker.locator('select').selectOption({ label: await option.textContent() });
  await picker.getByRole('button', { name: 'Upload' }).click();
  await expect(picker.getByRole('status')).toContainText('Uploaded to Hochladen');
  expect(await to.textOf('Reisendes Lied.song')).toContain('Unterwegs');
  expect(await from.entryOf('Reisendes Lied.song')).toBeTruthy();
});
