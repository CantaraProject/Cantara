// Dropping a file onto the selection view.
//
// The defect: a PDF dragged onto the selection *sometimes* opened in the web
// view itself — the web view's own PDF viewer filling the window, Cantara gone
// until it was restarted — instead of being added to the running order. A web
// view opens a dropped file whenever it believes the page did not take the
// drag, and it decides that from the last `dragover` whose default was
// prevented. The Dioxus interpreter deliberately leaves `dragover` over an
// `<input>` to the browser, so a file let go over the search field was never
// taken; and in the desktop's WebKitGTK window, timing could make any drop
// look untaken. See `logic::file_drop`.
//
// Two guards answer it. In the page, a capture-phase listener accepts every
// drag that carries files, anywhere — that is what these tests can reach. In
// the desktop window, a navigation handler refuses `file:` addresses and
// passes the file on to be added; that half is native and is tested in Rust
// (`logic::file_drop::tests`), because Playwright cannot drive a WebKitGTK
// window.
//
// And the running order became a drop target of its own, highlighted while a
// file is held over it, as the library already was.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openSelection } from './library.js';

test.use({ baseURL: WEB });

const ROWS = '#selected-items-list > .selected-item';
const ZONE = '#selected-drop-zone';

/// Fires one drag event carrying a file (or only text) at `selector`, the way
/// the browser would, and says whether the page prevented its default — which
/// is what tells a web view that the page took the drag.
async function fireDrag(page, selector, type, { name = 'Dropped.song', text = false } = {}) {
  return page.evaluate(
    ({ selector, type, name, text }) => {
      const target = document.querySelector(selector);
      const transfer = new DataTransfer();
      if (text) {
        transfer.setData('text/plain', 'some words');
      } else {
        transfer.items.add(new File(['title: Dropped\n'], name, { type: 'application/octet-stream' }));
      }
      const rect = target.getBoundingClientRect();
      const event = new DragEvent(type, {
        bubbles: true,
        cancelable: true,
        dataTransfer: transfer,
        clientX: rect.left + rect.width / 2,
        clientY: rect.top + Math.min(rect.height / 2, 20),
      });
      target.dispatchEvent(event);
      return event.defaultPrevented;
    },
    { selector, type, name, text },
  );
}

test.describe('a file is never left to the web view', () => {
  test('a file held over the search field is taken by the page', async ({ page }) => {
    await openSelection(page);
    // The case Dioxus leaves to the browser, and the one that opened the PDF.
    expect(await fireDrag(page, '#searchinput', 'dragover')).toBe(true);
    expect(await fireDrag(page, '#searchinput', 'drop')).toBe(true);
  });

  test('text can still be dropped into the search field', async ({ page }) => {
    await openSelection(page);
    expect(await fireDrag(page, '#searchinput', 'dragover', { text: true })).toBe(false);
  });

  test('a file let go over the search bar is added', async ({ page }) => {
    await openSelection(page);
    await expect(page.locator(ROWS)).toHaveCount(0);
    await fireDrag(page, '#searchinput', 'dragover');
    await fireDrag(page, '#searchinput', 'drop', { name: 'Über der Suche.song' });
    await expect(page.locator(`${ROWS} .selected-item-name`)).toHaveText(['Über der Suche']);
  });
});

test.describe('the running order takes dropped files', () => {
  test('it says it does while it is empty', async ({ page }) => {
    await openSelection(page);
    await expect(page.locator(`${ZONE} .drop-zone-hint`)).toBeVisible();
  });

  test('it lights up while a file is held over it', async ({ page }) => {
    await openSelection(page);
    const zone = page.locator(ZONE);
    await expect(zone).not.toHaveClass(/drag-active/);

    expect(await fireDrag(page, ZONE, 'dragover')).toBe(true);
    await expect(zone).toHaveClass(/drag-active/);

    await fireDrag(page, ZONE, 'dragleave');
    await expect(zone).not.toHaveClass(/drag-active/);
  });

  test('a file dropped on it is added once, at the end', async ({ page }) => {
    await openSelection(page);
    const zone = page.locator(ZONE);

    await fireDrag(page, ZONE, 'dragover');
    await fireDrag(page, ZONE, 'drop', { name: 'Erste.song' });
    await expect(page.locator(`${ROWS} .selected-item-name`)).toHaveText(['Erste']);
    await expect(zone).not.toHaveClass(/drag-active/);

    // Onto the list itself this time, which is inside the zone: the drop must
    // be taken by the zone and not a second time by the view around it.
    await fireDrag(page, '#selected-items-list', 'dragover');
    await fireDrag(page, '#selected-items-list', 'drop', { name: 'Zweite.song' });
    await expect(page.locator(`${ROWS} .selected-item-name`)).toHaveText(['Erste', 'Zweite']);
  });
});
