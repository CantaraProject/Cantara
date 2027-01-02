// A PowerPoint and an OpenDocument presentation in the application itself:
// shown in one tab and led from another, and exported to PowerPoint.

import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { WEB } from '../../playwright.config.js';
import { openLibrary, openSelection, search } from './library.js';

// What PptxGenJS itself writes with, so it is always there.
const JSZip = createRequire(createRequire(__filename).resolve('pptxgenjs'))('jszip');

test.use({ baseURL: WEB, locale: 'en-US' });

/// Goes to the presentations in the list, and takes one.
async function takeAnimated(page, format) {
  await page.locator('.selection-sidebar-item').nth(3).click();
  // The two fixtures have the same name but for the ending, which the list
  // leaves out; the PowerPoint file comes second.
  const found = page.locator('.selection_item', { hasText: 'Animated' });
  await expect(found).toHaveCount(2);
  await found.nth(format === 'odp' ? 0 : 1).click();
}

const next = (presentation) =>
  presentation.locator('.presentation').click({ position: { x: 100, y: 100 } });

const up = (presentation) => presentation.locator('.office-page').first();

async function at(presentation, page, step) {
  await expect(up(presentation)).toHaveAttribute('data-page', String(page));
  await expect(up(presentation)).toHaveAttribute('data-step', String(step));
  await expect(up(presentation)).toHaveAttribute('data-drawn', '');
}

for (const format of ['odp', 'pptx']) {
  test(`${format}: next plays the effects first and then turns the page`, async ({ page, context }) => {
    await openSelection(page);
    await takeAnimated(page, format);
    const opened = context.waitForEvent('page');
    await page.getByRole('button', { name: /start presentation/i }).click();
    const presentation = await opened;
    await expect(up(presentation)).toHaveAttribute('data-office', new RegExp(`\\.${format}$`));

    await at(presentation, 1, 0);
    for (const [number, step] of [[2, 0], [2, 1], [2, 2], [2, 3], [3, 0]]) {
      await next(presentation);
      await at(presentation, number, step);
    }

    // The console in the first tab has come along, and leads back.
    await expect(page.locator('.slide-counter')).toHaveText(/^\s*3 \/ 4/);
    await page.getByRole('button', { name: 'Previous', exact: true }).click();
    await at(presentation, 2, 3);
    await expect(page.locator('.slide-counter')).toHaveText(/^\s*2 \/ 4/);
  });
}

// The preview in the console and the console around it both take the keys.
// Together they went two steps at a time, past every other effect.
test('every key goes through the effects one by one, wherever it is pressed', async ({ page, context }) => {
  await openSelection(page);
  await takeAnimated(page, 'pptx');
  const opened = context.waitForEvent('page');
  await page.getByRole('button', { name: /start presentation/i }).click();
  const presentation = await opened;
  // Both, because the two tabs tell each other where they are: a key pressed
  // in one that has not heard of the last step yet would start from there.
  const preview = page.locator('.presenter-console .presentation').first();
  const bothAt = async ([number, step]) => {
    for (const shown of [presentation.locator('.presentation'), preview]) {
      await expect(shown.locator('.office-page').first()).toHaveAttribute('data-page', String(number));
      await expect(shown.locator('.office-page').first()).toHaveAttribute('data-step', String(step));
    }
  };
  await bothAt([1, 0]);

  const steps = [[1, 0], [2, 0], [2, 1], [2, 2], [2, 3], [3, 0]];
  for (const [where, view] of [
    ['the presentation', presentation.locator('.presentation')],
    ['the preview in the console', preview],
    ['the console', page.locator('.presenter-console')],
  ]) {
    await test.step(where, async () => {
      const forward = ['ArrowRight', 'Space', 'PageDown', 'Enter', 'ArrowDown'];
      for (const [index, key] of forward.entries()) {
        await view.press(key);
        await bothAt(steps[index + 1]);
      }
      const back = ['ArrowLeft', 'PageUp', 'ArrowUp', 'ArrowLeft', 'PageUp'];
      for (const [index, key] of back.entries()) {
        await view.press(key);
        await bothAt(steps[steps.length - 2 - index]);
      }
    });
  }

  // On a button, Enter presses that and nothing else.
  await page.getByRole('button', { name: 'Next', exact: true }).press('Enter');
  await bothAt([2, 0]);
  await page.waitForTimeout(300);
  await bothAt([2, 0]);
});

// The page's element stays from step to step, and so did what the step before
// had said about it: what comes in was hidden until somebody came from behind.
test('a step looks the same whichever way it was come to', async ({ page, context }) => {
  await openSelection(page);
  await takeAnimated(page, 'pptx');
  const opened = context.waitForEvent('page');
  await page.getByRole('button', { name: /start presentation/i }).click();
  const presentation = await opened;
  const look = () => up(presentation).evaluate(async (shown) => {
    const layers = [...shown.querySelectorAll('canvas')];
    await Promise.all(layers.flatMap((layer) => layer.getAnimations()).map((one) => one.finished));
    return layers.map((layer) => {
      const { visibility, opacity, translate, rotate, scale } = getComputedStyle(layer);
      return [visibility, opacity, translate, rotate, scale]
        .map((value) => value.replace(/^(none|0deg|0%( 0%)?|0px( 0px)?|1( 1)?)$/, '-')).join(' ');
    });
  });

  await at(presentation, 1, 0);
  const steps = [[2, 0], [2, 1], [2, 2], [2, 3]];
  const forward = [];
  for (const [number, step] of steps) {
    await next(presentation);
    await at(presentation, number, step);
    forward.push(await look());
  }
  const hidden = (layers) => layers.filter((layer) => layer.startsWith('hidden')).length;
  expect(hidden(forward[0])).toBeGreaterThan(0);
  expect(hidden(forward[3])).toBeLessThan(hidden(forward[0]));

  await next(presentation);
  await at(presentation, 3, 0);
  for (const [index, [number, step]] of [...steps.entries()].reverse()) {
    await presentation.locator('.presentation').press('ArrowLeft');
    await at(presentation, number, step);
    expect(await look(), `page ${number}, step ${step}`).toEqual(forward[index]);
  }
});

// A large window takes longer to draw a page than somebody takes to go on.
// What was up last stays there until something else can be seen: it used to
// make way for a page that was empty as well, and the screen was black.
test('the screen is never empty, however late a page is drawn', async ({ page, context }) => {
  await openSelection(page);
  await takeAnimated(page, 'pptx');
  const opened = context.waitForEvent('page');
  await page.getByRole('button', { name: /start presentation/i }).click();
  const presentation = await opened;
  await at(presentation, 1, 0);

  // Every page takes its time from now on, and does not succeed at first.
  await presentation.evaluate(() => {
    const draw = window.cantaraOffice.draw;
    const failed = new Set();
    window.cantaraOffice.draw = async (id, next) => {
      await new Promise((resolve) => setTimeout(resolve, 700));
      if (!failed.has(id)) {
        failed.add(id);
        return { drawn: false, error: 'not this time' };
      }
      return draw(id, next);
    };
    window.emptyFrames = 0;
    (function look() {
      if (!document.querySelector('.office-page[data-drawn]')) window.emptyFrames += 1;
      requestAnimationFrame(look);
    })();
  });
  for (const [number, step] of [[2, 0], [2, 1], [2, 2], [2, 3], [3, 0], [3, 1]]) {
    await next(presentation);
    await expect(up(presentation)).toHaveAttribute('data-page', String(number));
    await expect(up(presentation)).toHaveAttribute('data-step', String(step));
  }
  await expect(up(presentation)).not.toHaveAttribute('data-drawn');
  await expect(presentation.locator('.office-page[data-drawn]')).toHaveAttribute('data-page', '1');

  await at(presentation, 3, 1);
  await expect(presentation.locator('.office-page')).toHaveCount(1);
  expect(await presentation.evaluate(() => window.emptyFrames)).toBe(0);
});

test('a presentation is found by its words and shown in the library', async ({ page }) => {
  await openLibrary(page);
  await search(page, 'thanksgiving');
  await page.locator('.search-result-title', { hasText: 'Animated' }).first().click();
  await expect(page.locator('.office-scroll-page canvas').first()).toBeVisible();
  await expect
    .poll(() => page.locator('.office-scroll-page canvas').first().evaluate((canvas) => canvas.width))
    .toBeGreaterThan(300);
});

test('the PowerPoint export takes the slides over as they are', async ({ page }, testInfo) => {
  await openSelection(page);
  await page.locator('.selection_item', { hasText: 'Alas' }).first().click();
  await takeAnimated(page, 'pptx');
  await page.getByRole('button', { name: /^export/i }).first().click();
  await page.locator('.export-menu-modal').getByText('PowerPoint', { exact: true }).click();
  const download = page.waitForEvent('download');
  await page.locator('.export-menu-actions').getByRole('button').last().click();
  const file = path.join(testInfo.outputDir, 'export.pptx');
  await (await download).saveAs(file);

  const deck = await JSZip.loadAsync(readFileSync(file));
  const names = Object.keys(deck.files).filter((name) => /^ppt\/slides\/slide\d+\.xml$/.test(name));
  const slides = await Promise.all(names.map((name) => deck.file(name).async('string')));

  const title = slides.filter((slide) => slide.includes('Harvest Festival'));
  expect(title, 'the text is text and not a picture of it').toHaveLength(1);
  expect(slides.some((slide) => slide.includes('did my Savior'))).toBe(true);
  // Two of the pages of the original have effects.
  expect(slides.filter((slide) => slide.includes('<p:timing')).length).toBeGreaterThanOrEqual(2);
  // One slide for each page, whatever happens on it.
  const listed = (await deck.file('ppt/presentation.xml').async('string')).match(/<p:sldId /g);
  expect(listed).toHaveLength(names.length);
});
