// The presentation in one tab and the presenter console in another.
//
// The two tell each other of every change through the browser's storage, and
// look there a few times a second. What they find may be from before the last
// click, and used to undo it. Which state is the newer one is decided by
// `logic::sync` and tested there; these tests are about two real tabs, with
// the delays they have.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openSelection } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

/// Starts a song of 25 slides. The console stays in the tab it was started
/// from, the presentation opens in a new one.
async function startPresentation(page, context) {
  await openSelection(page);
  await page.locator('.selection_item', { hasText: 'Alas' }).first().click();
  const opened = context.waitForEvent('page');
  await page.getByRole('button', { name: /start presentation/i }).click();
  const presentation = await opened;
  await expect(presentation.locator('.headline')).toBeVisible();
  return presentation;
}

/// The number of the slide the console is at. The presentation does not show
/// one, so `slidesDrawn` tells what it has been through.
const consoleAt = (page, number) =>
  expect(page.locator('.slide-counter')).toHaveText(new RegExp(`^\\s*${number} / `));

const words = (presentation) => presentation.locator('.slide-container').last().innerText();

/// Counts every slide the presentation draws from now on.
async function countSlides(presentation) {
  await presentation.evaluate(() => {
    globalThis.slidesDrawn = 0;
    new MutationObserver((records) => {
      for (const { addedNodes } of records) {
        for (const node of addedNodes) {
          if (node.nodeType === 1 && node.matches('.slide-container')) globalThis.slidesDrawn++;
        }
      }
    }).observe(document.documentElement, { childList: true, subtree: true });
  });
}

const slidesDrawn = (presentation) => presentation.evaluate(() => globalThis.slidesDrawn);

/// Longer than either tab waits before it looks again, a slowed-down
/// background tab included.
const SETTLED = 1500;

const next = (presentation) =>
  presentation.locator('.presentation').click({ position: { x: 100, y: 100 } });

test('a click right after the start is not undone', async ({ page, context }) => {
  const presentation = await startPresentation(page, context);
  await countSlides(presentation);
  await next(presentation);
  await presentation.waitForTimeout(SETTLED);

  await expect(presentation.locator('.slide-container')).toContainText('Alas! and did my Savior');
  expect(await slidesDrawn(presentation)).toBe(1);
  await consoleAt(page, 2);
});

for (const gap of [50, 100, 250]) {
  test(`clicks ${gap} ms apart each move on one slide`, async ({ page, context }) => {
    const presentation = await startPresentation(page, context);
    await countSlides(presentation);
    for (let i = 0; i < 8; i++) {
      await presentation.mouse.click(100, 100);
      await presentation.waitForTimeout(gap);
    }
    await presentation.waitForTimeout(SETTLED);

    expect(await slidesDrawn(presentation)).toBe(8);
    await consoleAt(page, 9);
  });
}

test('the console moves the presentation, and the presentation the console', async ({
  page,
  context,
}) => {
  const presentation = await startPresentation(page, context);
  const title = await words(presentation);

  await page.getByRole('button', { name: 'Next', exact: true }).click();
  await expect(presentation.locator('.slide-container')).toContainText('Alas! and did my Savior');
  await next(presentation);
  await consoleAt(page, 3);
  await page.getByRole('button', { name: 'Previous', exact: true }).click();
  await page.getByRole('button', { name: 'Previous', exact: true }).click();
  await consoleAt(page, 1);
  await expect.poll(() => words(presentation)).toBe(title);
});

test('a reloaded presentation carries on at its slide', async ({ page, context }) => {
  const presentation = await startPresentation(page, context);
  await next(presentation);
  await next(presentation);
  await consoleAt(page, 3);
  const before = await words(presentation);

  await presentation.reload();
  await expect.poll(() => words(presentation)).toBe(before);
  await presentation.waitForTimeout(SETTLED);
  await consoleAt(page, 3);

  await next(presentation);
  await consoleAt(page, 4);
});

test('changing the running order leaves the presentation at its slide', async ({
  page,
  context,
}) => {
  const presentation = await startPresentation(page, context);
  await next(presentation);
  await next(presentation);
  await consoleAt(page, 3);
  const before = await words(presentation);

  await page.getByRole('button', { name: /edit selection/i }).click();
  await page.locator('.selection_item', { hasText: 'Sei nicht stolz' }).first().click();
  await page
    .getByRole('contentinfo')
    .getByRole('button', { name: /update presentation/i })
    .click();

  await expect(page.locator('.jump-sidebar').first()).toContainText('Sei nicht stolz');
  // Lines of text, not Pico's filled buttons: the list has its stylesheet.
  await expect(page.locator('.jump-sidebar-entry:not(.active)').first()).toHaveCSS(
    'background-color',
    'rgba(0, 0, 0, 0)',
  );
  await consoleAt(page, 3);
  await presentation.waitForTimeout(SETTLED);
  expect(await words(presentation)).toBe(before);

  // The new song reaches the other tab too.
  await page.locator('.jump-sidebar').first().getByText('Sei nicht stolz').click();
  await expect(presentation.locator('.slide-container')).toContainText('Sei nicht stolz');
});
