// Administering the organisation from the web build, and the way in that an
// invitation is.

import { test, expect } from '@playwright/test';
import { adminApi, logIn } from './server.js';

test('an invitation lets a new person in', async ({ page, browser }) => {
  await logIn(page, '/admin');
  await expect(page.getByRole('heading', { name: 'Members' })).toBeVisible();

  const email = `singer-${Date.now()}@example.org`;
  await page.getByPlaceholder('E-mail address').fill(email);
  await page.getByRole('button', { name: 'Invite' }).click();
  const link = await page.locator('code', { hasText: '/invite/' }).textContent();
  expect(link).toContain('/invite/');

  // The invited person, in a browser of their own.
  const context = await browser.newContext();
  const invited = await context.newPage();
  await invited.goto(link);
  await invited.getByRole('link', { name: 'Create an account' }).click();
  await invited.getByLabel('Name').fill('Neue Sängerin');
  await invited.getByLabel('Password').fill('a long enough password');
  await invited.getByRole('button', { name: 'Create account' }).click();
  await expect(invited).not.toHaveURL(/\/register/);

  const me = await (await invited.request.get('/api/v1/me')).json();
  expect(me.user.email).toBe(email);
  expect(me.tenants).toHaveLength(1);
  await context.close();

  // And the administrator sees the new member.
  await page.reload();
  await expect(page.getByText(email).first()).toBeVisible();
});

test('an organisation adds its own login provider', async ({ page }) => {
  await logIn(page, '/admin');
  await page.getByPlaceholder('Name on the login page').fill('Bistums-Login');
  await page.getByPlaceholder('Short name (letters, digits, dashes)').fill('bistum');
  await page.getByPlaceholder('Issuer (https://…)').fill('https://login.example.org/realms/bistum');
  await page.getByPlaceholder('Client ID').fill('cantara');
  await page.getByRole('button', { name: 'Add provider' }).click();
  await expect(page.getByText('/auth/oidc/t/default/bistum')).toBeVisible();

  // The login page offers it.
  const context = await page.context().browser().newContext();
  const visitor = await context.newPage();
  await visitor.goto('/login');
  await expect(visitor.getByRole('link', { name: 'Log in with Bistums-Login' })).toBeVisible();
  await context.close();

  // Removed again, through the program's own confirmation.
  await page.getByRole('article').filter({ hasText: 'Bistums-Login' }).getByText('remove').click();
  await page.getByRole('button', { name: 'Yes' }).click();
  await expect(page.getByText('/auth/oidc/t/default/bistum')).toHaveCount(0);
});

test('a server administrator creates an organisation and renames it', async ({ page, browser }) => {
  // Nothing deletes one, and the other tests take the first by name.
  const name = `Zweite Gemeinde Süd ${Date.now()}`;
  await logIn(page, '/admin');
  const organisations = page.locator('.admin-organisations');
  await organisations.getByText('New organisation').click();
  await organisations.getByLabel('Name of the organisation').fill(name);
  const slug = name.toLowerCase().replace('ü', 'ue').replaceAll(' ', '-');
  await expect(organisations.getByLabel('Short name')).toHaveValue(slug);
  await organisations.getByRole('button', { name: 'Create organisation' }).click();

  // The page administers the new one, whose only member created it.
  await expect(page.getByRole('heading', { name })).toBeVisible();
  // The server's own list of accounts, further down, names them as well.
  await expect(page.locator('.admin-accounts')).toBeVisible();
  const members = page.getByRole('cell', { name: 'admin@example.org' }).and(page.locator(':not(.admin-accounts *)'));
  await expect(members).toHaveCount(1);
  const email = `south-${Date.now()}@example.org`;
  await page.getByPlaceholder('E-mail address').fill(email);
  await page.getByRole('button', { name: 'Invite' }).click();
  const link = await page.locator('code', { hasText: '/invite/' }).textContent();

  // The same short name again is refused.
  await organisations.getByLabel('Name of the organisation').fill(name);
  await organisations.getByRole('button', { name: 'Create organisation' }).click();
  await expect(organisations.getByText('Another organisation has that short name already.')).toBeVisible();

  const row = organisations.getByRole('row').filter({ hasText: slug });
  await row.getByRole('button', { name: 'Rename' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('textbox').fill(`${name} neu`);
  await dialog.getByRole('textbox').press('Enter');
  await expect(page.getByRole('heading', { name: `${name} neu` })).toBeVisible();
  await expect(row).toContainText(`${name} neu`);

  // And back to the first, which is what the program still works with.
  await organisations.getByRole('row').first().getByRole('button', { name: 'Administer' }).click();
  await expect(page.getByRole('heading', { name })).toHaveCount(0);

  // Whoever was invited is in that organisation alone, and is offered none.
  const invited = await (await browser.newContext()).newPage();
  await invited.goto(link);
  await invited.getByRole('link', { name: 'Create an account' }).click();
  await invited.getByLabel('Name').fill('Süd');
  await invited.getByLabel('Password').fill('a long enough password');
  await invited.getByRole('button', { name: 'Create account' }).click();
  await expect(invited).not.toHaveURL(/\/register/);
  const me = await (await invited.request.get('/api/v1/me')).json();
  expect(me.tenants.map((membership) => membership.tenant.name)).toEqual([`${name} neu`]);

  // An administrator of that one organisation is none of the server.
  const api = await adminApi();
  const tenant = me.tenants[0].tenant.uuid;
  const made = await api.patch(`/api/v1/tenants/${tenant}/members/${me.user.uuid}`, { data: { is_admin: true } });
  expect(made.ok()).toBeTruthy();
  await invited.goto('/admin');
  await expect(invited.getByRole('heading', { name: 'Members' })).toBeVisible();
  await expect(invited.getByText('New organisation')).toHaveCount(0);
  const refused = await invited.request.post('/api/v1/tenants', { data: { name: 'Eigene', slug: 'eigene' } });
  expect(refused.status()).toBe(403);
  await invited.context().close();
});

test('an administrator sets how large files may be', async ({ page }) => {
  await logIn(page, '/admin');
  const limits = page.locator('.admin-upload-limits');
  const videos = limits.getByLabel('Videos');
  await expect(videos).toHaveValue('');
  await videos.fill('0.5');
  await limits.getByRole('button', { name: 'Save' }).click();
  await expect(limits.getByRole('status')).toHaveText('Saved');

  await page.reload();
  await expect(videos).toHaveValue('0.5');
  await expect(limits.getByLabel('Songs')).toHaveValue('');
  const api = await adminApi();
  const me = await (await api.get('/api/v1/me')).json();
  const path = `/api/v1/tenants/${me.tenants[0].tenant.uuid}/upload-limits`;
  const saved = await (await api.get(path)).json();
  expect(saved.find((limit) => limit.kind === 'video').bytes).toBe(512 * 1024);

  // Emptied, it is the server's default again.
  await videos.fill('');
  await limits.getByRole('button', { name: 'Save' }).click();
  await expect
    .poll(async () => (await (await api.get(path)).json()).find((limit) => limit.kind === 'video').bytes)
    .toBeNull();
});

test('a server administrator gives out a new password and keeps an account out', async ({ page, browser }) => {
  const email = `locked-${Date.now()}@example.org`;
  const api = await adminApi();
  const me = await (await api.get('/api/v1/me')).json();
  const invited = await api.post(`/api/v1/tenants/${me.tenants[0].tenant.uuid}/invitations`, { data: { email } });
  const link = (await invited.json()).link;
  const made = await api.post('/api/v1/auth/register', {
    data: { email, password: 'a long enough password', display_name: 'Lotte', invitation: link.split('/').pop() },
  });
  expect(made.ok()).toBeTruthy();

  await logIn(page, '/admin');
  const accounts = page.locator('.admin-accounts');
  const row = accounts.getByRole('row').filter({ hasText: email });
  await row.getByRole('button', { name: 'Link for a new password' }).click();
  const reset = await accounts.locator('code', { hasText: '/reset/' }).textContent();
  const visitor = await (await browser.newContext()).newPage();
  await visitor.goto(reset);
  await visitor.getByLabel('Password').fill('one that is remembered');
  await visitor.getByRole('button', { name: 'Set the password' }).click();
  await expect(visitor).toHaveURL(/\/login/);
  const login = { data: { email, password: 'one that is remembered' } };
  expect((await visitor.request.post('/api/v1/auth/login', login)).status()).toBe(200);

  await row.getByRole('button', { name: 'Disable' }).click();
  await page.getByRole('button', { name: 'Yes' }).click();
  await expect(row).toContainText('disabled');
  expect((await visitor.request.get('/api/v1/me')).status()).toBe(401);
  await row.getByRole('button', { name: 'Enable' }).click();
  await expect(row).not.toContainText('disabled');
  await visitor.context().close();
});
