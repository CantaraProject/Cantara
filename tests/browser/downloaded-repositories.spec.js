// Repositories that are an archive on the network, without the network.
//
// The first visit downloads them, and the browser keeps them in its database;
// a visit without a network has the library as it was. The program itself
// comes from the test server all the time — what makes that work offline is
// the service worker, which `tests/server/offline.spec.js` is about.

import { createRequire } from 'node:module';
import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { answerForRepositories } from './github.js';
import { openLibrary } from './library.js';

const JSZip = createRequire(createRequire(__filename).resolve('pptxgenjs'))('jszip');

test.use({ baseURL: WEB, locale: 'en-US' });

const ZIP = 'https://songs.example/songs.zip';

/// The repositories on GitHub, each with one song. One's name begins with the
/// other's.
const ON_GITHUB = {
  'songs-of-old': 'Out of the old songs',
  songs: 'Out of the songs',
};
const TITLES = ['Out of a ZIP', ...Object.values(ON_GITHUB)];

const repository = (name, repository_type) => ({
  name,
  removable: true,
  writing_permissions: false,
  repository_type,
});

const song = (title) => `#title: ${title}\n\nA line of ${title}\n`;

/// Adds repositories to the settings of a page that has its library open.
async function addRepositories(page, added) {
  await page.waitForFunction(() => localStorage.getItem('cantara-settings') !== null);
  await page.evaluate((added) => {
    const settings = JSON.parse(localStorage.getItem('cantara-settings'));
    settings.repositories.push(...added);
    localStorage.setItem('cantara-settings', JSON.stringify(settings));
  }, added);
}

const inTheLibrary = (page, title) => page.locator('.selection_item', { hasText: title });

test('downloaded repositories are there without a network', async ({ page }) => {
  const network = { online: true };
  let downloads = 0;
  const body = await new JSZip()
    .file('wrapper-4f2ab9c/Out of a ZIP.song', song('Out of a ZIP'))
    .generateAsync({ type: 'nodebuffer' });
  await page.route(ZIP, (route) => {
    if (!network.online) return route.abort('internetdisconnected');
    downloads += route.request().method() === 'GET' ? 1 : 0;
    return route.fulfill({
      body,
      contentType: 'application/zip',
      headers: { 'access-control-allow-origin': '*', 'access-control-allow-headers': '*' },
    });
  });
  const github = await answerForRepositories(
    page,
    (repo) => ({ [`${ON_GITHUB[repo]}.song`]: song(ON_GITHUB[repo]) }),
    network,
  );

  await openLibrary(page);
  await addRepositories(page, [
    repository('ZIP', { RemoteZip: ZIP }),
    repository('Old', { GitHub: { owner: 'church', repo: 'songs-of-old', token: null } }),
    repository('Songs', { GitHub: { owner: 'church', repo: 'songs', token: null } }),
  ]);

  const everySongIsThere = async () => {
    for (const title of TITLES) await expect(inTheLibrary(page, title)).toHaveCount(1);
  };
  await page.reload();
  await everySongIsThere();
  expect(downloads).toBe(1);
  expect(github).toEqual({ lists: 2, files: 2 });

  network.online = false;
  await page.reload();
  await everySongIsThere();
  await page.locator('.selection_item', { hasText: 'Out of a ZIP' }).click();
  await expect(page.locator('.detail-pane')).toContainText('A line of Out of a ZIP');
  expect(downloads, 'nothing is fetched a second time').toBe(1);
  expect(github).toEqual({ lists: 2, files: 2 });
});

test('looking for changes on GitHub fetches only what has changed', async ({ page }) => {
  // In one folder, which the songs are to stay in, and with a name that means
  // something else in an address unless it is escaped.
  const files = {
    'Lieder/Wohin? #1 100%.song': song('Wohin'),
    'Lieder/Stays.song': song('Stays'),
    'config.yml': 'nothing to show',
  };
  const github = await answerForRepositories(page, () => files);
  await openLibrary(page);
  await addRepositories(page, [
    repository('Songs', { GitHub: { owner: 'church', repo: 'songs', token: null } }),
  ]);
  await page.reload();
  await expect(inTheLibrary(page, 'Wohin? #1 100%')).toHaveCount(1);
  await expect(inTheLibrary(page, 'Stays')).toHaveCount(1);
  expect(github).toEqual({ lists: 1, files: 2 });

  delete files['Lieder/Wohin? #1 100%.song'];
  files['Lieder/Arrived.song'] = song('Arrived');
  await page.goto('/Cantara/settings');
  const refresh = page.locator('#refresh-repositories');
  await refresh.click();
  await expect.poll(() => github.lists).toBe(2);
  await expect(refresh).toBeEnabled();
  expect(github.files, 'only the new song').toBe(3);

  await openLibrary(page);
  await expect(inTheLibrary(page, 'Arrived')).toHaveCount(1);
  await expect(inTheLibrary(page, 'Stays')).toHaveCount(1);
  await expect(inTheLibrary(page, 'Wohin')).toHaveCount(0);
});
