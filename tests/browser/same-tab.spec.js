// The presentation in the tab it was started in, as a page that embeds
// Cantara in a frame asks for it. See `logic::web_address`.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';

test.use({ baseURL: WEB, locale: 'en-US' });

const ADDRESS = '/Cantara/?presentation=same-tab';

/// Starts one song in `cantara`, which is a page or a frame.
async function start(cantara, song) {
  await cantara.locator('.selection_item', { hasText: song }).first().click();
  await cantara.getByRole('button', { name: /start presentation/i }).click();
}

test('a presentation in a frame stays there and can be ended', async ({ page, context }) => {
  await page.route('**/embedding', (route) =>
    route.fulfill({
      contentType: 'text/html',
      body: `<iframe src="${ADDRESS}" style="width: 1200px; height: 680px"></iframe>`,
    }),
  );
  await page.goto('/embedding');
  const frame = page.frameLocator('iframe');
  await start(frame, 'Sei nicht stolz');

  await expect(frame.locator('.slide-container')).toContainText('Sei nicht stolz');
  expect(context.pages()).toHaveLength(1);

  await frame.locator('.presentation').press('Escape');
  await expect(frame.locator('#searchinput')).toBeVisible();
});

test('what an earlier presentation left behind is not shown', async ({ page, context }) => {
  // In two tabs, moved on and never ended.
  await page.goto('/Cantara/');
  const opened = context.waitForEvent('page');
  await start(page, 'Alas');
  const earlier = await opened;
  await earlier.locator('.presentation').click({ position: { x: 100, y: 100 } });
  await expect(page.locator('.slide-counter')).toHaveText(/^\s*2 \/ /);
  await earlier.close();

  await page.goto(ADDRESS);
  await start(page, 'Sei nicht stolz');
  await expect(page.locator('.slide-container')).toContainText('Sei nicht stolz');
  // Longer than a page waits before it looks for the other tab.
  await page.waitForTimeout(1000);
  await expect(page.locator('.slide-container')).toContainText('Sei nicht stolz');
  expect(context.pages()).toHaveLength(1);
});
