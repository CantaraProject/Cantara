// What a right-click offers: in the selection, and in the presentation.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openLibrary, openSelection } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

const entry = (page, name) => page.locator('.context-menu-item', { hasText: name });

/// Every element is a `.selection_item`; those of the running order are
/// `.selected-item` as well.
const inLibrary = (page, name) =>
  page.locator('.selection_item:not(.selected-item)', { hasText: name }).first();

test.describe('in the selection', () => {
  test('leads from the library to the detail view', async ({ page }) => {
    await openSelection(page);
    await inLibrary(page, 'Alas').click({ button: 'right' });
    await entry(page, 'Open in the detail view').click();

    await expect(page).toHaveURL(/\/detail\/.+/);
    await expect(page.locator('.detail-pane')).toContainText('Alas');
    await expect(page.locator('.selection_item-active')).toContainText('Alas');
  });

  test('leads from the running order to the detail view, whatever list is shown', async ({ page }) => {
    await openSelection(page);
    await inLibrary(page, 'Alas').click();
    // The library goes on to show another kind of element.
    await page.locator('.selection-sidebar').getByRole('button').nth(1).click();
    await expect(inLibrary(page, 'Alas')).toHaveCount(0);

    await page.locator('.selected-item').click({ button: 'right' });
    await entry(page, 'Open in the detail view').click();
    await expect(page.locator('.detail-pane')).toContainText('Alas');
    await expect(page.locator('.selection_item-active')).toContainText('Alas');
  });

  test('leads to the element itself on a phone, and scrolls the list behind it', async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 500 });
    await openSelection(page);
    const last = page.locator('.selection_item:not(.selected-item)').last();
    const title = (await last.textContent()).trim();
    await last.click({ button: 'right' });
    await entry(page, 'Open in the detail view').click();

    await expect(page.locator('.detail-pane')).toBeInViewport({ ratio: 0.5 });
    const chosen = page.locator('.selection_item-active');
    await expect(chosen).toContainText(title);
    // Where it is in the list, though that is off to the side now.
    await expect.poll(() => chosen.evaluate((item) => {
      const list = item.closest('.scrollable-container').getBoundingClientRect();
      const box = item.getBoundingClientRect();
      return box.top >= list.top - 1 && box.bottom <= list.bottom + 1;
    })).toBe(true);
    await page.waitForTimeout(600);
    await expect(page.locator('.detail-pane')).toBeInViewport({ ratio: 0.5 });
  });

  test('picks nothing by being opened or closed', async ({ page }) => {
    await openSelection(page);
    const song = inLibrary(page, 'Alas');
    const menu = page.locator('.context-menu');

    await song.click({ button: 'right' });
    await expect(menu).toBeVisible();
    await page.mouse.click(5, 300);
    await expect(menu).toHaveCount(0);

    await song.click({ button: 'right' });
    await expect(menu).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(menu).toHaveCount(0);
    await expect(song).toBeFocused();
    await expect(page.locator('.selected-item')).toHaveCount(0);
  });

  test('stays inside the window', async ({ page }) => {
    await openSelection(page);
    await inLibrary(page, 'Alas').click();
    const { width, height } = page.viewportSize();
    // Asked for in the corner, which no element reaches.
    await page.locator('.selected-item').evaluate((row, at) => {
      row.dispatchEvent(new MouseEvent('contextmenu', { ...at, bubbles: true, cancelable: true }));
    }, { clientX: width - 2, clientY: height - 2 });
    const menu = page.locator('.context-menu');
    await expect(menu).toHaveCSS('opacity', '1');
    const box = await menu.boundingBox();
    expect(box.x + box.width).toBeLessThanOrEqual(width + 1);
    expect(box.y + box.height).toBeLessThanOrEqual(height + 1);
  });
});

test.describe('in the presentation', () => {
  /// Two songs, the console in the tab they were started from.
  async function present(page, context) {
    await openSelection(page);
    await inLibrary(page, 'Alas').click();
    await inLibrary(page, 'Amazing Grace').click();
    const opened = context.waitForEvent('page');
    await page.getByRole('button', { name: /start presentation/i }).click();
    const presentation = await opened;
    await expect(presentation.locator('.headline')).toBeVisible();
    return presentation;
  }

  const choose = async (presentation, name) => {
    await presentation.mouse.click(200, 200, { button: 'right' });
    await entry(presentation, name).click();
    await expect(presentation.locator('.context-menu')).toHaveCount(0);
  };

  const consoleAt = (page, number) =>
    expect(page.locator('.slide-counter')).toHaveText(new RegExp(`^\\s*${number} / `));

  test('goes from slide to slide and from chapter to chapter', async ({ page, context }) => {
    const presentation = await present(page, context);
    const slide = presentation.locator('.slide-container').last();

    await presentation.mouse.click(200, 200, { button: 'right' });
    await expect(entry(presentation, 'Previous slide')).toHaveAttribute('aria-disabled', 'true');
    await expect(entry(presentation, 'Previous chapter')).toHaveAttribute('aria-disabled', 'true');
    // Closing it is not a click on the slide.
    await presentation.mouse.click(600, 500);
    await expect(presentation.locator('.context-menu')).toHaveCount(0);
    await consoleAt(page, 1);

    await choose(presentation, 'Next slide');
    await consoleAt(page, 2);
    await choose(presentation, 'Next slide');
    await consoleAt(page, 3);
    // The right-click itself used to go back as well.
    await choose(presentation, 'Previous slide');
    await consoleAt(page, 2);

    await choose(presentation, 'Next chapter');
    await expect(slide).toContainText('Amazing Grace');
    await choose(presentation, 'Previous chapter');
    await consoleAt(page, 1);

    // The keys still reach the presentation.
    await presentation.keyboard.press('ArrowRight');
    await consoleAt(page, 2);
  });

  test('goes to the ends of the chapter and of the presentation', async ({ page, context }) => {
    const presentation = await present(page, context);
    const slides = Number(/\/ (\d+)/.exec(await page.locator('.slide-counter').textContent())[1]);

    await presentation.mouse.click(200, 200, { button: 'right' });
    for (const name of ['First slide of the chapter', 'First slide of the presentation']) {
      await expect(entry(presentation, name)).toHaveAttribute('aria-disabled', 'true');
    }
    await presentation.keyboard.press('Escape');

    await choose(presentation, 'Last slide of the chapter');
    // The console follows a moment later.
    const at = async () => Number(/(\d+) \//.exec(await page.locator('.slide-counter').textContent())[1]);
    await expect.poll(at).toBeGreaterThan(1);
    const endOfFirst = await at();
    expect(endOfFirst).toBeLessThan(slides);

    await choose(presentation, 'Last slide of the presentation');
    await consoleAt(page, slides);
    await choose(presentation, 'First slide of the chapter');
    await consoleAt(page, endOfFirst + 1);
    await choose(presentation, 'First slide of the presentation');
    await consoleAt(page, 1);
  });

  test('blacks the screen out and brings it back', async ({ page, context }) => {
    const presentation = await present(page, context);
    const black = presentation.locator('.presentation > div[style*="background-color: black"]');

    await choose(presentation, 'Black Screen');
    await expect(black).toHaveCount(1);
    await presentation.mouse.click(200, 200, { button: 'right' });
    await expect(entry(presentation, 'Black Screen')).toHaveAttribute('aria-checked', 'true');
    await entry(presentation, 'Black Screen').click();
    await expect(black).toHaveCount(0);
  });

  test('fills the screen and gives it back, from the menu and with F11', async ({ page }) => {
    // In the tab it is started from: the headless browser lets no other one
    // fill the screen.
    await openLibrary(page);
    await page.locator('.splitter').dblclick(); // has the settings written
    await page.evaluate(() => {
      const settings = JSON.parse(localStorage.getItem('cantara-settings'));
      settings.show_presenter_console = false;
      localStorage.setItem('cantara-settings', JSON.stringify(settings));
    });
    await openSelection(page);
    await inLibrary(page, 'Alas').click();
    await page.getByRole('button', { name: /start presentation/i }).click();
    await expect(page.locator('.headline')).toBeVisible();
    const isFull = () => page.evaluate(() => document.fullscreenElement !== null);

    await choose(page, 'Toggle full screen');
    await expect.poll(isFull).toBe(true);
    await choose(page, 'Toggle full screen');
    await expect.poll(isFull).toBe(false);

    await page.keyboard.press('F11');
    await expect.poll(isFull).toBe(true);
  });

  test('ends the presentation, and Escape only the menu', async ({ page, context }) => {
    const presentation = await present(page, context);
    await presentation.mouse.click(200, 200, { button: 'right' });
    await expect(presentation.locator('.context-menu')).toBeFocused();
    await presentation.keyboard.press('Escape');
    await expect(presentation.locator('.context-menu')).toHaveCount(0);
    await consoleAt(page, 1);

    await presentation.mouse.click(200, 200, { button: 'right' });
    await entry(presentation, 'End presentation').click();
    await expect(page.locator('.slide-counter')).toHaveCount(0);
  });
});
