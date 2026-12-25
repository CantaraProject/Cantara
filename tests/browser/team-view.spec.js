// The team view in the local network: the presentation for those who play and
// sing from it. See `docs/specs/0011-team-view.md`.

import { test, expect } from '@playwright/test';
import { show, next, serveAssets, teamOn, teamOff } from './service.js';

const PASSWORD = 'band';
const list = (page) => page.locator('.jump-sidebar-list');
const current = (page) => list(page).locator('[aria-current="true"]');
const sync = (page) => page.locator('.team-sync input');
const mode = (page, name) => page.locator('.team-modes').getByRole('button', { name });

/// Opens the view and gives the password it asks for.
async function openTeam(page) {
  await page.goto('/team-view');
  await page.locator('#password').fill(PASSWORD);
  await page.locator('#submit').click();
  await expect(page.locator('.team-view')).toBeVisible();
}

test.beforeEach(async ({ page, request }) => {
  await serveAssets(page);
  await show(request, 'team');
  await teamOn(request, PASSWORD);
});

test.afterAll(async ({ request }) => {
  await teamOff(request);
});

test('it is not shown to anybody without the password', async ({ page, request }) => {
  await page.goto('/team-view');
  await page.locator('#password').fill('guessed');
  await page.locator('#submit').click();
  await expect(page.locator('#problem')).not.toBeEmpty();
  await expect(page.locator('.team-view')).toHaveCount(0);

  // The password of the team opens nothing that could drive the presentation.
  await page.locator('#password').fill(PASSWORD);
  await page.locator('#submit').click();
  await expect(page.locator('.team-view')).toBeVisible();
  expect((await page.request.get('/console')).status()).toBe(404);
});

test('a song is shown with its notes and the verses that are sung', async ({ page }) => {
  await openTeam(page);
  const staff = page.locator('.team-stage .abc-notation-container svg');
  await expect(staff).toBeVisible();
  await expect(staff).toContainText('3.');
  await expect(staff).not.toContainText('2.');

  await mode(page, /Text/).click();
  const text = page.locator('.team-stage .detail-song-text');
  await expect(text).toContainText('Through many dangers');
  await expect(text).not.toContainText('taught my heart to fear');
});

test('it goes along with the presentation until somebody pages by hand', async ({ page, request }) => {
  await openTeam(page);
  await expect(current(page)).toContainText('Amazing Grace');
  // Lines of text, not Pico's filled buttons: the list has its stylesheet.
  await expect(page.locator('.jump-sidebar-entry:not(.active)').first()).toHaveCSS(
    'background-color',
    'rgba(0, 0, 0, 0)',
  );

  await page.keyboard.press('ArrowRight');
  await expect(sync(page)).toBeChecked();
  await page.locator('.team-paging button').last().click();
  await expect(current(page)).toContainText('Weiß ich den Weg');
  await expect(sync(page)).not.toBeChecked();

  // The room moves on, and the page stays where it was put.
  await next(request);
  await expect(list(page).locator('li').first().locator('.jump-sidebar-mark')).toBeVisible();
  await expect(current(page)).toContainText('Weiß ich den Weg');

  await sync(page).click();
  await expect(current(page)).toContainText('Amazing Grace');

  // Nothing that was done here has moved the room: it is still one further.
  const stage = await page.context().newPage();
  await stage.goto('/');
  await expect(stage.locator('#stage')).toContainText('sweet the sound');
});

test('it follows to the next element', async ({ page, request }) => {
  await openTeam(page);
  for (let slide = 0; slide < 40; slide += 1) {
    if ((await current(page).textContent()).includes('Weiß ich den Weg')) break;
    await next(request);
    await page.waitForTimeout(50);
  }
  await expect(current(page)).toContainText('Weiß ich den Weg');
  await expect(page.locator('.team-stage .detail-song-text')).toBeVisible();
});

test('the size is chosen on the device and stays there', async ({ page }) => {
  await openTeam(page);
  const width = async () =>
    (await page.locator('.team-stage .abc-notation-container svg').boundingBox()).height;
  await expect(page.locator('.team-stage .abc-notation-container svg')).toBeVisible();
  const before = await width();
  const larger = page.locator('.team-size button').last();
  for (let press = 0; press < 5; press += 1) await larger.click();
  await expect(page.locator('.team-size-now')).toHaveText('150 %');
  await expect.poll(width).toBeGreaterThan(before * 1.2);

  await page.reload();
  await expect(page.locator('.team-size-now')).toHaveText('150 %');
  // Each way of looking has its own.
  await mode(page, /Folien|Slides/).click();
  await expect(page.locator('.team-size-now')).toHaveText('100 %');
});

test('larger notes are larger on a phone too', async ({ page }) => {
  // The words of a line need the whole width there from the start.
  await page.setViewportSize({ width: 390, height: 844 });
  await openTeam(page);
  const staff = page.locator('.team-stage .abc-notation-container svg');
  await expect(staff).toBeVisible();
  const width = async () => (await staff.boundingBox()).width;
  const before = await width();
  expect(before).toBeLessThanOrEqual(390);
  for (let press = 0; press < 10; press += 1) {
    await page.locator('.team-size button').last().click();
  }
  await expect.poll(width).toBeGreaterThan(before * 1.9);
  // Moved to by scrolling the notes, not the page around them.
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});

test('a slide fits the page', async ({ page }) => {
  await openTeam(page);
  await mode(page, /Folien|Slides/).click();
  const slide = page.locator('.team-slide');
  await expect(slide).toBeVisible();
  for (const viewport of [{ width: 1280, height: 720 }, { width: 390, height: 844 }]) {
    await page.setViewportSize(viewport);
    const outer = await slide.boundingBox();
    const inner = await slide.locator('.presentation').boundingBox();
    expect(Math.abs(outer.width - inner.width)).toBeLessThan(2);
    expect(Math.abs(outer.height - inner.height)).toBeLessThan(2);
    const stage = await page.locator('.team-stage').boundingBox();
    expect(outer.width).toBeLessThanOrEqual(stage.width);
    expect(outer.height).toBeLessThanOrEqual(stage.height);
    expect(outer.width).toBeGreaterThan(stage.width / 2);
  }
});

test('it follows the dark theme', async ({ page }) => {
  await openTeam(page);
  const colours = () =>
    page.locator('.team-view').evaluate((view) => {
      const style = getComputedStyle(view);
      return [style.color, style.backgroundColor];
    });
  await page.emulateMedia({ colorScheme: 'light' });
  const light = await colours();
  await page.emulateMedia({ colorScheme: 'dark' });
  const dark = await colours();
  expect(dark[0]).not.toBe(light[0]);
  expect(dark[1]).not.toBe(light[1]);
});

test('switching it off closes it', async ({ page, request }) => {
  await openTeam(page);
  await teamOff(request);
  await expect(page.locator('.team-view')).toHaveCount(0);
});
