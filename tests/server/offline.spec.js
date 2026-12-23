// The web build without a network: the program out of the service worker's
// cache, the library out of the browser's database.

import { test, expect } from '@playwright/test';
import { libraryWith, logIn } from './server.js';

test.use({ serviceWorkers: 'allow' });

const NAME = 'Ohne Netz';
const FILE = `${NAME}.song`;

test('the library is fetched once, and there without a network', async ({ page, context }) => {
  const server = await libraryWith('Ohne Netz', { [FILE]: `#title: ${NAME}\n\nErste Zeile\n` });
  const version = (await server.entryOf(FILE)).version;
  let fetched = 0;
  page.on('request', (request) => {
    fetched += request.url().includes(`/versions/${version}/content`) ? 1 : 0;
  });

  await logIn(page);
  const entry = page.locator('.selection_item', { hasText: NAME });
  await expect(entry).toBeVisible();
  expect(fetched).toBe(1);
  // Everything the program is made of has been kept.
  await expect
    .poll(() => page.evaluate(async () => {
      const kept = await (await caches.open('cantara-app-1')).keys();
      return kept.some((request) => request.url.endsWith('.wasm'));
    }), { timeout: 30000 })
    .toBe(true);

  await page.reload();
  await expect(entry).toBeVisible();
  expect(fetched, 'a later visit has the song already').toBe(1);

  await context.setOffline(true);
  await page.reload();
  await entry.click();
  await expect(page.locator('.detail-pane')).toContainText('Erste Zeile');

  // What is written now is kept over a reload, and goes up later.
  await page.getByRole('button', { name: 'Edit', exact: true }).click();
  const editor = page.locator('.detail-editor-textarea');
  await editor.fill((await editor.inputValue()).replace('Erste Zeile', 'Unterwegs geschrieben'));
  await page.locator('.detail-editor-actions').getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByText('It goes to the server as soon as')).toBeVisible();
  await page.reload();
  await expect(page.locator('.detail-pane')).toContainText('Unterwegs geschrieben');

  await context.setOffline(false);
  await expect.poll(() => server.textOf(FILE), { timeout: 40000 }).toContain('Unterwegs geschrieben');
});

test('logging out leaves nothing of the library in the browser', async ({ page }) => {
  await libraryWith('Ohne Netz', { [FILE]: `#title: ${NAME}\n\nErste Zeile\n` });
  await logIn(page);
  await expect(page.locator('.selection_item', { hasText: NAME })).toBeVisible();
  const kept = () => page.evaluate(() => new Promise((resolve) => {
    const opening = indexedDB.open('cantara');
    opening.onsuccess = () => {
      const keys = opening.result.transaction('files').objectStore('files').getAllKeys();
      keys.onsuccess = () => resolve(keys.result.length);
    };
  }));
  expect(await kept()).toBeGreaterThan(0);

  await page.getByTitle('Settings').click();
  await page.getByRole('button', { name: 'Log out' }).click();
  await expect(page).toHaveURL(/\/login/);
  expect(await kept()).toBe(0);
});
