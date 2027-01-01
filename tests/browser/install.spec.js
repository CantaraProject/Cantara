// Installing the web build as a program of its own.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openSelection } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

test('the browser finds nothing that keeps it from installing Cantara', async ({ page, context }) => {
  await openSelection(page);
  const address = await page.locator('link[rel="manifest"]').getAttribute('href');
  expect(address).toBe('/Cantara/manifest.webmanifest');

  const browser = await context.newCDPSession(page);
  const { errors, url } = await browser.send('Page.getAppManifest');
  expect(url).toBe(`${WEB}/Cantara/manifest.webmanifest`);
  expect(errors).toEqual([]);
  const { installabilityErrors } = await browser.send('Page.getInstallabilityErrors');
  // A context of a test counts as a private window, which installs nothing.
  expect(installabilityErrors.map((error) => error.errorId).filter((id) => id !== 'in-incognito'))
    .toEqual([]);

  const manifest = await (await page.request.get(address)).json();
  for (const icon of manifest.icons) {
    const answer = await page.request.get(new URL(icon.src, url).href);
    expect(answer.headers()['content-type']).toBe('image/png');
  }
});

test('the settings offer it once the browser does', async ({ page }) => {
  await openSelection(page);
  await page.goto('/Cantara/settings');
  await expect(page.locator('#settings-interface')).toBeVisible();
  await expect(page.locator('#install-cantara')).toHaveCount(0);

  await page.evaluate(() => {
    const event = new Event('beforeinstallprompt');
    event.prompt = () => { window.prompted = true; };
    window.dispatchEvent(event);
  });
  await page.locator('#install-cantara').getByRole('button').click();
  expect(await page.evaluate(() => window.prompted)).toBe(true);
  // The browser answers each offer once.
  await expect(page.locator('#install-cantara')).toHaveCount(0);
});
