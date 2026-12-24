// The settings open at the top and stay there.
//
// The preview of a monitor design draws the presenter console's slide list,
// and that list brings its active slide into view when it appears. Doing so
// has to move the list and nothing else: `scrollIntoView` moves the page
// around the preview as well, and the settings opened somewhere in the middle.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';

test.use({ baseURL: WEB });

/// Where the web build keeps its settings. `logic::settings::SETTINGS_KEY`.
const SETTINGS_KEY = 'cantara-settings';

const DESIGNS = '#presentation-design-list > .presentation-design-selector-item';

/// Opens the settings with a second design: a slide list for a monitor.
///
/// The settings are in local storage only once the program has written them,
/// which duplicating a design makes it do.
async function openWithMonitorDesign(page) {
  await page.goto('/Cantara/settings');
  await expect(page.locator(DESIGNS).first()).toBeVisible();
  await page.locator('.presentation-design-actions button', { hasText: 'Duplicate' }).click();
  await page.waitForFunction((key) => localStorage.getItem(key) !== null, SETTINGS_KEY);

  const stored = JSON.parse(await page.evaluate((key) => localStorage.getItem(key), SETTINGS_KEY));
  const design = stored.presentation_designs[0];
  stored.presentation_designs = [
    design,
    {
      ...design,
      name: 'Monitor',
      presentation_design_settings: {
        Monitor: {
          base: design.presentation_design_settings.Template,
          layout: { SlideList: { context: null } },
          widgets: [],
        },
      },
    },
  ];
  await page.evaluate(
    ([key, value]) => localStorage.setItem(key, value),
    [SETTINGS_KEY, JSON.stringify(stored)],
  );
  await page.reload();
}

test('a monitor design in the list does not scroll the settings to itself', async ({ page }) => {
  await openWithMonitorDesign(page);
  // Attached, not visible: the preview is below the fold, which is the point.
  await expect(page.locator('.monitor-view .presenter-slide-item.active')).toBeAttached();
  // Longer than a smooth scroll takes, so that one under way is seen.
  await page.waitForTimeout(1000);

  expect(await page.locator('main.content').evaluate((main) => main.scrollTop)).toBe(0);
});
