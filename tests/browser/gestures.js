// What a hand does on a page: drags and swipes, with a mouse and with a finger.

/// The middle of an element, on screen.
export async function middleOf(locator) {
  const box = await locator.boundingBox();
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

/// Drags with the mouse from one point to another, in steps, the way a hand
/// does. A single jump would be one `pointermove`, which is not a drag anyone
/// makes and would not exercise the threshold.
export async function mouseDrag(page, from, to) {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + 2, from.y + 2, { steps: 2 });
  await page.mouse.move(to.x, to.y, { steps: 12 });
  await page.mouse.up();
}

/// Drags with a finger, through the DevTools protocol.
///
/// Playwright's own `touchscreen` only taps. `Input.dispatchTouchEvent` goes
/// through the browser's input pipeline like a real finger, so it produces
/// pointer events of type `touch`, it honours `touch-action`, and a finger
/// that is not claimed scrolls the page. Chromium only — which is the only
/// browser this suite runs (spec 0004).
export async function touchDrag(page, from, to, { steps = 12, holdAtEnd = 0 } = {}) {
  const client = await page.context().newCDPSession(page);
  const point = (x, y) => [{ x: Math.round(x), y: Math.round(y), id: 1 }];

  await client.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: point(from.x, from.y) });
  for (let step = 1; step <= steps; step += 1) {
    const x = from.x + ((to.x - from.x) * step) / steps;
    const y = from.y + ((to.y - from.y) * step) / steps;
    await client.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: point(x, y) });
    await page.waitForTimeout(16);
  }
  // Held still at the end — at the edge of the screen, this is where the page
  // scrolls by itself.
  for (let tick = 0; tick < holdAtEnd; tick += 1) {
    await client.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: point(to.x, to.y) });
    await page.waitForTimeout(50);
  }
  await client.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await client.detach();
}

/// Swipes across the middle of an element, towards `'left'` or `'right'`.
export async function swipe(page, locator, towards, drag = mouseDrag) {
  const box = await locator.boundingBox();
  const reach = Math.min(box.width * 0.3, 120) * (towards === 'left' ? -1 : 1);
  const middle = { x: box.x + box.width / 2, y: box.y + box.height * 0.4 };
  await drag(page, { ...middle, x: middle.x - reach }, { ...middle, x: middle.x + reach });
}
