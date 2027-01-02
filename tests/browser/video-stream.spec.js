// A video on the page a phone in the congregation opens, with a file that is
// really played.
//
// The harness has no window that plays the video, so `/video` says in its
// place where the video stands.

import { test, expect } from '@playwright/test';
import { show, next, open, ADDRESSES } from './service.js';
import { CONTROL } from '../../playwright.config.js';

const stands = async (request, at, playing) =>
  expect((await request.get(`${CONTROL}/video?at=${at}&playing=${playing ? 'yes' : 'no'}`)).ok()).toBeTruthy();

const film = (page) =>
  page.locator('#stage video').evaluate((video) => ({
    at: video.currentTime,
    paused: video.paused,
    width: video.videoWidth,
    src: video.currentSrc,
  }));

test('a video starts by itself', async ({ page, request }) => {
  await show(request, 'film');
  await stands(request, 0, true);
  await open(page, ADDRESSES.congregation);
  await expect.poll(async () => (await film(page)).at).toBeGreaterThan(0);
  expect((await film(page)).width).toBe(320);
  expect((await film(page)).paused).toBe(false);
});

test('whoever joins while it plays sees what the room sees', async ({ page, request }) => {
  await show(request, 'film');
  await stands(request, 12, true);
  await open(page, ADDRESSES.congregation);
  await expect.poll(async () => (await film(page)).at).toBeGreaterThan(12);
});

test('a paused video stays where it is when the page is loaded again', async ({ page, request }) => {
  await show(request, 'film');
  await stands(request, 3, true);
  await open(page, ADDRESSES.congregation);
  await expect.poll(async () => (await film(page)).at).toBeGreaterThan(3);
  await stands(request, 7.4, false);
  await expect.poll(async () => (await film(page)).paused).toBe(true);
  await expect.poll(async () => (await film(page)).at).toBeCloseTo(7.4, 1);

  for (let time = 0; time < 2; time++) {
    await page.reload();
    await expect.poll(async () => (await film(page)).width).toBe(320);
    await page.waitForTimeout(1500);
    const now = await film(page);
    expect(now.paused).toBe(true);
    expect(now.at).toBeCloseTo(7.4, 1);
  }

  await stands(request, 7.4, true);
  await expect.poll(async () => (await film(page)).at).toBeGreaterThan(7.6);
});

test('the next video takes the place of the one before', async ({ page, request }) => {
  await show(request, 'film');
  await stands(request, 9, true);
  await open(page, ADDRESSES.congregation);
  await expect.poll(async () => (await film(page)).at).toBeGreaterThan(9);
  const first = (await film(page)).src;

  await next(request);
  await expect.poll(async () => (await film(page)).src).not.toBe(first);
  // And it does not begin where the other one was.
  await page.waitForTimeout(700);
  const now = await film(page);
  expect(now.at).toBeGreaterThan(0);
  expect(now.at).toBeLessThan(3);
});

test('a video that is to be started by hand waits', async ({ page, request }) => {
  await show(request, 'film');
  await next(request);
  await next(request);
  await open(page, ADDRESSES.congregation);
  await expect.poll(async () => (await film(page)).width).toBe(320);
  await page.waitForTimeout(1000);
  expect((await film(page)).paused).toBe(true);
  expect((await film(page)).at).toBe(0);
});
