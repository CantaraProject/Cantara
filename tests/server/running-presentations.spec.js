// Presentations that run on somebody else's computer: joined from the running
// order they belong to, found by their address, and what permissions decide.
// See `docs/specs/0014-remote-presentations.md`.

import { test, expect, request as playwrightRequest } from '@playwright/test';
import { SERVER, adminApi, logIn, seedLibrary } from './server.js';

const PASSWORD = 'a long enough password';
const song = 'Amazing Grace';

/// Somebody else in the organisation, in a browser of their own, who may read
/// what `shared` names by its kind.
async function member(browser, name, shared) {
  const admin = await adminApi();
  const tenant = (await (await admin.get('/api/v1/me')).json()).tenants[0].tenant.uuid;
  const email = `${name.toLowerCase()}-${Date.now()}@example.org`;
  const invited = await admin.post(`/api/v1/tenants/${tenant}/invitations`, { data: { email } });
  expect(invited.ok(), await invited.text()).toBeTruthy();
  const invitation = (await invited.json()).link.split('/').pop();
  const api = await playwrightRequest.newContext({ baseURL: SERVER });
  const made = await api.post('/api/v1/auth/register', {
    data: { email, password: PASSWORD, display_name: name, invitation },
  });
  expect(made.ok(), await made.text()).toBeTruthy();
  const { user } = await (await api.get('/api/v1/me')).json();
  for (const [kind, uuid] of Object.entries(shared)) {
    const granted = await admin.post(`/api/v1/tenants/${tenant}/grants/${kind}/${uuid}`, {
      data: { grantee: { type: 'user', uuid: user.uuid }, role: 'read' },
    });
    expect(granted.ok(), await granted.text()).toBeTruthy();
  }
  const context = await browser.newContext({ storageState: await api.storageState(), locale: 'en-US' });
  return { context, page: await context.newPage() };
}

/// Opens the running order `name` from the server.
async function openOrder(page, name) {
  await page.goto('/');
  await expect(page.getByText(song).first()).toBeVisible({ timeout: 30000 });
  await page.locator('footer button').filter({ hasText: 'Server' }).click();
  const dialog = page.locator('.server-selections-modal');
  await dialog.getByRole('searchbox').fill(name);
  await expect(dialog.locator('tr')).toHaveCount(1);
  return dialog;
}

test('who opens a running order joins the presentation of it', async ({ page, browser }) => {
  const { api, tenant, library } = await seedLibrary();
  const orders = `/api/v1/tenants/${tenant}/selections`;
  const name = `Epiphany ${Date.now()}`;

  // Somebody puts the running order together, saves it and shares it.
  await logIn(page, '/');
  await expect(page.getByText(song).first()).toBeVisible();
  await page.locator('.selection_item').filter({ hasText: song }).last().click();
  await page.locator('footer button').filter({ hasText: 'Server' }).click();
  const saving = page.locator('.server-selections-modal');
  await saving.getByRole('button', { name: /^Save this running order/ }).click();
  await page.locator('dialog[open] input').fill(name);
  await page.locator('dialog[open] button').last().click();
  await expect(saving.getByText(name)).toBeVisible();
  await saving.getByRole('button', { name: 'Close' }).click();

  await page.getByRole('button', { name: 'General', exact: true }).click();
  const panel = page.locator('#other-devices');
  await expect(panel.locator('.share-order option:checked')).toContainText(name);
  await panel.locator('.share-permissions summary').click();
  const everybody = panel.locator('.session-permission').filter({ hasText: 'All members' });
  await everybody.locator('select').selectOption('watch');
  await panel.getByRole('switch').click();
  await expect(panel.locator('.stream-address').first()).toHaveText(/\/s\//);
  const mine = panel.locator('.share-address').filter({ hasText: 'For members' }).locator('.stream-address');
  const address = await mine.textContent();
  const opened = page.waitForEvent('popup');
  await page.getByRole('button', { name: 'Start Presentation' }).click();
  await opened;

  // Somebody else opens it: it is running, and may be watched.
  const [saved] = (await (await api.get(orders)).json()).filter((order) => order.name === name);
  const { context, page: other } = await member(browser, 'Maria', { library, selection: saved.uuid });
  const dialog = await openOrder(other, name);
  await expect(dialog.locator('.running-now')).toContainText('Being presented by');
  await dialog.getByRole('button', { name: 'Open', exact: true }).click();
  const bar = other.locator('.running-on-server');
  await expect(bar.locator('.running-now')).toBeVisible();
  await expect(bar.getByRole('button')).toHaveText(['Join']);
  const watching = context.waitForEvent('page');
  await bar.getByRole('button', { name: 'Join' }).click();
  const watcher = await watching;
  await expect(watcher.locator('.presentation').first()).toContainText('Amazing', { timeout: 30000 });

  // The one who shares it lets them control it, while it runs.
  await page.locator('#share-from-console').click();
  const sharing = page.getByRole('dialog');
  await sharing.locator('.share-permissions summary').click();
  await sharing.locator('.session-permission').filter({ hasText: 'All members' }).locator('select').selectOption('control');
  await sharing.getByRole('button', { name: 'Close' }).click();

  // Found by its address as well, with everything that is allowed now.
  await other.locator('#searchinput').fill(address);
  const hits = other.locator('.search-remote-title');
  await expect(hits).toHaveCount(3);
  await expect(hits.first()).toContainText('Presenter Console');
  const controlling = context.waitForEvent('page');
  await hits.first().click();
  const console_ = await controlling;
  const counter = console_.locator('.slide-counter').first();
  await expect(counter).toBeVisible({ timeout: 30000 });
  const before = await counter.textContent();
  await console_.locator('.presenter-controls').getByRole('button', { name: 'Next' }).first().click();
  await expect(counter).not.toHaveText(before);
  // On the screen of the one who presents, too.
  await expect(page.locator('.slide-counter').first()).toHaveText(await counter.textContent());

  await context.close();
  await api.delete(`${orders}/${saved.uuid}`);
});

test('an organisation decides what members may do by default', async ({ page }) => {
  await logIn(page, '/admin');
  const defaults = page.locator('#default-permissions');
  const everybody = defaults.locator('.session-permission').filter({ hasText: 'All members' }).locator('select');
  await expect(everybody).toBeVisible();
  const before = await everybody.inputValue();

  const saved = page.waitForResponse((answer) => answer.request().method() === 'PUT');
  await everybody.selectOption('control');
  expect((await saved).ok()).toBeTruthy();
  await page.reload();
  await expect(everybody).toHaveValue('control');

  // What a presentation that is about to be shared begins with.
  await page.goto('/');
  await page.locator('.selection_item').first().click();
  await page.getByRole('button', { name: 'General', exact: true }).click();
  const panel = page.locator('#other-devices');
  await panel.locator('.share-permissions summary').click();
  await expect(panel.locator('.session-permission select').first()).toHaveValue('control');

  await page.goto('/admin');
  const restored = page.waitForResponse((answer) => answer.request().method() === 'PUT');
  await everybody.selectOption(before);
  expect((await restored).ok()).toBeTruthy();
});

test('an address without a presentation says so', async ({ page }) => {
  await seedLibrary();
  await logIn(page, '/');
  await expect(page.getByText(song).first()).toBeVisible();
  await page.locator('#searchinput').fill(`${SERVER}/s/nothing-is-here`);
  await expect(page.locator('.search-remote-status')).toHaveText('No presentation is shared at this address.');
  // A search is one still.
  await page.locator('#searchinput').fill('amazing');
  await expect(page.locator('.search-remote-status')).toHaveCount(0);
  await expect(page.locator('.search-result').first()).toContainText(song);
});
