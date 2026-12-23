// The list of the library, used without a mouse.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openLibrary, openSelection } from './library.js';

test.use({ baseURL: WEB });

test.describe('the list, from the keyboard', () => {
  test('Enter and the space bar open an element in the detail view', async ({ page }) => {
    await openLibrary(page);
    const items = page.locator('.selection_item');

    await items.nth(0).focus();
    await page.keyboard.press('Enter');
    await expect(items.nth(0)).toHaveClass(/selection_item-active/);

    await page.keyboard.press('ArrowDown');
    await expect(items.nth(1)).toBeFocused();
    await expect(items.nth(0), 'moving the focus opens nothing').toHaveClass(/selection_item-active/);
    await page.keyboard.press('Space');
    await expect(items.nth(1)).toHaveClass(/selection_item-active/);

    await page.keyboard.press('ArrowUp');
    await expect(items.nth(0)).toBeFocused();
    await page.keyboard.press('ArrowUp');
    await expect(items.nth(0), 'there is nothing above the first').toBeFocused();
  });

  test('Enter puts an element into the running order, and Tab stays in the list', async ({ page }) => {
    await openSelection(page);
    const items = page.locator('.selection_item');
    const chosen = page.locator('#selected-drop-zone');
    const name = (await items.nth(1).textContent()).trim();

    await items.nth(0).focus();
    await page.keyboard.press('Tab');
    await expect(items.nth(1)).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(chosen).toContainText(name);

    // A letter still goes to the search, wherever the focus is.
    await page.keyboard.press('a');
    await expect(page.locator('#searchinput')).toBeFocused();
  });
});
