// What happens to a slide with more on it than its screen has room for.
//
// The rule is one rule for every kind of slide, every surface and every size
// of screen: the spoiler is cut to one line, then left out, and what still
// does not fit scrolls — without a scrollbar. So the tests are one set of
// tests, run over all of them.
//
// Before that, type and margins are made smaller on a small screen. Those tests
// come last, with a design of large type and wide margins.
//
// The slides are `logic::fixtures::crowded_slides` and `typeset_slides`.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openSelection } from './library.js';
import { ADDRESSES, next, open, show } from './service.js';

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
    const shrink = async (width) => {
      const seen = [];
      let last;
      for (let height = 1200; height >= 160; height -= 20) {
        await presentation.setViewportSize({ width, height });
        last = await measure(body);
        if (seen.at(-1) !== last.state) seen.push(last.state);
        expect(last.scrollbar).toBe('none');
        expect(last.startReached && last.endReached).toBe(true);
        if (last.state !== 'none') expect(last.tooTall).toBe(false);
      }
      return { seen, last };
    };

    // On a phone the type becomes smaller as well, which can make room for the
    // spoiler again. The order is that of a screen too wide to be a small one.
    expect((await shrink(360)).seen[0]).toBe('full');
    const { seen, last } = await shrink(1100);
    expect(seen).toEqual(['full', 'line', 'none']);
    expect(last.hidden).toBeGreaterThan(0);
  });
});

test.describe('large type and wide margins', () => {
  // As the design has them, in pixels.
  const DESIGNED = { words: 64, spoiler: 40, meta: 20, x: 96, y: 48 };

  const sizes = (stage) =>
    stage.locator('.presentation').first().evaluate(async (presentation) => {
      const frame = () => new Promise((done) => requestAnimationFrame(done));
      for (let i = 0; i < 4; i++) await frame();
      const type = (selector) =>
        parseFloat(getComputedStyle(presentation.querySelector(selector)).fontSize);
      const own = getComputedStyle(presentation);
      return {
        words: type('.main-content p'),
        spoiler: type('.spoiler-text'),
        meta: type('.slide-meta-corner'),
        x: parseFloat(own.paddingLeft),
        y: parseFloat(own.paddingTop),
      };
    });

  for (const [screen, size, words] of [
    ['a phone held upright', { width: 412, height: 780 }, 412 / 16],
    ['a small phone', { width: 320, height: 568 }, 20],
    ['a phone on its side', { width: 844, height: 390 }, 390 / 11],
    ['a narrow window', { width: 360, height: 1200 }, 360 / 16],
  ]) {
    test(`are smaller on ${screen}`, async ({ page, request }) => {
      await page.setViewportSize(size);
      await show(request, 'large verse');
      const seen = await sizes(await open(page, ADDRESSES.congregation));

      expect(seen.words).toBeCloseTo(words, 0);
      expect(seen.spoiler / seen.words).toBeCloseTo(DESIGNED.spoiler / DESIGNED.words, 1);
      // In proportion, unless that would be too small to read.
      const meta = (seen.words * DESIGNED.meta) / DESIGNED.words;
      expect(seen.meta).toBeCloseTo(Math.max(12, meta), 0);
      expect(seen.x).toBeLessThanOrEqual(size.width * 0.05 + 1);
      expect(seen.y).toBeLessThanOrEqual(size.height * 0.05 + 1);
    });
  }

  for (const [screen, size] of [
    ['a tablet', { width: 768, height: 1024 }],
    ['an old projector', { width: 800, height: 600 }],
    ['a projector', { width: 1920, height: 1080 }],
    ['a strip of LEDs', { width: 1920, height: 300 }],
  ]) {
    test(`are as designed on ${screen}`, async ({ page, request }) => {
      await page.setViewportSize(size);
      await show(request, 'large verse');
      const seen = await sizes(await open(page, ADDRESSES.congregation));
      for (const [what, designed] of Object.entries(DESIGNED)) {
        expect(seen[what], what).toBeCloseTo(designed, 1);
      }
    });
  }

  test('leave the lines of a song whole on a phone', async ({ page, request }) => {
    await page.setViewportSize({ width: 412, height: 780 });
    await show(request, 'large verse');
    const stage = await open(page, ADDRESSES.congregation);
    await sizes(stage);
    const lines = await stage.locator('.main-content p').evaluate((verse) =>
      Math.round(verse.offsetHeight / parseFloat(getComputedStyle(verse).lineHeight)));
    expect(lines).toBe(4);
  });

  test('do not change between slides, and follow the phone when it is turned', async ({
    page,
    request,
  }) => {
    await page.setViewportSize({ width: 412, height: 780 });
    await show(request, 'large verse');
    const stage = await open(page, ADDRESSES.congregation);
    const upright = await sizes(stage);

    await page.setViewportSize({ width: 780, height: 412 });
    expect((await sizes(stage)).words).toBeGreaterThan(upright.words);
    await page.setViewportSize({ width: 412, height: 780 });
    expect(await sizes(stage)).toEqual(upright);

    await next(request);
    const title = stage.locator('.headline p').first();
    await expect(title).toBeVisible();
    // This title is as large as the words.
    await expect
      .poll(() => title.evaluate((e) => parseFloat(getComputedStyle(e).fontSize)))
      .toBeCloseTo(upright.words, 1);
  });

  test('stay as they are on a monitor, which shows the slide as a picture', async ({
    page,
    request,
  }) => {
    await page.setViewportSize({ width: 412, height: 780 });
    await show(request, 'large verse');
    const stage = await open(page, ADDRESSES.speaker);
    // The design of this address is the default one: 32 points, 20 pixels.
    const seen = await sizes(stage);
    expect(seen.words).toBeCloseTo((32 * 4) / 3, 1);
    expect(seen.x).toBeCloseTo(20, 1);
  });
});
