// What the server-mode tests share: logging in, a library to look at, and
// the harness that plays the desktop program.

import { request as playwrightRequest, expect } from '@playwright/test';
import { readdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

export const SERVER = 'http://127.0.0.1:8095';
export const CONTROL = 'http://127.0.0.1:8431';
export const ADMIN = { email: 'admin@example.org', password: 'admin-password' };

// Playwright runs from the repository's root.
const root = resolve('.');

/// The API, logged in as the administrator.
export async function adminApi() {
  const api = await playwrightRequest.newContext({ baseURL: SERVER });
  const login = await api.post('/api/v1/auth/login', { data: ADMIN });
  expect(login.ok()).toBeTruthy();
  return api;
}

/// A library called "Lieder" with the files of `testfiles/` in it. Storing a
/// file twice changes nothing, so every test may ask for it.
export async function seedLibrary() {
  const api = await adminApi();
  const me = await (await api.get('/api/v1/me')).json();
  const tenant = me.tenants[0].tenant.uuid;
  let libraries = await (await api.get(`/api/v1/tenants/${tenant}/libraries`)).json();
  let library = libraries.find((candidate) => candidate.name === 'Lieder');
  if (!library) {
    library = await (await api.post(`/api/v1/tenants/${tenant}/libraries`, { data: { name: 'Lieder' } })).json();
  }
  const folder = join(root, 'testfiles');
  for (const name of readdirSync(folder)) {
    const response = await api.post(`/api/v1/tenants/${tenant}/libraries/${library.uuid}/items`, {
      multipart: { file: { name, mimeType: 'application/octet-stream', buffer: readFileSync(join(folder, name)) } },
    });
    expect(response.ok(), `${name}: ${response.status()}`).toBeTruthy();
  }
  return { api, tenant, library: library.uuid };
}

/// A library with nothing in it but the given files, by name and text.
export async function libraryWith(name, files) {
  const api = await adminApi();
  const tenant = (await (await api.get('/api/v1/me')).json()).tenants[0].tenant.uuid;
  const base = `/api/v1/tenants/${tenant}/libraries`;
  const known = (await (await api.get(base)).json()).find((library) => library.name === name);
  const library = (known ?? (await (await api.post(base, { data: { name } })).json())).uuid;
  const entries = async () => (await (await api.get(`${base}/${library}/index`)).json()).entries;
  // Whatever an earlier run left there goes.
  for (const entry of await entries()) {
    await api.delete(`${base}/${library}/items/${entry.lineage}`);
  }
  for (const [file, text] of Object.entries(files)) {
    const stored = await api.post(`${base}/${library}/items`, {
      multipart: { file: { name: file, mimeType: 'text/plain', buffer: Buffer.from(text) } },
    });
    expect(stored.ok(), await stored.text()).toBeTruthy();
  }
  const entryOf = async (file) => (await entries()).find((entry) => entry.file_name === file);
  return {
    library,
    entryOf,
    textOf: async (file) => (await api.get(`/api/v1/tenants/${tenant}/versions/${(await entryOf(file)).version}/content`)).text(),
    /// Somebody else changes a file on the server.
    change: async (file, text) => {
      const stored = await api.put(`${base}/${library}/items/${(await entryOf(file)).lineage}`, {
        multipart: { file: { name: file, mimeType: 'text/plain', buffer: Buffer.from(text) } },
      });
      expect(stored.ok(), await stored.text()).toBeTruthy();
    },
    versionsOf: async (file) => (await api.get(`${base}/${library}/items/${(await entryOf(file)).lineage}/versions`)).json(),
  };
}

/// Logs the page in through the server's own login page, and leads on to the
/// detail view, which most of these tests are about.
export async function logIn(page, next = '/detail') {
  await page.goto(`/login?next=${encodeURIComponent(next)}`);
  await page.getByLabel('E-mail address').fill(ADMIN.email);
  await page.getByLabel('Password').fill(ADMIN.password);
  await page.getByRole('button', { name: 'Log in' }).click();
}

/// Asks the desktop program's harness to do something, and returns what it
/// said.
export async function harness(request, path) {
  const response = await request.get(`${CONTROL}${path}`);
  const text = await response.text();
  expect(response.ok(), text).toBeTruthy();
  return text;
}
