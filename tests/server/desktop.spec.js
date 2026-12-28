// The desktop program as a client of a server — its real code, run by the
// test harness, with this browser playing the user: logging in through the
// browser (the loopback flow), logging in with a code, and sharing a
// presentation whose picture a viewer elsewhere then sees.

import { test, expect } from '@playwright/test';
import { SERVER, ADMIN, harness, logIn } from './server.js';

test.describe.configure({ mode: 'serial' });

async function loggedIn(request) {
  await expect
    .poll(async () => harness(request, '/server-login-result'), { timeout: 20000 })
    .toBe(`ok ${ADMIN.email}`);
}

test('the desktop logs in through the browser', async ({ page, request }) => {
  const authorize = await harness(request, `/server-login?url=${encodeURIComponent(SERVER)}`);
  expect(authorize).toContain('/authorize?client_id=cantara-desktop');

  // What the system browser would do: open the page, log in, allow.
  await page.goto(authorize);
  await page.getByLabel('E-mail address').fill(ADMIN.email);
  await page.getByLabel('Password').fill(ADMIN.password);
  await page.getByRole('button', { name: 'Log in' }).click();
  await page.getByRole('button', { name: 'Allow' }).click();

  // The browser is sent back to the program's port, which answers.
  await expect(page.getByText('Cantara is connected')).toBeVisible();
  await loggedIn(request);
});

test('a device without a browser logs in with a code', async ({ page, request }) => {
  const shown = await harness(request, `/server-login-code?url=${encodeURIComponent(SERVER)}`);
  const [code, address] = shown.split(' ');
  expect(address).toBe(`${SERVER}/device`);
  expect(code).toMatch(/^[A-Z]{4}-[A-Z]{4}$/);

  // Somebody on a phone: opens the address, logs in, types the code in.
  await logIn(page, '/device');
  await page.getByLabel('Code').fill(code.toLowerCase());
  await page.getByRole('button', { name: /Continue/ }).click();
  // What is let in, and into which account.
  await expect(page.getByText(code)).toBeVisible();
  await expect(page.getByText(/Logged in as admin@example\.org/)).toBeVisible();
  await page.getByRole('button', { name: /Allow/ }).click();
  await expect(page.getByText('The device is now logged in')).toBeVisible();
  await loggedIn(request);
});

test('a shared presentation shows its picture on another device', async ({ browser, request }) => {
  const link = await harness(request, '/server-share?service=picture');
  expect(link).toMatch(new RegExp(`^${SERVER}/s/`));

  // A viewer who is not logged in anywhere.
  const context = await browser.newContext();
  const page = await context.newPage();
  await page.goto(link);
  await expect(page.locator('img[src^="data:image"]').first()).toBeVisible({ timeout: 30000 });
  await context.close();
});

test('each view of a shared presentation has an address of its own', async ({ browser, request }) => {
  const link = await harness(request, '/server-share?service=song');
  const context = await browser.newContext();

  // The stage monitor of the harness, which shows the list of slides.
  const stage = await context.newPage();
  await stage.goto(`${link}?view=00000000-0000-0000-0000-000000000002`);
  await expect(stage.locator('.monitor-view .presenter-text-panel')).toBeVisible({ timeout: 30000 });

  // The view without a design of its own, and the link as the server gives it.
  for (const address of [`${link}?view=00000000-0000-0000-0000-000000000001`, link]) {
    const page = await context.newPage();
    await page.goto(address);
    await expect(page.locator('.presentation').first()).toBeVisible({ timeout: 30000 });
    await expect(page.locator('.monitor-view')).toHaveCount(0);
  }
  await context.close();
});

test('the team view of a shared presentation follows it', async ({ browser, request }) => {
  const link = await harness(request, '/server-share?service=team');
  const context = await browser.newContext({ locale: 'en-US' });
  const page = await context.newPage();
  await page.goto(`${link}?view=team`);
  const current = page.locator('.jump-sidebar-list [aria-current="true"]');
  await expect(current).toContainText('Amazing Grace', { timeout: 30000 });
  await expect(page.locator('.team-stage [data-abc]')).toBeAttached();

  await page.getByRole('button', { name: 'Text', exact: true }).click();
  const text = page.locator('.team-stage .detail-song-text');
  await expect(text).toContainText('Through many dangers');
  await expect(text).not.toContainText('taught my heart to fear');

  // Paged by hand it stays, and catches up when asked to.
  await page.locator('.team-paging button').last().click();
  await expect(current).toContainText('Weiß ich den Weg');
  await harness(request, '/next');
  await page.waitForTimeout(500);
  await expect(current).toContainText('Weiß ich den Weg');
  await page.locator('.team-sync input').click();
  await expect(current).toContainText('Amazing Grace');
  await context.close();
});

test('a shared document is read from the server in pieces on another device', async ({ browser, request }) => {
  const link = await harness(request, '/server-share?service=pdf%20page');

  const context = await browser.newContext();
  const page = await context.newPage();
  const fetched = page.waitForRequest((asked) => /\/media\?path=.*\.pdf/.test(asked.url()) && asked.method() === 'GET');
  await page.goto(link);
  await fetched;
  // Drawn: the canvas is shown once a page is on it.
  await expect(page.locator('canvas[data-page="1"]').first()).toBeVisible({ timeout: 30000 });
  // By the viewer in the page, from the server's address.
  const address = await page.evaluate(() => {
    const canvas = document.querySelector('canvas[data-pdf]');
    return window.cantaraPdf.addressOf(canvas.dataset.pdf);
  });
  expect(address).toContain('/media?path=');
  await context.close();
});

test('a shared presentation plays its effects on another device', async ({ browser, request }) => {
  const link = await harness(request, '/server-share?service=presentation');

  const context = await browser.newContext();
  const page = await context.newPage();
  const fetched = page.waitForRequest((asked) => /\/media\?path=.*\.pptx/.test(asked.url()));
  await page.goto(link);
  await fetched;

  // The file is on the server as it is; the viewer takes it apart by itself.
  const up = page.locator('.office-page').first();
  await expect(up).toHaveAttribute('data-drawn', '', { timeout: 30000 });
  await expect(up).toHaveAttribute('data-page', '2');
  const painted = () => up.locator('canvas').evaluateAll((layers) =>
    layers.filter((layer) => getComputedStyle(layer).visibility === 'visible' && layer.width > 0).length);
  const before = await painted();
  await up.evaluate((element) => { element.marked = true; });

  for (const step of ['1', '2', '3']) {
    await harness(request, '/server-share-next');
    await expect(up).toHaveAttribute('data-step', step);
    expect(
      await up.locator('canvas').evaluateAll((layers) => layers.some((layer) => layer.getAnimations().length > 0)),
      `step ${step} plays`,
    ).toBe(true);
  }
  expect(await up.evaluate((element) => element.marked), 'the page stays').toBe(true);
  expect(before).toBeGreaterThan(0);

  await harness(request, '/server-share-next');
  await expect(page.locator('.office-page[data-page="3"]')).toHaveAttribute('data-drawn', '');
  await expect(page.locator('.office-page')).toHaveCount(1);

  await harness(request, '/server-share-previous');
  await expect(up).toHaveAttribute('data-page', '2');
  await expect(up).toHaveAttribute('data-step', '3');
  await context.close();
});

test('a shared video plays from the server on another device', async ({ browser, request }) => {
  const link = await harness(request, '/server-share?service=video');

  const context = await browser.newContext();
  const page = await context.newPage();
  await page.goto(link);
  // Not fetched whole into the page: the video element streams it from the
  // server, under the path the slide names it by.
  const video = page.locator('video source').first();
  await expect(video).toHaveAttribute('src', /\/api\/v1\/sessions\/[0-9a-f-]+\/media\?path=.*Clip\.mp4/, { timeout: 30000 });
  await context.close();
});
