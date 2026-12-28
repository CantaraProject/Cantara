// The preview of a presentation and the ways to turn its pages: arrows and
// swipes, in the settings, the selection and the console alike.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { swipe, touchDrag } from './gestures.js';
import { openSelection } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

const song = (page, name) =>
  page.locator('.selection_item:not(.selected-item)', { hasText: name }).first();
const position = (preview) => preview.locator('.preview-navigation-position');

/// Swipes there and back, and expects one page each time.
async function turnsByOne(page, preview, counter, drag) {
  await expect(counter).toHaveText(/^\s*1 \/ /);
  await swipe(page, preview, 'left', drag);
  await expect(counter).toHaveText(/^\s*2 \/ /);
  await swipe(page, preview, 'right', drag);
  await expect(counter).toHaveText(/^\s*1 \/ /);
  // Nothing before the first one.
  await swipe(page, preview, 'right', drag);
  await expect(counter).toHaveText(/^\s*1 \/ /);
}

test.describe('with a mouse', () => {
  test('the preview of a chosen element', async ({ page }) => {
    await openSelection(page);
    await song(page, 'Amazing Grace').click();
    await page.locator('.selected-item').click();
    await page.getByRole('button', { name: 'Specific' }).click();
    const preview = page.locator('.presentation-preview');
    await turnsByOne(page, preview, position(preview));

    await preview.hover();
    await preview.locator('.preview-navigation-button').last().click();
    await expect(position(preview)).toHaveText(/^2 \/ /);
    await preview.click({ position: { x: 100, y: 40 } });
    await expect(position(preview)).toHaveText(/^3 \/ /);
  });

  test('the preview in the design editor', async ({ page }) => {
    await page.setViewportSize({ width: 1500, height: 900 });
    await page.goto('/Cantara/settings/design/0');
    const preview = page.locator('.design-preview-pane .presentation-preview');
    await turnsByOne(page, preview, position(preview));
  });

  test('the preview in the console, and the keys without a click', async ({ page, context }) => {
    await openSelection(page);
    await song(page, 'Alas').click();
    const opened = context.waitForEvent('page');
    await page.getByRole('button', { name: /start presentation/i }).click();
    const presentation = await opened;
    await expect(presentation.locator('.headline')).toBeVisible();
    const counter = page.locator('.slide-counter');

    await presentation.keyboard.press('ArrowRight');
    await expect(counter).toHaveText(/^\s*2 \/ /);
    await page.bringToFront();
    await page.keyboard.press('ArrowLeft');
    await turnsByOne(page, page.locator('.presenter-preview'), counter);
  });
});

test.describe('with a finger, on a phone', () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 360, height: 780 } });

  /// The song is chosen, and the panel with its preview is in view.
  async function choose(page) {
    await openSelection(page);
    await song(page, 'Amazing Grace').click();
    await page.locator('.selected-item').click();
    await page.getByRole('button', { name: 'Specific' }).click();
    const preview = page.locator('.presentation-preview');
    await preview.scrollIntoViewIfNeeded();
    await page.waitForTimeout(500);
    return preview;
  }

  test('the preview fits the screen, and a swipe does not leave it', async ({ page }) => {
    const preview = await choose(page);
    const before = await preview.boundingBox();
    expect(before.x).toBeGreaterThanOrEqual(0);
    expect(before.x + before.width).toBeLessThanOrEqual(360);

    await turnsByOne(page, preview, position(preview), touchDrag);
    expect((await preview.boundingBox()).x).toBeCloseTo(before.x, 0);
  });

  test('the switch of the slide timer keeps its shape', async ({ page }) => {
    await choose(page);
    const size = (label) =>
      label.locator('input').evaluate((box) => [box.offsetWidth, box.offsetHeight]);
    const timer = page.locator('label', { hasText: /automatically/i }).first();
    const [width, height] = await size(timer);
    expect(width / height).toBeGreaterThan(1.5);
    expect(width / height).toBeLessThan(2.5);
  });
});
