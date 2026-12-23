// How a design sets text: where words and lines divide. The markup tests say the settings reach the
// slide; what they do to it is the browser's to say.

import { test, expect } from '@playwright/test';
import { show, next, open, ADDRESSES } from './service.js';

test.use({ viewport: { width: 1920, height: 1080 } });

const service = async (page, request, name, slide = 0) => {
  await show(request, name);
  for (let moved = 0; moved < slide; moved++) await next(request);
  return open(page, ADDRESSES.congregation);
};

test('justified words are divided where their language allows', async ({ page, request }) => {
  // Too narrow for the longest word.
  await page.setViewportSize({ width: 420, height: 900 });
  const stage = await service(page, request, 'justified verse', 1);
  const verse = stage.locator('.main-content p');
  await expect(verse).toHaveAttribute('lang', 'de');
  await expect(verse).toContainText('Barm\u00adher\u00adzig\u00adkeit');
  const { client, scroll } = await verse.evaluate((element) => ({
    client: element.clientWidth,
    scroll: element.scrollWidth,
  }));
  expect(scroll).toBeLessThanOrEqual(client);
});
