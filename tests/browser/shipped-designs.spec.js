// Bringing back the designs Cantara ships with, for somebody whose settings
// are older than they are or who has deleted one.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';

test.use({ baseURL: WEB });

const NAMES = '#presentation-design-list .presentation-title';
const ADVANCED = '#advanced-designs';
const ADD = '#add-shipped-designs';

test('a deleted design can be added again, and is still there after a reload', async ({ page }) => {
  await page.goto('/Cantara/settings');
  await expect(page.locator(NAMES)).toHaveCount(12);
  await expect(page.locator(ADVANCED)).toHaveCount(0);

  await page.locator('#presentation-design-list > *').nth(5).click();
  await expect(page.locator('.presentation-design-actions h6')).toHaveText('Midnight blue');
  await page.locator('.presentation-design-actions button', { hasText: 'Delete' }).click();
  await page.locator('dialog[open] button', { hasText: 'Yes' }).click();
  await expect(page.locator(NAMES)).toHaveCount(11);

  await expect(page.locator(ADD)).toBeHidden();
  await page.locator(`${ADVANCED} summary`).click();
  await page.locator(ADD).click();
  await expect(page.locator(NAMES)).toHaveCount(12);
  await expect(page.locator(NAMES).last()).toHaveText('Midnight blue');
  await expect(page.locator(ADVANCED)).toHaveCount(0);

  await page.reload();
  await expect(page.locator(NAMES)).toHaveCount(12);
});

test('the designs with a picture come before the ones without', async ({ page }) => {
  await page.goto('/Cantara/settings');
  await expect(page.locator(NAMES)).toHaveCount(12);
  const withPicture = () => page.locator('#presentation-design-list > *').evaluateAll((cards) =>
    cards.map((card) => [card, ...card.querySelectorAll('*')].some((node) =>
      getComputedStyle(node).backgroundImage.startsWith('url("data:image/jpeg'))));
  // The first is the default, which has none.
  await expect.poll(async () => (await withPicture()).slice(0, 6))
    .toEqual([false, true, true, true, true, false]);
});

test('the designs with a picture show it, also after a reload', async ({ page }) => {
  await page.goto('/Cantara/settings');
  await expect(page.locator(NAMES)).toHaveCount(12);
  const pictures = () => page.evaluate(() =>
    [...document.querySelectorAll('#presentation-design-list *')]
      .filter((node) => getComputedStyle(node).backgroundImage.startsWith('url("data:image/jpeg')).length);
  await expect.poll(pictures).toBe(4);

  await page.reload();
  await expect.poll(pictures).toBe(4);
});

test('a kind of element can be given a design of its own', async ({ page }) => {
  await page.goto('/Cantara/settings');
  const kinds = page.locator('#designs-by-type select');
  await expect(kinds).toHaveCount(6);
  // Presentation files start out with the design made for them.
  await expect(kinds.nth(3).locator('option:checked')).toHaveText('Black without borders');
  await expect(kinds.nth(4).locator('option:checked')).toHaveText(/^General default/);

  await kinds.nth(4).selectOption({ label: 'Daylight' });
  await page.reload();
  await expect(kinds.nth(4).locator('option:checked')).toHaveText('Daylight');
  await expect(kinds.nth(0).locator('option:checked')).toHaveText(/^General default/);

  // Without its design the kind follows the general one again.
  await page.locator('#presentation-design-list > *').nth(9).click();
  await expect(page.locator('.presentation-design-actions h6')).toHaveText('Daylight');
  await page.locator('.presentation-design-actions button', { hasText: 'Delete' }).click();
  await page.locator('dialog[open] button', { hasText: 'Yes' }).click();
  await expect(kinds.nth(4).locator('option:checked')).toHaveText(/^General default/);
  await expect(kinds.nth(3).locator('option:checked')).toHaveText('Black without borders');
});
