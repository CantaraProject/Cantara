// The running order as a whole: what it says while it is empty, and emptying
// it again. Changing its order is in `selection-reorder.spec.js`.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openSelection } from './library.js';

test.use({ baseURL: WEB });

const ROWS = '#selected-items-list .selected-item';
const EMPTY = '#empty-running-order';
const REMOVE_ALL = '#remove-all-items';

async function withTwoItems(page) {
  await openSelection(page);
  await page.locator('.selection_item').nth(0).click();
  await page.locator('.selection_item').nth(1).click();
  await expect(page.locator(ROWS)).toHaveCount(2);
}

test('an empty running order says how to fill it', async ({ page }) => {
  await openSelection(page);
  await expect(page.locator(EMPTY)).toBeVisible();
  await expect(page.locator(REMOVE_ALL)).toHaveCount(0);

  await page.locator('.selection_item').first().click();
  await expect(page.locator(EMPTY)).toHaveCount(0);
  await expect(page.locator(REMOVE_ALL)).toBeVisible();
});

test('everything can be removed at once, after a question', async ({ page }) => {
  await withTwoItems(page);
  await page.locator(ROWS).first().click();

  await page.locator(REMOVE_ALL).click();
  await page.locator('dialog[open] button', { hasText: 'Cancel' }).click();
  await expect(page.locator(ROWS)).toHaveCount(2);

  await page.locator(REMOVE_ALL).click();
  await page.locator('dialog[open] button', { hasText: 'Yes' }).click();
  await expect(page.locator(ROWS)).toHaveCount(0);
  await expect(page.locator(EMPTY)).toBeVisible();
});

test('the space bar presses the button instead of starting a search', async ({ page }) => {
  await withTwoItems(page);
  await page.locator(REMOVE_ALL).focus();
  await page.keyboard.press('Space');
  await expect(page.locator('dialog[open]')).toBeVisible();
});
