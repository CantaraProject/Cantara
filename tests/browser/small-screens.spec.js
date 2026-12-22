// What happens to a slide with more on it than its screen has room for.
//
// The rule is one rule for every kind of slide, every surface and every size
// of screen: the spoiler is cut to one line, then left out, and what still
// does not fit scrolls — without a scrollbar. So the tests are one set of
// tests, run over all of them.
//
// The slides are `logic::fixtures::crowded_slides`.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openSelection } from './library.js';
import { ADDRESSES, open, show } from './service.js';

const WITH_SPOILER = ['crowded words', 'crowded languages', 'crowded notation'];
const EVERY_KIND = [...WITH_SPOILER, 'crowded title', 'crowded markdown'];

const SCREENS = {
  'a phone held upright': { width: 360, height: 640 },
  'a small phone on its side': { width: 568, height: 320 },
  'a tablet': { width: 768, height: 1024 },
  'a projector': { width: 1920, height: 1080 },
};

/// The slide that is up, measured once the page has settled.
///
/// A few frames, because a slide whose box changed is fitted on the next one.
function measure(stage) {
  return stage.locator('.slide-container').first().evaluate(async (container) => {
    const frame = () => new Promise((done) => requestAnimationFrame(done));
    for (let i = 0; i < 4; i++) await frame();

    // A Markdown slide fills the container and scrolls inside it.
    const scroller = container.querySelector('.markdown-slide') ?? container;
    const box = container.closest('.presentation').getBoundingClientRect();
    const spoiler = container.querySelector('.spoiler-text');
    const line = spoiler && parseFloat(getComputedStyle(spoiler).lineHeight);

    const measured = {
      state: container.dataset.spoiler ?? null,
      tooTall: container.firstElementChild.offsetHeight > container.clientHeight + 1
        || scroller.scrollHeight > scroller.clientHeight + 1,
      hidden: scroller.scrollHeight - scroller.clientHeight,
      scrollbar: getComputedStyle(scroller).scrollbarWidth,
      gutter: scroller.offsetWidth - scroller.clientWidth,
      spoilerLines: spoiler ? Math.round(spoiler.offsetHeight / line) : 0,
      spoilerCut: spoiler ? spoiler.scrollHeight > spoiler.clientHeight + 1 : false,
      insideStage: container.getBoundingClientRect().height <= box.height + 1,
    };

    // The end of the slide can be reached, and so can its beginning. A slide
    // centred in a box it overflows loses its first lines for good.
    scroller.scrollTop = 1e6;
    const last = scroller.lastElementChild.getBoundingClientRect();
    measured.endReached = last.bottom <= scroller.getBoundingClientRect().bottom + 2;
    scroller.scrollTop = 0;
    const first = scroller.firstElementChild.getBoundingClientRect();
    measured.startReached = first.top >= scroller.getBoundingClientRect().top - 1;
    return measured;
  });
}

/// The staff arrives after the slide does, and makes it taller.
async function settled(stage, kind) {
  if (kind === 'crowded notation') {
    await expect(stage.locator('.abc-notation-container svg').first()).toBeAttached();
  }
}

for (const [surface, address] of [
  ['the congregation', ADDRESSES.congregation],
  ['a speaker', ADDRESSES.speaker],
]) {
  for (const kind of EVERY_KIND) {
    test(`${kind}, shown to ${surface}, can be read in full on every screen`, async ({
      page,
      request,
    }) => {
      await show(request, kind);
      const stage = await open(page, address);
      await settled(stage, kind);

      for (const [screen, size] of Object.entries(SCREENS)) {
        await page.setViewportSize(size);
        const slide = await measure(stage);

        expect(slide.insideStage, `${screen}: the slide leaves its stage`).toBe(true);
        expect(slide.scrollbar, `${screen}: a scrollbar shows`).toBe('none');
        expect(slide.gutter, `${screen}: a scrollbar takes up room`).toBe(0);
        expect(slide.startReached, `${screen}: the beginning is out of reach`).toBe(true);
        expect(slide.endReached, `${screen}: the end is out of reach`).toBe(true);

        if (WITH_SPOILER.includes(kind) && slide.tooTall) {
          expect(slide.state, `${screen}: it scrolls and still has a spoiler`).toBe('none');
        }
      }
    });
  }
}

for (const kind of WITH_SPOILER) {
  test(`${kind} gives up its spoiler a step at a time`, async ({ page, request }) => {
    await show(request, kind);
    await page.setViewportSize({ width: 800, height: 1600 });
    const stage = await open(page, ADDRESSES.congregation);
    await settled(stage, kind);

    const lines = kind === 'crowded words' ? 3 : kind === 'crowded languages' ? 4 : 2;
    const seen = [];

    for (let height = 1600; height >= 200; height -= 20) {
      await page.setViewportSize({ width: 800, height });
      const slide = await measure(stage);
      if (seen.at(-1) !== slide.state) seen.push(slide.state);

      if (slide.state === 'full') {
        expect(slide.spoilerLines).toBe(lines);
        expect(slide.tooTall).toBe(false);
      } else if (slide.state === 'line') {
        expect(slide.spoilerLines).toBe(1);
        // There is more than the line shows, which is what the "…" stands for.
        expect(slide.spoilerCut).toBe(true);
        expect(slide.tooTall).toBe(false);
      } else {
        expect(slide.spoilerLines).toBe(0);
      }
    }
    expect(seen).toEqual(['full', 'line', 'none']);

    // And back, for a phone turned upright again.
    await page.setViewportSize({ width: 800, height: 1600 });
    expect((await measure(stage)).state).toBe('full');
  });
}

test('a slide that fits keeps its spoiler and does not move', async ({ page, request }) => {
  await show(request, 'crowded words');
  await page.setViewportSize({ width: 1920, height: 1600 });
  const stage = await open(page, ADDRESSES.congregation);

  const slide = await measure(stage);
  expect(slide.state).toBe('full');
  expect(slide.hidden).toBe(0);
});

for (const kind of ['picture', 'pdf page', 'video']) {
  test(`a ${kind} is fitted to a phone and does not scroll`, async ({ page, request }) => {
    await page.setViewportSize(SCREENS['a phone held upright']);
    await show(request, kind);
    const stage = await open(page, ADDRESSES.congregation);

    expect((await measure(stage)).hidden).toBe(0);
  });
}

test.describe('with a finger', () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 360, height: 640 } });

  test('a slide on a phone is scrolled by dragging it', async ({ page, request }) => {
    await show(request, 'crowded title');
    const stage = await open(page, ADDRESSES.congregation);
    const container = stage.locator('.slide-container');

    const touch = await page.context().newCDPSession(page);
    const finger = (type, ...touchPoints) =>
      touch.send('Input.dispatchTouchEvent', { type, touchPoints });
    await finger('touchStart', { x: 180, y: 500 });
    for (let y = 480; y >= 200; y -= 20) await finger('touchMove', { x: 180, y });
    await finger('touchEnd');

    await expect.poll(() => container.evaluate((e) => e.scrollTop)).toBeGreaterThan(50);
  });
});

test.describe('the presentation page of Cantara itself', () => {
  // The stream above is markup without a program behind it. Here the same
  // slides are drawn by the running application, which loads the script and
  // the stylesheet its own way.
  test.use({ baseURL: WEB, locale: 'en-US' });

  test('gives up the spoiler, then scrolls', async ({ page, context }) => {
    await openSelection(page);
    await page.locator('.selection_item', { hasText: 'Alas' }).first().click();
    const opened = context.waitForEvent('page');
    await page.getByRole('button', { name: /start presentation/i }).click();
    const presentation = await opened;

    await presentation.setViewportSize({ width: 360, height: 1200 });
    await expect(presentation.locator('.headline')).toBeVisible();
    await presentation.locator('.presentation').click({ position: { x: 100, y: 100 } });
    await expect(presentation.locator('.spoiler-text')).toBeVisible();

    const body = presentation.locator('body');
    const seen = [];
    let last;
    for (let height = 1200; height >= 160; height -= 20) {
      await presentation.setViewportSize({ width: 360, height });
      last = await measure(body);
      if (seen.at(-1) !== last.state) seen.push(last.state);
      expect(last.scrollbar).toBe('none');
      expect(last.startReached && last.endReached).toBe(true);
      if (last.state !== 'none') expect(last.tooTall).toBe(false);
    }
    expect(seen).toEqual(['full', 'line', 'none']);
    expect(last.hidden).toBeGreaterThan(0);
  });
});
