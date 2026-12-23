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
  await expect(page.locator(NAMES)).toHaveCount(7);
  await expect(page.locator(ADVANCED)).toHaveCount(0);

  await page.locator('#presentation-design-list > *').nth(1).click();
  await expect(page.locator('.presentation-design-actions h6')).toHaveText('Midnight blue');
  await page.locator('.presentation-design-actions button', { hasText: 'Delete' }).click();
  await page.locator('dialog[open] button', { hasText: 'Yes' }).click();
  await expect(page.locator(NAMES)).toHaveCount(6);

  await expect(page.locator(ADD)).toBeHidden();
  await page.locator(`${ADVANCED} summary`).click();
  await page.locator(ADD).click();
  await expect(page.locator(NAMES)).toHaveCount(7);
  await expect(page.locator(NAMES).last()).toHaveText('Midnight blue');
  await expect(page.locator(ADVANCED)).toHaveCount(0);

  await page.reload();
  await expect(page.locator(NAMES)).toHaveCount(7);
});
