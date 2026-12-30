// Whoever is logged in is logged in at the server's address, so whatever
// script runs there acts for them. All of them come from the server itself,
// and the browser is told to run no other (`src/policy.rs` of the server).

import { test, expect } from '@playwright/test';
import { search } from '../browser/library.js';
import { seedLibrary, logIn } from './server.js';

// The lists of public repositories and hymnals, which are data and are asked
// for when the program starts (`src/logic/song_directory.rs`).
const SONG_DIRECTORY = ['repositories.yml', 'hymnaries.yml'].map(
  (file) => `https://raw.githubusercontent.com/CantaraProject/song-repository-directory/master/${file}`,
);

test.beforeAll(async () => {
  await seedLibrary();
});

test('notes and documents are drawn with nothing from elsewhere', async ({ page, baseURL }) => {
  // Not answered, so that the test needs no network: what the build has is used.
  await page.route((url) => SONG_DIRECTORY.includes(url.href), (route) => route.abort());
  const elsewhere = [];
  page.on('request', (request) => {
    const url = new URL(request.url());
    const isList = request.resourceType() === 'fetch' && SONG_DIRECTORY.includes(url.href);
    if (/^https?:$/.test(url.protocol) && url.origin !== baseURL && !isList) elsewhere.push(url.href);
  });
  const refused = [];
  page.on('console', (message) => {
    if (/Content Security Policy/i.test(message.text())) refused.push(message.text());
  });

  await logIn(page);

  // abcjs.
  await page.locator('.selection_item').filter({ hasText: 'Sei nicht stolz' }).last().click();
  await page.locator('.detail-tabs button').nth(1).click();
  await expect(page.locator('.detail-song-notation svg').first()).toContainText('stolz');

  // pdf.js with its worker.
  await search(page, 'MultiPage');
  await page.locator('.search-result-title', { hasText: 'MultiPage' }).first().click();
  await expect
    .poll(() => page.locator('.detail-pane canvas').first().evaluate((canvas) => canvas.width), { timeout: 20000 })
    .toBeGreaterThan(300);

  // The viewer of presentations, with its own.
  await search(page, 'thanksgiving');
  await page.locator('.search-result-title', { hasText: 'Animated' }).first().click();
  await expect(page.locator('.office-scroll-page canvas').first()).toBeVisible({ timeout: 20000 });

  expect(elsewhere).toEqual([]);
  expect(refused).toEqual([]);

  // And one that did come from elsewhere does not run.
  const ran = await page.evaluate(() => new Promise((resolve) => {
    const script = document.createElement('script');
    script.src = 'https://elsewhere.example/script.js';
    script.onload = () => resolve('ran');
    script.onerror = () => resolve('refused');
    document.head.append(script);
  }));
  expect(ran).toBe('refused');
  expect(refused.join()).toContain('elsewhere.example');
});

test('the reference of the API is readable without a script', async ({ page }) => {
  await page.goto('/api/v1/docs');
  await page.getByText('/auth/login', { exact: true }).click();
  await page.getByRole('link', { name: 'LoginRequest' }).first().click();
  await expect(page.locator('#schema-LoginRequest')).toBeInViewport();
});
