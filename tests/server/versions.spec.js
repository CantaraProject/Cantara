// The versions the server keeps, and what the editor does when two people
// change the same song.

import { test, expect } from '@playwright/test';
import { libraryWith, logIn } from './server.js';

const NAME = 'Lied mit Geschichte';
const FILE = `${NAME}.song`;
const song = (...lines) => `#title: ${NAME}\n\n${lines.join('\n')}\n`;

const open = async (page) => {
  await page.locator('.selection_item', { hasText: NAME }).click();
  await expect(page.locator('.detail-header')).toContainText(NAME);
};
const edit = async (page, from, to) => {
  await page.getByRole('button', { name: 'Edit', exact: true }).click();
  const editor = page.locator('.detail-editor-textarea');
  await expect(editor).toHaveValue(new RegExp(from));
  await editor.fill((await editor.inputValue()).replace(from, to));
  return editor;
};

// The libraries are shared by these tests, and an entry of the same name in the
// other would be one too many.
test.beforeEach(() => libraryWith('Zweite Geschichte', {}));

test('an earlier version is looked at, compared and brought back', async ({ page }) => {
  const server = await libraryWith('Geschichte', { [FILE]: song('Eins', 'Zwei') });
  await server.change(FILE, (await server.textOf(FILE)).replace('Zwei', 'Drei'));
  await logIn(page);
  await open(page);

  await page.getByRole('button', { name: 'Versions' }).click();
  const versions = page.locator('.history-versions li');
  await expect(versions).toHaveCount(2);
  await expect(versions.first()).toContainText('current version');
  await expect(versions.first().getByRole('button')).toHaveCount(0);

  await versions.nth(1).getByRole('button', { name: 'Compare' }).click();
  await expect(page.locator('.compare-left')).toHaveText('Zwei');
  await expect(page.locator('.compare-right')).toHaveText('Drei');
  await page.locator('.compare-dialog').getByRole('button', { name: 'Close' }).click();

  await versions.nth(1).getByRole('button', { name: 'Restore' }).click();
  await page.getByRole('alertdialog').getByRole('button', { name: 'Yes' }).click();
  await expect.poll(() => server.textOf(FILE)).toContain('Zwei');
  await expect(page.locator('.detail-pane')).toContainText('Zwei');
  expect(await server.versionsOf(FILE)).toHaveLength(3);
});

test('a conflict is settled line by line', async ({ page }) => {
  const server = await libraryWith('Geschichte', { [FILE]: song('Eins', 'Zwei', 'Drei', 'Vier', 'Fuenf') });
  await logIn(page);
  await open(page);
  const editor = await edit(page, 'Eins', 'Eins von mir');
  // The change went in at a version that is not the newest any more.
  await server.change(FILE, (await server.textOf(FILE)).replace('Fuenf', 'Fuenf von dort').replace('Eins', 'Eins von dort'));
  await page.locator('.detail-editor-actions').getByRole('button', { name: 'Save', exact: true }).click();

  const conflict = page.locator('.detail-sync-conflict');
  await expect(conflict).toBeVisible({ timeout: 25000 });
  await conflict.getByRole('button', { name: 'Compare' }).click();
  const dialog = page.locator('.compare-dialog');
  const differences = dialog.locator('.compare-difference');
  await expect(differences).toHaveCount(2);
  const accept = dialog.getByRole('button', { name: 'Use this text' });
  await differences.nth(0).getByRole('button', { name: 'Take left' }).click();
  await expect(accept, 'one question is still open').toBeDisabled();
  await differences.nth(1).getByRole('button', { name: 'Take right' }).click();
  await accept.click();

  await expect(dialog).toHaveCount(0);
  await expect(editor).toHaveValue(/Eins von mir[^]*Fuenf von dort/);
  await expect.poll(() => server.textOf(FILE), { timeout: 25000 }).toContain('Eins von mir');
  expect(await server.textOf(FILE)).toContain('Fuenf von dort');
  await expect(conflict).toHaveCount(0);
});

test('two entries of one name are brought together again', async ({ page }) => {
  const one = await libraryWith('Geschichte', { [FILE]: song('Eins', 'Zwei') });
  const other = await libraryWith('Zweite Geschichte', { [FILE]: song('Eins', 'Anders') });
  await logIn(page);
  const entries = page.locator('.selection_item', { hasText: NAME });
  await expect(entries).toHaveCount(2);
  await entries.first().click();

  await page.getByRole('button', { name: 'Bring together' }).click();
  await page.locator('.compare-difference').getByRole('button', { name: 'Take both' }).click();
  await page.getByRole('button', { name: 'Use this text' }).click();

  await expect(entries).toHaveCount(1);
  for (const server of [one, other]) {
    await expect.poll(() => server.textOf(FILE), { timeout: 25000 }).toContain('Anders');
    expect(await server.textOf(FILE)).toContain('Zwei');
  }
  await expect(entries).toHaveCount(1);
});

test('what is typed is not lost without asking', async ({ page }) => {
  const server = await libraryWith('Geschichte', { [FILE]: song('Eins', 'Zwei') });
  await libraryWith('Zweite Geschichte', { 'Etwas anderes.song': '#title: Etwas anderes\n\nText\n' });
  await logIn(page);
  await open(page);
  const editor = await edit(page, 'Eins', 'Eins, gerade getippt');
  await expect(page.getByText('Not saved yet')).toBeVisible();

  // Another song, and thinking better of it.
  const question = page.getByRole('alertdialog');
  await page.locator('.selection_item', { hasText: 'Etwas anderes' }).click();
  await question.getByRole('button', { name: 'Cancel' }).click();
  await expect(editor).toHaveValue(/gerade getippt/);

  await page.getByRole('button', { name: 'Done' }).click();
  await question.getByRole('button', { name: 'Yes' }).click();
  await expect(editor).toHaveCount(0);
  await expect(page.locator('.detail-pane')).not.toContainText('gerade getippt');
  expect(await server.textOf(FILE)).not.toContain('gerade getippt');

  // With nothing unsaved nobody asks.
  await page.locator('.selection_item', { hasText: 'Etwas anderes' }).click();
  await expect(page.locator('.detail-header')).toContainText('Etwas anderes');
});

test('what is typed outlives a change of the file underneath it', async ({ page }) => {
  const server = await libraryWith('Geschichte', { [FILE]: song('Eins', 'Zwei', 'Drei') });
  await server.change(FILE, (await server.textOf(FILE)).replace('Drei', 'Vier'));
  await logIn(page);
  await open(page);
  const editor = await edit(page, 'Eins', 'Eins, gerade getippt');

  // The quickest way to have the file change: bring back an earlier version.
  await page.getByRole('button', { name: 'Versions' }).click();
  await page.locator('.history-versions').getByRole('button', { name: 'Restore' }).click();
  await page.getByRole('alertdialog').getByRole('button', { name: 'Yes' }).click();

  const notice = page.locator('.detail-sync-conflict');
  await expect(notice).toContainText('changed somewhere else');
  await expect(editor).toHaveValue(/gerade getippt[^]*Vier/);
  await notice.getByRole('button', { name: 'Compare' }).click();
  const differences = page.locator('.compare-difference');
  await differences.nth(0).getByRole('button', { name: 'Take left' }).click();
  await differences.nth(1).getByRole('button', { name: 'Take right' }).click();
  await page.getByRole('button', { name: 'Use this text' }).click();
  await expect(editor).toHaveValue(/gerade getippt[^]*Drei/);
  await expect(notice).toHaveCount(0);
  await expect(page.getByText('Not saved yet')).toBeVisible();
});

test('text left behind by the back button is still there', async ({ page }) => {
  await libraryWith('Geschichte', { [FILE]: song('Eins', 'Zwei') });
  await logIn(page);
  await page.locator('#view-mode-toggle').click();
  await expect(page).not.toHaveURL(/detail/);
  await page.locator('#view-mode-toggle').click();
  await open(page);
  await edit(page, 'Eins', 'Eins, gerade getippt');

  await page.goBack();
  await expect(page).not.toHaveURL(/detail/);
  await page.goForward();
  await expect(page.locator('.detail-editor-textarea')).toHaveValue(/gerade getippt/);
});
