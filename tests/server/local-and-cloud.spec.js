// A song in a folder of this computer and in a library of the server — the
// desktop program's own scan, saving and queue of changes, run by the test
// harness. The web build has no folders, so nothing else reaches this.

import { test, expect } from '@playwright/test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { SERVER, ADMIN, harness, libraryWith } from './server.js';

test.describe.configure({ mode: 'serial' });

const NAME = 'Hier und dort';
const FILE = `${NAME}.song`;
const song = (text) => `#title: ${NAME}\n\n${text}\n`;
// An address nothing answers at.
const NOWHERE = 'http://127.0.0.1:9';

let folder;
let server;

/// The entries of the list called NAME.
const entries = async (request, command = '/library') =>
  JSON.parse(await harness(request, command)).filter((entry) => entry.name === NAME);
const save = (request, text, place) =>
  harness(request, `/library-save?name=${encodeURIComponent(NAME)}&place=${place}&text=${encodeURIComponent(song(text))}`);
const reach = (request, url) => harness(request, `/server-reach?url=${encodeURIComponent(url)}`);

test.beforeAll(async ({ browser, request }) => {
  const page = await browser.newPage();
  await page.goto(await harness(request, `/server-login?url=${encodeURIComponent(SERVER)}`));
  await page.getByLabel('E-mail address').fill(ADMIN.email);
  await page.getByLabel('Password').fill(ADMIN.password);
  await page.getByRole('button', { name: 'Log in' }).click();
  await page.getByRole('button', { name: 'Allow' }).click();
  await expect.poll(async () => harness(request, '/server-login-result')).toBe(`ok ${ADMIN.email}`);
  await page.close();
});

test.beforeEach(async ({ request }) => {
  folder = mkdtempSync(join(tmpdir(), 'cantara-folder-'));
  writeFileSync(join(folder, FILE), song('Erste Fassung'));
  server = await libraryWith('Hier und dort', { [FILE]: song('Erste Fassung') });
  await harness(request, `/library-use?folder=${encodeURIComponent(folder)}&library=${server.library}`);
});

test.afterEach(async ({ request }) => {
  await reach(request, SERVER);
  rmSync(folder, { recursive: true, force: true });
});

test('the same song in both is one entry, marked as being in both', async ({ request }) => {
  const [entry, ...others] = await entries(request);
  expect(others).toEqual([]);
  expect(entry.mark).toBe('Both');
  expect(entry.places.map((place) => place.repository)).toEqual(['Folder', 'Server']);
});

test('a change everywhere reaches both, and it stays one entry', async ({ request }) => {
  await save(request, 'Zweite Fassung', 'everywhere');
  expect(readFileSync(join(folder, FILE), 'utf8')).toBe(song('Zweite Fassung'));
  // Before the change has reached the server as well as after.
  expect(await entries(request)).toHaveLength(1);
  await harness(request, '/library-sync');
  expect(await server.textOf(FILE)).toContain('Zweite Fassung');
  expect(await server.textOf(FILE)).toMatch(/#uuid: /);
  expect(await entries(request)).toHaveLength(1);
});

test('a change in the folder alone makes two entries of it', async ({ request }) => {
  await save(request, 'Nur hier', 'local');
  await harness(request, '/library-sync');

  const both = await entries(request);
  expect(both.map((entry) => entry.mark).sort()).toEqual(['Cloud', 'Local']);
  expect(both.find((entry) => entry.mark === 'Local').text).toContain('Nur hier');
  expect(await server.textOf(FILE)).toContain('Erste Fassung');

  // Made the same again, they are one again.
  await save(request, 'Nur hier', 'cloud');
  await harness(request, '/library-sync');
  expect(await entries(request)).toHaveLength(1);
});

test('without a network a change waits, and goes up when there is one', async ({ request }) => {
  await reach(request, NOWHERE);
  // The library is still there, from the cache.
  expect(await entries(request)).toHaveLength(1);

  await save(request, 'Offline geschrieben', 'cloud');
  await save(request, 'Offline verbessert', 'cloud');
  expect(await harness(request, '/library-sync')).toBe('delivered: false');
  const waiting = (await entries(request)).find((entry) => entry.mark === 'Cloud');
  expect(waiting.places[0].state).toBe('Waiting');
  expect(waiting.text).toContain('Offline verbessert');

  await reach(request, SERVER);
  expect(await harness(request, '/library-sync')).toBe('delivered: true');
  expect(await server.textOf(FILE)).toContain('Offline verbessert');
  // Both saves were one change, on top of the version they began with.
  expect(await server.versionsOf(FILE)).toHaveLength(2);
  const arrived = (await entries(request)).find((entry) => entry.mark === 'Cloud');
  expect(arrived.places[0].state).toBe(null);
});

for (const [choice, outcome] of [
  ['keep-mine', 'Hier geschrieben'],
  ['take-theirs', 'Dort geschrieben'],
]) {
  test(`two changes at once are a conflict, settled by ${choice}`, async ({ request }) => {
    await save(request, 'Hier geschrieben', 'cloud');
    await server.change(FILE, (await server.textOf(FILE)).replace('Erste Fassung', 'Dort geschrieben'));

    await harness(request, '/library-sync');
    expect(await server.textOf(FILE), 'nobody is overwritten unasked').toContain('Dort geschrieben');

    // The scan has seen the server's version by now, and the change is still
    // what is listed: it is what the user has to decide about.
    const held = (await entries(request)).find((entry) => entry.mark === 'Cloud');
    expect(held.places[0].state).toBe('Conflict');
    expect(held.text).toContain('Hier geschrieben');
    await harness(request, `/library-${choice}?name=${encodeURIComponent(NAME)}`);
    await harness(request, '/library-sync');

    expect(await server.textOf(FILE)).toContain(outcome);
    const settled = (await entries(request)).find((entry) => entry.mark === 'Cloud');
    expect(settled.text).toContain(outcome);
    expect(settled.places[0].state).toBe(null);
  });
}
