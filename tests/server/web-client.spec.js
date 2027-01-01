// The web build a server serves: its library is the server's, and a song
// edited in it goes back to the server.

import { test, expect } from '@playwright/test';
import { seedLibrary, logIn } from './server.js';

test.beforeAll(async () => {
  await seedLibrary();
});

test('somebody not logged in is sent to the login page', async ({ page }) => {
  await page.goto('/');
  await expect(page).toHaveURL(/\/login/);
  await expect(page.getByRole('button', { name: 'Log in' })).toBeVisible();
});

test('the library on the server is the song list', async ({ page }) => {
  await logIn(page, '/');
  await expect(page.locator('#export-selection')).toBeVisible();
  await expect(page.getByText('Alas, and Did My Savior Bleed').first()).toBeVisible();
  await expect(page.getByText('Weiß ich den Weg auch nicht').first()).toBeVisible();
});

test('a song carries the identity the server gave it', async ({ page }) => {
  await logIn(page);
  await page.getByText('Alas, and Did My Savior Bleed').first().click();
  // The address names the song by the uuid the server wrote into it.
  await expect(page).toHaveURL(/\/detail\/[0-9a-f]{8}-[0-9a-f]{4}-7/);
});

test('a song edited here becomes a new version on the server', async ({ page }) => {
  const { api, tenant, library } = await seedLibrary();
  const index = async () => (await (await api.get(`/api/v1/tenants/${tenant}/libraries/${library}/index`)).json()).entries;
  const before = (await index()).find((entry) => entry.file_name === 'Sei nicht stolz auf das, was du bist.song.yml');
  expect(before).toBeTruthy();

  await logIn(page);
  await page.getByText('Sei nicht stolz auf das, was du bist').first().click();
  await page.getByRole('button', { name: 'Edit', exact: true }).click();
  const editor = page.locator('.detail-editor-textarea');
  await expect(editor).toBeVisible();
  const text = await editor.inputValue();
  await editor.fill(`${text.trimEnd()}\n# edited in the browser ${Date.now()}\n`);
  await page.getByRole('button', { name: 'Save', exact: true }).click();

  // It goes up within one round of the queue (fifteen seconds at most).
  await expect
    .poll(async () => (await index()).find((entry) => entry.lineage === before.lineage).version, { timeout: 30000 })
    .not.toBe(before.version);
});

test('a tag and a part are taken out of a song again', async ({ page }) => {
  await logIn(page);
  const open = () => page.getByText('Sei nicht stolz auf das, was du bist').first().click();
  await open();
  const tags = page.locator('.detail-song-tags');
  const parts = page.locator('.detail-song-part');
  await expect(parts.first()).toBeVisible();
  const before = await parts.count();

  // Both put there first, so that the song ends as it was for other tests.
  const add = page.locator('.detail-add-row');
  await add.first().locator('input').first().fill('arranger');
  await add.first().locator('input').last().fill('Somebody');
  await add.first().getByRole('button').click();
  await expect(tags).toContainText('Somebody');
  await add.getByRole('button', { name: 'Bridge', exact: true }).click();
  const bridge = parts.filter({ has: page.locator('.detail-song-part-label', { hasText: 'Bridge' }) });
  await expect(bridge.first()).toBeVisible();

  // Nothing goes without a yes.
  const dialog = page.locator('.cantara-dialog');
  const tag = tags.locator('dt', { hasText: 'arranger' }).locator('xpath=following-sibling::dd[1]');
  await tag.getByRole('button', { name: 'Remove tag' }).click();
  await expect(dialog).toContainText('arranger');
  await dialog.getByRole('button').first().click();
  await expect(dialog).toHaveCount(0);
  await expect(tags).toContainText('Somebody');

  await tag.getByRole('button', { name: 'Remove tag' }).click();
  await dialog.getByRole('button').last().click();
  await expect(tags).not.toContainText('Somebody');

  // Found without a mouse over the part.
  const remove = bridge.first().getByRole('button', { name: 'Remove part' });
  await page.mouse.move(0, 0);
  await expect(remove).toHaveCSS('opacity', '1');
  await remove.click();
  await dialog.getByRole('button').last().click();
  await expect(bridge).toHaveCount(0);
  await expect(parts).toHaveCount(before);

  // And it was written, not only taken from the page.
  await page.reload();
  await expect(parts).toHaveCount(before);
  await expect(bridge).toHaveCount(0);
  await expect(tags).not.toContainText('Somebody');
});

/// From the detail view to the running order, with
/// one song in it.
async function openRunningOrder(page, song) {
  await logIn(page);
  await expect(page.getByText(song).first()).toBeVisible();
  await page.locator('#view-mode-toggle').click();
  await page.locator('.selection_item').filter({ hasText: song }).last().click();
  await expect(page.locator('.selected-item')).toHaveCount(1);
}

test('a presentation is shared from the browser and followed by others', async ({ page, browser }) => {
  await openRunningOrder(page, 'Amazing Grace');
  await page.getByRole('button', { name: 'General', exact: true }).click();
  const panel = page.locator('#other-devices');
  // Open from the start: it is the one way to share there is here.
  await expect(panel).toHaveAttribute('open');
  // A class filter lists hide on every page (AdGuard Social Media filter).
  await expect(panel).not.toHaveClass(/(^|\s)share-panel(\s|$)/);
  // A browser is no server for its local network.
  await expect(panel.locator('.share-card')).toHaveCount(1);

  await panel.getByRole('switch').click();
  const link = panel.locator('.stream-address').first();
  await expect(link).toHaveText(/\/s\//);
  const address = await link.textContent();

  const opened = page.waitForEvent('popup');
  await page.getByRole('button', { name: 'Start Presentation' }).click();
  await opened;

  // A viewer who is not logged in anywhere.
  const context = await browser.newContext();
  const viewer = await context.newPage();
  await viewer.goto(address);
  await expect(viewer.locator('.presentation').first()).toContainText('Amazing', { timeout: 30000 });
  await context.close();
});

test('a presentation that runs already is shared from its console', async ({ page, browser }) => {
  await openRunningOrder(page, 'Amazing Grace');
  const opened = page.waitForEvent('popup');
  await page.getByRole('button', { name: 'Start Presentation' }).click();
  await opened;

  await page.locator('#share-from-console').click();
  const dialog = page.getByRole('dialog');
  await dialog.locator('input[type=checkbox]:not([role=switch])').check();
  await dialog.getByRole('switch').click();
  const links = dialog.locator('.stream-address');
  await expect(links).toHaveCount(4);
  const [watch, , , control] = await links.allTextContents();
  await dialog.getByRole('button').last().click();
  await expect(dialog).toHaveCount(0);

  const context = await browser.newContext();
  const viewer = await context.newPage();
  await viewer.goto(watch);
  await expect(viewer.locator('.presentation').first()).toContainText('Amazing', { timeout: 30000 });
  // Whoever controls it through the link does not share it once more.
  const moderator = await context.newPage();
  await moderator.goto(control);
  await expect(moderator.locator('.presenter-controls')).toBeVisible({ timeout: 30000 });
  await expect(moderator.locator('#share-from-console')).toHaveCount(0);
  await context.close();
});

test('a running order on the server is found by its name', async ({ page }) => {
  const { api, tenant } = await seedLibrary();
  const base = `/api/v1/tenants/${tenant}/selections`;
  for (const old of await (await api.get(base)).json()) await api.delete(`${base}/${old.uuid}`);

  await openRunningOrder(page, 'Amazing Grace');
  await page.locator('footer button').filter({ hasText: 'Server' }).click();
  const dialog = page.locator('.server-selections-modal');
  await dialog.getByRole('button', { name: /^Save this running order/ }).click();
  await page.locator('dialog[open] input').fill('Advent 0');
  await page.locator('dialog[open] button').last().click();
  await expect(dialog.getByText('Advent 0')).toBeVisible();

  // Many more, as after a year of services.
  const [saved] = await (await api.get(base)).json();
  const { manifest } = await (await api.get(`${base}/${saved.uuid}`)).json();
  for (let number = 1; number <= 30; number += 1) {
    const made = await api.post(base, { data: { name: `Sunday ${number}`, date: '2026-01-04', note: '', manifest } });
    expect(made.ok(), await made.text()).toBeTruthy();
  }
  await dialog.getByRole('button', { name: 'Close' }).click();
  await page.locator('footer button').filter({ hasText: 'Server' }).click();
  await expect(dialog.locator('tr')).toHaveCount(31);

  // The list scrolls, and what is around it stays on the screen.
  const list = dialog.locator('.server-selection-list');
  expect(await list.evaluate((box) => box.scrollHeight > box.clientHeight)).toBe(true);
  await expect(dialog.getByRole('button', { name: 'Close' })).toBeInViewport({ ratio: 1 });

  await dialog.getByRole('searchbox').fill('sunday 17');
  await expect(dialog.locator('tr')).toHaveCount(1);
  await dialog.getByRole('searchbox').fill('Easter');
  await expect(dialog.locator('tr')).toHaveCount(0);
  await expect(dialog.getByText('No running order matches')).toBeVisible();
  await dialog.getByRole('searchbox').fill('advent');
  await dialog.getByRole('button', { name: 'Open', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator('.selected-item')).toHaveCount(1);
});
