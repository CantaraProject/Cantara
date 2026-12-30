// The language of the user interface, chosen in the settings.
//
// Which language is spoken for which system, and that every translation is
// complete, is covered by the unit tests in `logic::translations`. Left for a
// browser: that the choice changes the page that is open, that it is still
// there after a reload, and that a language written from right to left turns
// the page around without turning the slides around.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';

test.use({ baseURL: WEB, locale: 'en-GB' });

const LANGUAGE = '#settings-language';

test('it follows the system until another one is chosen', async ({ page }) => {
  await page.goto('/Cantara/settings');
  const language = page.locator(LANGUAGE);
  await expect(language).toHaveValue('');
  await expect(language.locator('option').first()).toHaveText('Automatic (use system setting)');
  await expect(page.locator('html')).toHaveAttribute('lang', 'en');

  await language.selectOption({ label: 'Français' });
  await expect(page.locator('html')).toHaveAttribute('lang', 'fr');
  await expect(page.locator('#settings-interface')).toContainText('Langue');

  await page.reload();
  await expect(language).toHaveValue('fr');
  await expect(page.locator('html')).toHaveAttribute('lang', 'fr');

  await language.selectOption('');
  await expect(page.locator('html')).toHaveAttribute('lang', 'en');
  await expect(page.locator('#settings-interface')).toContainText('Language');
});

test('the section stands before the last one', async ({ page }) => {
  await page.goto('/Cantara/settings');
  await expect(page.locator(LANGUAGE)).toBeVisible();

  const entries = await page.locator('.jump-sidebar-entry').allInnerTexts();
  expect(entries.at(-2)).toContain('User interface');
});

test('a language written from right to left turns the page around, not the slides', async ({
  page,
}) => {
  await page.goto('/Cantara/settings');
  await page.locator(LANGUAGE).selectOption('ar');
  await expect(page.locator('html')).toHaveAttribute('dir', 'rtl');

  const list = await page.locator('.jump-sidebar').boundingBox();
  const form = await page.locator(LANGUAGE).boundingBox();
  expect(list.x).toBeGreaterThan(form.x);

  const slide = page.locator('.presentation-preview-slide').first();
  await expect(slide).toHaveCSS('direction', 'ltr');
  // Nothing sticks out at the side, here or where the songs are chosen.
  const overflow = () => page.evaluate(
    () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
  );
  expect(await overflow()).toBe(0);
  await page.goto('/Cantara/');
  await expect(page.locator('.selection_item').first()).toBeVisible();
  expect(await overflow()).toBe(0);
  await page.goto('/Cantara/settings');

  await page.locator(LANGUAGE).selectOption('he');
  await expect(page.locator('html')).toHaveAttribute('dir', 'rtl');
  await page.locator(LANGUAGE).selectOption('de');
  await expect(page.locator('html')).toHaveAttribute('dir', 'ltr');
});
