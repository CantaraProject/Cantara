// The view Cantara opens with, chosen in the settings.
//
// Which address leads where is covered by the unit tests in
// `components::route_transitions`. Left for a browser: that the choice is kept
// and acted on once per start, and never again while the program runs.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openSelection } from './library.js';

test.use({ baseURL: WEB, locale: 'de-DE' });

const START_VIEW = '#settings-start-view';
const inSelection = async (page) => {
  await expect(page.locator('#export-selection')).toBeVisible();
  await expect(page).not.toHaveURL(/detail/);
};
const inDetail = async (page) => {
  await expect(page).toHaveURL(/\/detail/);
  await expect(page.locator('#export-selection')).toHaveCount(0);
  await expect(page.locator('.selection_item').first()).toBeVisible();
};

async function choose(page, view) {
  await page.goto('/Cantara/settings');
  await page.locator(START_VIEW).selectOption({ label: view });
}

test('it is the selection until another one is chosen', async ({ page }) => {
  await openSelection(page);
  await inSelection(page);

  await page.goto('/Cantara/settings');
  const setting = page.locator(START_VIEW);
  await expect(setting).toHaveValue('selection');
  await expect(setting.locator('option')).toHaveText(['Auswahlansicht', 'Detailansicht']);
  const label = page.locator('#settings-interface label').nth(1);
  await expect(label).toContainText('Standardansicht');
  await expect(label).toContainText('Beim Start von Cantara zu öffnende Ansicht');
});

test('the detail view is opened at every start, and the selection again', async ({ page }) => {
  await choose(page, 'Detailansicht');
  for (let start = 0; start < 2; start += 1) {
    await page.goto('/Cantara/');
    await inDetail(page);
  }
  await page.goto('/Cantara/settings');
  await expect(page.locator(START_VIEW)).toHaveValue('detail');

  await choose(page, 'Auswahlansicht');
  await page.goto('/Cantara/');
  await inSelection(page);
});

test('after the start every way to the selection leads there', async ({ page }) => {
  await choose(page, 'Detailansicht');
  // The program is running already, so choosing it changes nothing yet.
  await page.locator('.bottom-bar button').first().click();
  await inSelection(page);

  await page.goto('/Cantara/');
  await inDetail(page);
  await page.locator('#view-mode-toggle').click();
  await inSelection(page);
  // Long enough for a second redirect to have happened.
  await page.waitForTimeout(500);
  await inSelection(page);
});

test('a link to an element opens it, and the selection is one click away', async ({ page }) => {
  await choose(page, 'Detailansicht');
  await page.goto('/Cantara/');
  await inDetail(page);
  await page.locator('.selection_item').first().click();
  await expect(page).toHaveURL(/\/detail\/.+/);
  const link = page.url();

  await page.goto(link);
  await expect(page.locator('.detail-header')).toBeVisible();
  expect(page.url()).toBe(link);
  await page.locator('#view-mode-toggle').click();
  await inSelection(page);
});
