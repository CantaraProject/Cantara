// The pages of a PowerPoint presentation, with what happens on them, as
// somebody in the congregation sees them on a phone.
//
// The markup comes from Cantara and says what each step does. What only a
// browser can show is whether it happens: that an effect plays when the
// operator goes on, that the page is not built anew for it, and that going back
// shows what was there before.

import { test, expect } from '@playwright/test';
import { show, next, previous, open, ADDRESSES } from './service.js';

const PAGE = '.office-page';

/// The page that is up, and what it is made of.
const page_up = (stage) =>
  stage.locator(PAGE).first().evaluate((page) => ({
    number: page.dataset.page,
    step: page.dataset.step,
    drawn: page.hasAttribute('data-drawn'),
    layers: Array.from(page.querySelectorAll('[data-layer]')).map((layer) => ({
      loaded: layer.naturalWidth > 0,
      visible: getComputedStyle(layer).visibility === 'visible',
      animated: layer.getAnimations().length > 0,
    })),
  }));

/// Waits until everything that moves has come to rest, and says what is to be
/// seen then.
async function at_rest(stage) {
  await expect
    .poll(() =>
      stage.locator(PAGE).evaluateAll((pages) =>
        pages.length === 1 &&
        pages[0].hasAttribute('data-drawn') &&
        pages[0]
          .getAnimations({ subtree: true })
          .every((animation) => animation.playState === 'finished'),
      ),
      { timeout: 15000 },
    )
    .toBe(true);
  const { layers } = await page_up(stage);
  return layers.filter((layer) => layer.visible).length;
}

const step = (stage, number) =>
  expect(stage.locator(PAGE).first()).toHaveAttribute('data-step', String(number));

test('the page arrives with a picture for each of its layers', async ({ page, request }) => {
  await show(request, 'presentation');
  const stage = await open(page, ADDRESSES.congregation);

  await expect(stage.locator('canvas')).toHaveCount(0);
  await expect(stage.locator(PAGE)).toHaveAttribute('data-drawn', '');
  const { layers } = await page_up(stage);
  expect(layers.length).toBeGreaterThan(3);
  expect(layers.every((layer) => layer.loaded)).toBe(true);

  // As large as the screen allows, in its own proportions.
  const box = await stage.locator('.office-slide').boundingBox();
  const screen = page.viewportSize();
  expect(box.width / box.height).toBeCloseTo(16 / 9, 1);
  expect(Math.min(screen.width - box.width, screen.height - box.height)).toBeLessThan(80);
});

test('every "next" plays the next effect, and the last one turns the page', async ({
  page,
  request,
}) => {
  await show(request, 'presentation');
  const stage = await open(page, ADDRESSES.congregation);
  let seen = await at_rest(stage);

  // The element has to stay: an effect starts from what is on the screen.
  await stage.locator(PAGE).evaluate((element) => { element.marked = true; });
  for (const number of [1, 2, 3]) {
    await next(request);
    await step(stage, number);
    const { layers } = await page_up(stage);
    expect(layers.some((layer) => layer.animated), `step ${number} plays`).toBe(true);
    const now = await at_rest(stage);
    expect(now, `step ${number} changes what is seen`).not.toBe(seen);
    seen = now;
  }
  expect(await stage.locator(PAGE).evaluate((element) => element.marked)).toBe(true);

  await next(request);
  await expect(stage.locator(PAGE).first()).toHaveAttribute('data-page', '3');
  await at_rest(stage);
  await expect(stage.locator(PAGE)).toHaveCount(1);
});

test('going back undoes a step and plays nothing', async ({ page, request }) => {
  await show(request, 'presentation');
  const stage = await open(page, ADDRESSES.congregation);
  const before = await at_rest(stage);
  await next(request);
  await step(stage, 1);
  await at_rest(stage);

  await previous(request);
  await step(stage, 0);
  const { layers } = await page_up(stage);
  expect(layers.some((layer) => layer.animated)).toBe(false);
  expect(await at_rest(stage)).toBe(before);
});

test('going back over a page shows it with everything on it', async ({ page, request }) => {
  await show(request, 'presentation');
  const stage = await open(page, ADDRESSES.congregation);
  for (const number of [1, 2, 3]) {
    await next(request);
    await step(stage, number);
  }
  const whole = await at_rest(stage);
  await next(request);
  await expect(stage.locator(PAGE).first()).toHaveAttribute('data-page', '3');
  await at_rest(stage);

  await previous(request);
  await expect(stage.locator(PAGE).first()).toHaveAttribute('data-page', '2');
  await step(stage, 3);
  expect(await at_rest(stage)).toBe(whole);
});

test('somebody who joins late sees the page as it stands', async ({ page, request, browser }) => {
  await show(request, 'presentation');
  const early = await open(page, ADDRESSES.congregation);
  await next(request);
  await next(request);
  await step(early, 2);
  const seen = await at_rest(early);

  const other = await browser.newPage();
  const late = await open(other, ADDRESSES.congregation);
  await step(late, 2);
  const { layers } = await page_up(late);
  expect(layers.some((layer) => layer.animated)).toBe(false);
  expect(await at_rest(late)).toBe(seen);
  await other.close();
});

test('a stage monitor shows the page that is up and what comes next', async ({ page, request }) => {
  await show(request, 'presentation');
  const stage = await open(page, ADDRESSES.speaker);

  for (const place of ['.monitor-speaker-current', '.monitor-speaker-next']) {
    await expect(stage.locator(`${place} ${PAGE}`)).toHaveAttribute('data-drawn', '');
  }
  await expect(stage.locator(`.monitor-speaker-next ${PAGE}`)).toHaveAttribute('data-step', '1');
  await next(request);
  await expect(stage.locator(`.monitor-speaker-next ${PAGE}`)).toHaveAttribute('data-step', '2');
});
