// Videos of a presentation that is shared through a server, with files that
// are really played: seen by somebody who has only opened the link and not
// touched the page, which is when a browser plays nothing that makes a sound.

import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { ADMIN, SERVER, adminApi, harness, logIn } from './server.js';

// As in the browsers people have, which refuse to play a sound in a page that
// nobody has touched. Here that has to be acted out: for the browser, a test
// that looks at the page has touched it.
const strict = (context) =>
  context.addInitScript(() => {
    let touched = false;
    for (const name of ['pointerdown', 'keydown']) {
      window.addEventListener(name, () => { touched = true; }, true);
    }
    const play = HTMLMediaElement.prototype.play;
    HTMLMediaElement.prototype.play = function () {
      return this.muted || touched
        ? play.call(this)
        : Promise.reject(new DOMException('not allowed', 'NotAllowedError'));
    };
  });

const film = (page) =>
  page.locator('video.slide-video-live').evaluate((video) => ({
    at: video.currentTime,
    paused: video.paused,
    muted: video.muted,
    width: video.videoWidth,
    src: video.currentSrc,
  }));

/// Sees to it that the harness is logged in, whichever tests ran before.
async function share(browser, request, service) {
  const context = await browser.newContext();
  const page = await context.newPage();
  await page.goto(await harness(request, `/server-login?url=${encodeURIComponent(SERVER)}`));
  await page.getByLabel('E-mail address').fill(ADMIN.email);
  await page.getByLabel('Password').fill(ADMIN.password);
  await page.getByRole('button', { name: 'Log in' }).click();
  await page.getByRole('button', { name: 'Allow' }).click();
  await expect.poll(() => harness(request, '/server-login-result')).toBe(`ok ${ADMIN.email}`);
  await context.close();
  return harness(request, `/server-share?service=${service}`);
}

test('a shared video plays for somebody who only opened the link', async ({ browser, request }) => {
  const link = await share(browser, request, 'film');
  const context = await browser.newContext({ locale: 'en-US' });
  await strict(context);
  const page = await context.newPage();
  await page.goto(link);

  await expect.poll(async () => (await film(page)).width, { timeout: 30000 }).toBe(320);
  await expect.poll(async () => (await film(page)).at).toBeGreaterThan(0.3);
  expect((await film(page)).paused).toBe(false);

  // Without the sound, until they ask for it.
  expect((await film(page)).muted).toBe(true);
  await page.getByRole('button', { name: /sound/i }).click();
  await expect.poll(async () => (await film(page)).muted).toBe(false);
  await expect.poll(async () => (await film(page)).paused).toBe(false);
  await expect(page.getByRole('button', { name: /sound/i })).toHaveCount(0);

  // The next one as well, with the sound now.
  const first = (await film(page)).src;
  await harness(request, '/server-share-next');
  await expect.poll(async () => (await film(page)).src).not.toBe(first);
  await expect.poll(async () => (await film(page)).at).toBeGreaterThan(0.3);
  expect((await film(page)).muted).toBe(false);
  await context.close();
});

test('a video that arrives at the server late is played when it is there', async ({ browser, request }) => {
  const link = await share(browser, request, 'film');
  const context = await browser.newContext({ locale: 'en-US' });
  await strict(context);
  const page = await context.newPage();
  // The presenting computer is still busy handing it over.
  let there = false;
  await page.route(/\/media\?path=.*\.webm/, (route) =>
    there ? route.continue() : route.fulfill({ status: 404, body: 'not found' }));
  await page.goto(link);
  await expect(page.getByText(/video is not here yet/i)).toBeVisible({ timeout: 30000 });
  there = true;
  await expect.poll(async () => (await film(page)).at, { timeout: 15000 }).toBeGreaterThan(0.3);
  await expect(page.getByText(/video is not here yet/i)).toHaveCount(0);
  await context.close();
});

test('whoever watches sees the moment the room sees', async ({ browser, request }) => {
  const link = await share(browser, request, 'film');
  const context = await browser.newContext();
  await strict(context);
  const page = await context.newPage();
  await page.goto(link);
  await expect.poll(async () => (await film(page)).width, { timeout: 30000 }).toBe(320);

  await harness(request, '/server-share-video?at=11&playing=yes');
  await expect.poll(async () => (await film(page)).at).toBeGreaterThan(11);
  await harness(request, '/server-share-video?at=14.5&playing=no');
  await expect.poll(async () => (await film(page)).paused).toBe(true);
  await expect.poll(async () => (await film(page)).at).toBeCloseTo(14.5, 0);

  // Somebody who comes, or comes back, while it is paused.
  await page.reload();
  await expect.poll(async () => (await film(page)).width, { timeout: 30000 }).toBe(320);
  await page.waitForTimeout(1500);
  expect((await film(page)).paused).toBe(true);
  expect((await film(page)).at).toBeCloseTo(14.5, 0);
  await context.close();
});

test('a video of the library is seen when it is presented from the browser', async ({ browser }) => {
  const api = await adminApi();
  const tenant = (await (await api.get('/api/v1/me')).json()).tenants[0].tenant.uuid;
  const base = `/api/v1/tenants/${tenant}/libraries`;
  const known = (await (await api.get(base)).json()).find((library) => library.name === 'Filme');
  const library = known ?? (await (await api.post(base, { data: { name: 'Filme' } })).json());
  const stored = await api.post(`${base}/${library.uuid}/items`, {
    multipart: {
      file: { name: 'Taufe.webm', mimeType: 'video/webm', buffer: readFileSync('fixtures/video/Clip.webm') },
    },
  });
  expect(stored.ok(), await stored.text()).toBeTruthy();

  const context = await browser.newContext({ locale: 'en-US' });
  await strict(context);
  const page = await context.newPage();
  await logIn(page, '/');
  await page.getByRole('button', { name: 'Videos' }).click();
  await page.locator('.selection_item', { hasText: 'Taufe' }).first().click();

  // Shared from the browser, whose computer has never had the file.
  await page.getByRole('button', { name: 'General', exact: true }).click();
  const panel = page.locator('#other-devices');
  await panel.getByRole('switch').click();
  await expect(panel.locator('.stream-address').first()).toHaveText(/\/s\//);
  const link = await panel.locator('.stream-address').first().textContent();

  const opened = page.waitForEvent('popup');
  await page.getByRole('button', { name: 'Start Presentation' }).click();
  const projection = await opened;

  // It starts by itself, in the tab the room sees.
  await expect.poll(async () => (await film(projection)).at, { timeout: 30000 }).toBeGreaterThan(0.3);
  expect((await film(projection)).paused).toBe(false);

  // The console plays the same moment of it, and only one of the two is heard.
  await expect.poll(async () => (await film(page)).paused).toBe(false);
  await expect.poll(async () => {
    const [room, console] = [await film(projection), await film(page)];
    return Math.abs(room.at - console.at) < 0.9 && room.muted !== console.muted;
  }).toBe(true);
  await page.getByRole('button', { name: 'Pause' }).click();
  await expect.poll(async () => (await film(projection)).paused).toBe(true);
  const paused = (await film(page)).at;
  await expect.poll(async () => (await film(projection)).at).toBeCloseTo(paused, 0);
  // The tab of the room is loaded again, and shows what it did.
  await projection.reload();
  await expect.poll(async () => (await film(projection)).at, { timeout: 30000 }).toBeCloseTo(paused, 0);
  expect((await film(projection)).paused).toBe(true);
  await page.getByRole('button', { name: 'Play' }).click();
  await expect.poll(async () => (await film(projection)).at).toBeGreaterThan(paused + 0.5);

  const elsewhere = await browser.newContext({ locale: 'en-US' });
  await strict(elsewhere);
  const viewer = await elsewhere.newPage();
  await viewer.goto(link);
  await expect.poll(async () => (await film(viewer)).width, { timeout: 30000 }).toBe(320);
  await expect.poll(async () => (await film(viewer)).at).toBeGreaterThan(0.3);
  await elsewhere.close();
  await context.close();
});
