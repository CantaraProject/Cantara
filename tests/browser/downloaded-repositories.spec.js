// Repositories that are an archive on the network, without the network.
//
// The first visit downloads them, and the browser keeps them in its database;
// a visit without a network has the library as it was. The program itself
// comes from the test server all the time — what makes that work offline is
// the service worker, which `tests/server/offline.spec.js` is about.

import { createRequire } from 'node:module';
import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openLibrary } from './library.js';

const JSZip = createRequire(createRequire(__filename).resolve('pptxgenjs'))('jszip');

test.use({ baseURL: WEB, locale: 'en-US' });

const ZIP = 'https://songs.example/songs.zip';
const github = (repo) => `https://api.github.com/repos/church/${repo}/zipball`;

/// The archives on the network, each with one song, by their addresses. One
/// GitHub repository's name begins with the other's.
const ARCHIVES = {
  [ZIP]: 'Out of a ZIP',
  [github('songs-of-old')]: 'Out of the old songs',
  [github('songs')]: 'Out of the songs',
};

const repository = (name, repository_type) => ({
  name,
  removable: true,
  writing_permissions: false,
  repository_type,
});

const songArchive = (title) =>
  new JSZip()
    .file(`wrapper-4f2ab9c/${title}.song`, `#title: ${title}\n\nA line of ${title}\n`)
    .generateAsync({ type: 'nodebuffer' });

test('downloaded repositories are there without a network', async ({ page }) => {
  let online = true;
  let downloads = 0;
  for (const [address, title] of Object.entries(ARCHIVES)) {
    const body = await songArchive(title);
    await page.route(address, (route) => {
      if (!online) return route.abort('internetdisconnected');
      downloads += route.request().method() === 'GET' ? 1 : 0;
      return route.fulfill({
        body,
        contentType: 'application/zip',
        headers: { 'access-control-allow-origin': '*', 'access-control-allow-headers': '*' },
      });
    });
  }

  await openLibrary(page);
  await page.waitForFunction(() => localStorage.getItem('cantara-settings') !== null);
  await page.evaluate((added) => {
    const settings = JSON.parse(localStorage.getItem('cantara-settings'));
    settings.repositories.push(...added);
    localStorage.setItem('cantara-settings', JSON.stringify(settings));
  }, [
    repository('ZIP', { RemoteZip: ZIP }),
    repository('Old', { GitHub: { owner: 'church', repo: 'songs-of-old', token: null } }),
    repository('Songs', { GitHub: { owner: 'church', repo: 'songs', token: null } }),
  ]);

  const everySongIsThere = async () => {
    for (const title of Object.values(ARCHIVES)) {
      await expect(page.locator('.selection_item', { hasText: title })).toHaveCount(1);
    }
  };
  await page.reload();
  await everySongIsThere();
  expect(downloads).toBe(3);

  online = false;
  await page.reload();
  await everySongIsThere();
  await page.locator('.selection_item', { hasText: 'Out of a ZIP' }).click();
  await expect(page.locator('.detail-pane')).toContainText('A line of Out of a ZIP');
  expect(downloads, 'nothing is fetched a second time').toBe(3);
});
