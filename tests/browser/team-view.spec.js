// The team view in the local network: the presentation for those who play and
// sing from it. See `docs/specs/0011-team-view.md`.

import { test, expect } from '@playwright/test';
import { swipe, touchDrag } from './gestures.js';
import { show, next, previous, serveAssets, teamOn, teamOff } from './service.js';

const PASSWORD = 'band';
const list = (page) => page.locator('.jump-sidebar-list');
const current = (page) => list(page).locator('[aria-current="true"]');
const sync = (page) => page.locator('.team-sync input');

/// Chooses what is shown: with a button, or from the list a narrow bar has.
async function showAs(page, name) {
  const list = page.locator('.team-mode-choice');
  if (await list.isVisible()) {
    await list.selectOption(await list.locator('option', { hasText: name }).first().getAttribute('value'));
  } else {
    await page.locator('.team-modes, .team-notes-layout').getByRole('button', { name }).click();
  }
}

/// Opens the view and gives the password it asks for.
async function openTeam(page) {
  await page.goto('/teamview');
  await page.locator('#password').fill(PASSWORD);
  await page.locator('#submit').click();
  await expect(page.locator('.team-view')).toBeVisible();
}

test.beforeEach(async ({ page, request }) => {
  await serveAssets(page);
  await show(request, 'team');
  await teamOn(request, PASSWORD);
});

test.afterAll(async ({ request }) => {
  await teamOff(request);
});

test('it is not shown to anybody without the password', async ({ page, request }) => {
  await page.goto('/teamview');
  await page.locator('#password').fill('guessed');
  await page.locator('#submit').click();
  await expect(page.locator('#problem')).not.toBeEmpty();
  await expect(page.locator('.team-view')).toHaveCount(0);

  // The password of the team opens nothing that could drive the presentation.
  await page.locator('#password').fill(PASSWORD);
  await page.locator('#submit').click();
  await expect(page.locator('.team-view')).toBeVisible();
  expect((await page.request.get('/console')).status()).toBe(404);
});

test('a song is shown with its notes and the verses that are sung', async ({ page }) => {
  await openTeam(page);
  const staff = page.locator('.team-stage .abc-notation-container svg');
  await expect(staff).toBeVisible();
  await expect(staff).toContainText('3.');
  await expect(staff).not.toContainText('2.');

  await showAs(page, /Text/);
  const text = page.locator('.team-stage .detail-song-text');
  await expect(text).toContainText('Through many dangers');
  await expect(text).not.toContainText('taught my heart to fear');
});

test('it goes along with the presentation until somebody pages by hand', async ({ page, request }) => {
  await openTeam(page);
  await expect(current(page)).toContainText('Amazing Grace');
  // Lines of text, not Pico's filled buttons: the list has its stylesheet.
  await expect(page.locator('.jump-sidebar-entry:not(.active)').first()).toHaveCSS(
    'background-color',
    'rgba(0, 0, 0, 0)',
  );

  await page.keyboard.press('ArrowRight');
  await expect(sync(page)).toBeChecked();
  await page.locator('.team-paging button').last().click();
  await expect(current(page)).toContainText('Weiß ich den Weg');
  await expect(sync(page)).not.toBeChecked();

  // The room moves on, and the page stays where it was put.
  await next(request);
  await expect(list(page).locator('li').first().locator('.jump-sidebar-mark')).toBeVisible();
  await expect(current(page)).toContainText('Weiß ich den Weg');

  await sync(page).click();
  await expect(current(page)).toContainText('Amazing Grace');

  // Nothing that was done here has moved the room: it is still one further.
  const stage = await page.context().newPage();
  await stage.goto('/');
  await expect(stage.locator('#stage')).toContainText('sweet the sound');
});

for (const [hand, drag] of [['a mouse', undefined], ['a finger', touchDrag]]) {
  test(`a swipe with ${hand} goes to the next element and back`, async ({ page }) => {
    await openTeam(page);
    const pages = page.locator('.team-pages');
    await expect(current(page)).toContainText('Amazing Grace');
    await swipe(page, pages, 'left', drag);
    await expect(current(page)).toContainText('Weiß ich den Weg');
    await swipe(page, pages, 'right', drag);
    await expect(current(page)).toContainText('Amazing Grace');
  });
}

test('it follows to the next element', async ({ page, request }) => {
  await openTeam(page);
  for (let slide = 0; slide < 40; slide += 1) {
    if ((await current(page).textContent()).includes('Weiß ich den Weg')) break;
    await next(request);
    await page.waitForTimeout(50);
  }
  await expect(current(page)).toContainText('Weiß ich den Weg');
  await expect(page.locator('.team-stage .detail-song-text')).toBeVisible();
});

test('the size is chosen on the device and stays there', async ({ page }) => {
  await openTeam(page);
  const width = async () =>
    (await page.locator('.team-stage .abc-notation-container svg').boundingBox())?.height ?? 0;
  await expect(page.locator('.team-stage .abc-notation-container svg')).toBeVisible();
  const before = await width();
  const larger = page.locator('.team-size button').last();
  for (let press = 0; press < 5; press += 1) await larger.click();
  await expect(page.locator('.team-size-now')).toHaveText('150 %');
  await expect.poll(width).toBeGreaterThan(before * 1.2);

  await page.reload();
  await expect(page.locator('.team-size-now')).toHaveText('150 %');
  // Each way of looking has its own.
  await showAs(page, /Folien|Slides/);
  await expect(page.locator('.team-size-now')).toHaveText('100 %');
});

test('larger notes are larger on a phone too', async ({ page }) => {
  // The words of a line need the whole width there from the start.
  await page.setViewportSize({ width: 390, height: 844 });
  await openTeam(page);
  const staff = page.locator('.team-stage .abc-notation-container svg');
  await expect(staff).toBeVisible();
  // Without a size for the moment in which it is drawn anew.
  const height = async () =>
    (await page.locator('.team-stage .abcjs-staff').first().boundingBox({ timeout: 1000 }).catch(() => null))?.height ?? 0;
  const lines = () => page.locator('.team-stage .abcjs-staff-wrapper').count();
  const words = async () => (await page.locator('.team-stage .abcjs-lyric tspan').allTextContents())
    .map((word) => word.trim()).filter(Boolean).sort();
  const [before, few, sung] = [await height(), await lines(), await words()];
  expect((await staff.boundingBox()).width).toBeLessThanOrEqual(390);
  for (let press = 0; press < 10; press += 1) {
    await page.locator('.team-size button').last().click();
  }
  await expect.poll(height).toBeGreaterThan(before * 1.8);
  // In more lines, and with every word.
  expect(await lines()).toBeGreaterThan(few);
  expect(await words()).toEqual(sung);
  // And none of it is cut off at the bottom.
  const missing = () => page.locator('.team-stage .abc-notation-container').evaluate((sheet) => {
    const drawing = sheet.querySelector('svg').viewBox.baseVal;
    const box = sheet.getBoundingClientRect();
    return (box.width * drawing.height) / drawing.width - box.height;
  });
  await expect.poll(missing).toBeLessThan(1);
  // Moved to by scrolling the notes, not the page around them.
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});

test('a slide fits the page', async ({ page }) => {
  await openTeam(page);
  await showAs(page, /Folien|Slides/);
  const slide = page.locator('.team-slide');
  await expect(slide).toBeVisible();
  for (const viewport of [{ width: 1280, height: 720 }, { width: 390, height: 844 }]) {
    await page.setViewportSize(viewport);
    const outer = await slide.boundingBox();
    const inner = await slide.locator('.presentation').boundingBox();
    expect(Math.abs(outer.width - inner.width)).toBeLessThan(2);
    expect(Math.abs(outer.height - inner.height)).toBeLessThan(2);
    const stage = await page.locator('.team-stage').boundingBox();
    expect(outer.width).toBeLessThanOrEqual(stage.width);
    expect(outer.height).toBeLessThanOrEqual(stage.height);
    expect(outer.width).toBeGreaterThan(stage.width / 2);
  }
});

test('it follows the dark theme', async ({ page }) => {
  await openTeam(page);
  const colours = () =>
    page.locator('.team-view').evaluate((view) => {
      const style = getComputedStyle(view);
      return [style.color, style.backgroundColor];
    });
  await page.emulateMedia({ colorScheme: 'light' });
  const light = await colours();
  await page.emulateMedia({ colorScheme: 'dark' });
  const dark = await colours();
  expect(dark[0]).not.toBe(light[0]);
  expect(dark[1]).not.toBe(light[1]);
});

test('switching it off closes it', async ({ page, request }) => {
  await openTeam(page);
  await teamOff(request);
  await expect(page.locator('.team-view')).toHaveCount(0);
});

const RED = 'rgb(198, 40, 40)';

/// How far the marked verse is from the top of the page it is read on.
const distance = (page, selector) =>
  page.evaluate((selector) => {
    const stage = document.querySelector('.team-stage').getBoundingClientRect();
    const found = document.querySelector(selector)?.getBoundingClientRect();
    return found ? { top: found.top - stage.top, room: stage.height - (found.top - stage.top) } : null;
  }, selector);
const inView = async (page, selector) => {
  const at = await distance(page, selector);
  return at !== null && at.top >= 0 && at.room > 20;
};

/// Waits until the page has glided to where it is going. What is left of the way
/// would be added to a jump made before.
const atRest = async (page) => {
  const place = () => page.locator('.team-stage').evaluate((stage) => stage.scrollTop);
  await expect.poll(async () => {
    const before = await place();
    await page.waitForTimeout(150);
    return (await place()) - before;
  }).toBe(0);
};

test('the verse being sung is marked in the text and scrolled to', async ({ page, request }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await page.setViewportSize({ width: 800, height: 400 });
  await openTeam(page);
  await showAs(page, /Text/);
  // The title belongs to no verse.
  await expect(page.locator('.team-stage .detail-song-part')).toHaveCount(2);
  await expect(page.locator('.team-stage [data-current]')).toHaveCount(0);

  await next(request);
  const marked = page.locator('.team-stage .detail-song-part[data-current="true"]');
  await expect(marked).toContainText('How sweet the sound');
  // The frame, and not what is in it.
  await expect(marked).toHaveCSS('border-top-color', RED);
  await expect(marked).toHaveCSS('border-right-color', RED);
  await expect(marked.locator('pre').first()).not.toHaveCSS('color', RED);
  await next(request);
  await expect(marked).toContainText('Through many dangers');
  await expect(marked).toHaveCount(1);
  await expect.poll(() => inView(page, '[data-current="true"]')).toBe(true);
  await atRest(page);

  // Without following, the mark goes on and the page stays.
  await sync(page).click();
  await page.locator('.team-stage').evaluate((stage) => stage.scrollTo(0, 0));
  await previous(request);
  await next(request);
  await expect(marked).toContainText('Through many dangers');
  await page.waitForTimeout(600);
  expect(await page.locator('.team-stage').evaluate((stage) => stage.scrollTop)).toBe(0);
});

test('the words being sung have a frame under the notes', async ({ page, request }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await openTeam(page);
  await expect(page.locator('.team-stage svg')).toBeVisible();
  await expect(page.locator('.team-sung')).toHaveCount(0);
  const words = async () => (await page.locator('.team-sung').allTextContents()).join(' ');

  await next(request);
  await expect.poll(words).toContain('zing');
  expect(await words()).not.toContain('Through');
  await expect(page.locator('.team-sung').first()).not.toHaveCSS('fill', RED);
  const frames = page.locator('.team-sung-frame');
  await expect(frames.first()).toHaveCSS('border-top-color', RED);
  // Around every word that is sung, and nothing of the verse under it.
  const around = () => page.evaluate(() => {
    const boxes = [...document.querySelectorAll('.team-sung-frame')].map((frame) => frame.getBoundingClientRect());
    const inside = (word) => {
      const box = word.getBoundingClientRect();
      const [x, y] = [box.left + box.width / 2, box.top + box.height / 2];
      return boxes.some((frame) => x > frame.left && x < frame.right && y > frame.top && y < frame.bottom);
    };
    const words = [...document.querySelectorAll('.abcjs-lyric tspan')].filter((word) => word.textContent.trim());
    return words.every((word) => inside(word) === word.classList.contains('team-sung'));
  });
  await expect.poll(around).toBe(true);
  await next(request);
  await expect.poll(words).toContain('Through');
  expect(await words()).not.toContain('zing');

  // The notes are drawn anew at another size, and marked again.
  await page.locator('.team-size button').last().click();
  await expect.poll(words).toContain('Through');
  await expect.poll(around).toBe(true);
  await page.setViewportSize({ width: 700, height: 600 });
  await expect.poll(around).toBe(true);
});

test('verses are spaced in numbers, which WebKit does not shrink with the zoom', async ({ page }) => {
  await openTeam(page);
  await expect(page.locator('.team-stage svg')).toBeVisible();
  const spaces = await page.locator('.team-stage svg .abcjs-lyric tspan[dy]').evaluateAll((spans) =>
    spans.map((span) => span.getAttribute('dy')));
  expect(spaces.length).toBeGreaterThan(0);
  expect(spaces.filter((space) => !/^\d+(\.\d+)?$/.test(space))).toEqual([]);
});

test('the overview shows every slide and leads to it', async ({ page, request }) => {
  await page.setViewportSize({ width: 900, height: 420 });
  await openTeam(page);
  await showAs(page, /Übersicht|Overview/);
  const tiles = page.locator('.team-stage .presenter-grid-slide');
  await expect(page.locator('.team-stage .presenter-grid-chapter')).toHaveCount(3);
  expect(await tiles.count()).toBeGreaterThan(5);
  const room = page.locator('.team-stage .presenter-grid-slide[data-current="true"]');
  await expect(room).toHaveCount(1);

  // It goes along with the room, into the next element as well.
  for (let slide = 0; slide < 8; slide += 1) await next(request);
  await expect.poll(() => inView(page, '.presenter-grid-slide[data-current="true"]')).toBe(true);
  await expect(sync(page)).toBeChecked();

  const width = async () => (await tiles.first().boundingBox()).width;
  const before = await width();
  await page.locator('.team-size button').last().click();
  await expect.poll(width).toBeGreaterThan(before);

  await tiles.last().click();
  await expect(page.locator('.team-slide')).toBeVisible();
  await expect(current(page)).toContainText('Banner');
  await expect(sync(page)).not.toBeChecked();
  await expect(page.locator('.team-slide[data-current="true"]')).toHaveCount(0);
});

test('the notes can be written out as they are sung', async ({ page, request }) => {
  await page.setViewportSize({ width: 900, height: 420 });
  await openTeam(page);
  await expect(page.locator('.team-stage svg')).toHaveCount(1);
  await showAs(page, /Wie gesungen|As sung/);
  await expect(page.locator('.team-part svg')).toHaveCount(2);

  await next(request);
  await next(request);
  const marked = page.locator('.team-part[data-current="true"]');
  await expect(marked).toHaveCount(1);
  await expect(marked.locator('svg')).toContainText('Through');
  await expect.poll(() => inView(page, '.team-part[data-current="true"]')).toBe(true);
  expect(await page.locator('.team-stage').evaluate((stage) => stage.scrollTop)).toBeGreaterThan(0);

  // Remembered on the device, and in the right place from the start.
  await page.reload();
  await expect(page.locator('.team-part svg')).toHaveCount(2);
  await expect.poll(() => inView(page, '.team-part[data-current="true"]')).toBe(true);
});

test('the slide in the room is marked', async ({ page, request }) => {
  await openTeam(page);
  await showAs(page, /Folien|Slides/);
  await expect(page.locator('.team-slide[data-current="true"]')).toBeVisible();
  // Another one, looked at in the meantime.
  await page.locator('.team-paging button').last().click();
  await expect(page.locator('.team-slide')).toBeVisible();
  await expect(page.locator('.team-slide[data-current="true"]')).toHaveCount(0);
  await next(request);
  await expect(page.locator('.team-slide[data-current="true"]')).toBeVisible();
});

test('another element is read from its beginning', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 300 });
  await openTeam(page);
  await sync(page).click();
  await showAs(page, /Text/);
  const stage = page.locator('.team-stage');
  await expect(stage.locator('.detail-song-text')).toContainText('Through many dangers');
  await stage.evaluate((stage) => stage.scrollTo({ top: 120, behavior: 'instant' }));
  expect(await stage.evaluate((stage) => stage.scrollTop)).toBeGreaterThan(0);

  await page.keyboard.press('ArrowRight');
  await expect(stage).toContainText('Weiß ich den Weg auch nicht');
  await expect.poll(() => stage.evaluate((stage) => stage.scrollTop)).toBe(0);
});

for (const width of [360, 414, 600, 768, 1000, 1280, 1440]) {
  test(`the controls take two lines at most at a width of ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await openTeam(page);
    for (const shown of [/As sung|Wie gesungen/, /Slides|Folien/]) {
      await showAs(page, shown);
      const bar = await page.locator('.team-bar').evaluate((bar) => {
        const controls = [...bar.querySelectorAll('button, select, input')]
          .map((control) => control.getBoundingClientRect())
          .filter((box) => box.width > 0);
        const middles = controls.map((box) => box.top + box.height / 2).sort((a, b) => a - b);
        return {
          lines: middles.filter((middle, index) => index === 0 || middle - middles[index - 1] > 10).length,
          right: Math.max(...controls.map((box) => box.right)),
          narrowest: Math.min(...[...bar.querySelectorAll('select')]
            .map((select) => select.getBoundingClientRect().width).filter((width) => width > 0)),
        };
      });
      expect(bar.lines).toBeLessThanOrEqual(2);
      expect(bar.right).toBeLessThanOrEqual(width);
      expect(bar.narrowest).toBeGreaterThan(90);
      // Nothing below the page.
      // Asked again while the stage is being replaced, when it has no box.
      await expect.poll(async () => {
        const stage = await page.locator('.team-stage').boundingBox();
        return stage && stage.y + stage.height;
      }).toBeGreaterThan(799);
    }
  });
}

test('a narrow bar has one list for what is shown', async ({ page }) => {
  await page.setViewportSize({ width: 600, height: 900 });
  await openTeam(page);
  const list = page.locator('.team-mode-choice');
  await expect(list.locator('option:checked')).toHaveText(/Compact|Kompakt/);
  await showAs(page, /As sung|Wie gesungen/);
  await expect(page.locator('.team-part svg')).toHaveCount(2);
  await showAs(page, /Text/);
  await expect(page.locator('.team-stage .detail-song-text')).toBeVisible();

  // A song without notes has fewer choices, and the right one is marked.
  await page.locator('.team-paging button').last().click();
  await expect(page.locator('.team-elements option:checked')).toContainText('Weiß ich den Weg');
  await expect(list.locator('option:checked')).toHaveText('Text');
  await page.locator('.team-paging button').first().click();
  await expect(list.locator('option:checked')).toHaveText('Text');
  await showAs(page, /Compact|Kompakt/);
  await expect(page.locator('.team-stage .abc-notation-container svg')).toHaveCount(1);
  await expect(list.locator('option:checked')).toHaveText(/Compact|Kompakt/);
});

test('the verse is marked in every part of a broken line', async ({ page, request }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openTeam(page);
  await expect(page.locator('.team-stage svg')).toBeVisible();
  const lines = () => page.locator('.team-stage .abcjs-staff-wrapper').count();
  const written = await lines();
  for (let press = 0; press < 5; press += 1) await page.locator('.team-size button').last().click();
  await expect.poll(lines).toBeGreaterThan(written);

  // To the third verse, of which every system has a line.
  await next(request);
  await next(request);
  const marked = () => page.locator('.team-stage .abcjs-staff-wrapper').evaluateAll((systems) => systems.map(
    (system) => [...system.querySelectorAll('.team-sung')].map((word) => word.textContent.trim()).join(' ')));
  await expect.poll(async () => (await marked())[0]).toContain('Through');
  expect((await marked()).filter((words) => !words)).toEqual([]);
  expect((await marked()).join(' ')).not.toContain('zing');
  await expect(page.locator('.team-sung-frame')).toHaveCount(await lines());
});

test('the lines are broken anew when the page becomes narrower', async ({ page }) => {
  await openTeam(page);
  const lines = () => page.locator('.team-stage .abcjs-staff-wrapper').count();
  await expect.poll(lines).toBeGreaterThan(0);
  const wide = await lines();
  await page.setViewportSize({ width: 300, height: 844 });
  await expect.poll(lines).toBeGreaterThan(wide);
  await page.setViewportSize({ width: 1280, height: 844 });
  await expect.poll(lines).toBe(wide);
});

/// Moves the slider for the width, which a narrow bar has behind a button.
async function setWidth(page, percent) {
  const slider = page.locator('.team-width input');
  if (!await slider.isVisible()) await page.locator('.team-width > button').click();
  await slider.fill(String(percent));
}

/// How many of these stand beside each other in the first row.
const beside = (page, selector) => page.locator(selector).evaluateAll((found) => {
  const boxes = found.map((one) => one.getBoundingClientRect());
  return boxes.filter((box) => Math.abs(box.top - boxes[0].top) < 2).length;
});

test('narrow verses stand beside each other', async ({ page }) => {
  await page.setViewportSize({ width: 1500, height: 900 });
  await openTeam(page);
  await showAs(page, /Text/);
  const verses = '.team-stage .detail-song-part';
  await expect.poll(() => beside(page, verses)).toBe(1);
  await expect(page.locator('.team-width > button')).toBeHidden();
  await setWidth(page, 50);
  await expect.poll(() => beside(page, verses)).toBe(2);
  const [title, verse] = [
    await page.locator('.detail-song-text h4').boundingBox(), await page.locator(verses).first().boundingBox()];
  expect(title.width).toBeGreaterThan(verse.width * 1.9);

  // Notes have a width of their own, and both are remembered.
  await showAs(page, /Notation|Noten/);
  await showAs(page, /As sung|Wie gesungen/);
  await expect(page.locator('.team-width input')).toHaveValue('100');
  await setWidth(page, 50);
  await expect.poll(() => beside(page, '.team-part')).toBe(2);
  await page.reload();
  await expect(page.locator('.team-width input')).toHaveValue('50');
  await expect.poll(() => beside(page, '.team-part')).toBe(2);
  // A slide has none.
  await showAs(page, /Folien|Slides/);
  await expect(page.locator('.team-slide')).toBeVisible();
  await expect(page.locator('.team-width')).toHaveCount(0);
});

test('narrow lines of notes stand beside each other', async ({ page, request }) => {
  await page.setViewportSize({ width: 1800, height: 900 });
  await openTeam(page);
  const systems = '.team-stage .abc-system';
  const words = async () => (await page.locator('.team-stage .abcjs-lyric tspan').allTextContents())
    .map((word) => word.trim()).filter(Boolean).sort();
  await expect(page.locator('.team-stage .abc-notation-container svg')).toHaveCount(1);
  const sung = await words();
  for (const [width, columns] of [[50, 2], [33, 3]]) {
    await setWidth(page, width);
    await expect.poll(() => beside(page, systems)).toBe(columns);
    expect(await words()).toEqual(sung);
    // The staffs of a row are at one height, and nothing is cut off.
    const row = await page.locator(systems).evaluateAll((boxes, columns) => boxes.slice(0, columns).map((box) => {
      const outer = box.getBoundingClientRect();
      const inner = box.querySelector('.abcjs-staff-wrapper').getBoundingClientRect();
      return {
        staff: box.querySelector('.abcjs-staff').getBoundingClientRect().top,
        above: inner.top - outer.top,
        below: outer.bottom - inner.bottom,
      };
    }), columns);
    for (const system of row) {
      expect(Math.abs(system.staff - row[0].staff)).toBeLessThan(1);
      expect(system.above).toBeGreaterThan(-1);
      expect(system.below).toBeGreaterThan(-1);
    }
  }

  // Every system has its frame, around the words and nothing else.
  await next(request);
  await expect(page.locator('.team-sung-frame')).toHaveCount(await page.locator(systems).count());
  const outside = await page.locator(systems).evaluateAll((boxes) => boxes.filter((box) => {
    const frame = box.querySelector('.team-sung-frame').getBoundingClientRect();
    return [...box.querySelectorAll('.team-sung')].some((word) => {
      const letters = word.getBoundingClientRect();
      const middle = letters.top + letters.height / 2;
      return letters.width > 0 && (middle < frame.top || middle > frame.bottom);
    });
  }).length);
  expect(outside).toBe(0);

  // A page that has just changed its size is drawn anew a moment later, and
  // not as it was before the slider was moved.
  await page.setViewportSize({ width: 1500, height: 900 });
  await page.waitForTimeout(60);
  await setWidth(page, 50);
  await page.waitForTimeout(500);
  expect(await beside(page, systems)).toBe(2);

  // Back in one piece.
  await setWidth(page, 100);
  await expect(page.locator(systems)).toHaveCount(0);
  await expect(page.locator('.team-stage .abc-notation-container svg')).toHaveCount(1);
});

test('a bar that needs more than its column makes the columns wider', async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 900 });
  await openTeam(page);
  const staff = page.locator('.team-stage .abcjs-staff').first();
  const height = async () => (await staff.boundingBox())?.height ?? 0;
  await expect.poll(height).toBeGreaterThan(10);
  const whole = await height();
  await page.locator('.team-width > button').click();
  await setWidth(page, 20);
  await expect(page.locator('.team-stage .abc-system').first()).toBeVisible();
  await expect.poll(async () => (await height()) / whole).toBeGreaterThan(0.95);
  const stage = page.locator('.team-stage');
  expect(await stage.evaluate((stage) => stage.scrollWidth - stage.clientWidth)).toBeLessThanOrEqual(0);
});

test('numbers in a row have their melody at one height', async ({ page }) => {
  await page.setContent('<div id="sheet" style="width: 400px"></div>');
  for (const script of ['jianpu.js', 'engrave.js']) await page.addScriptTag({ path: `assets/${script}` });
  const melody = await page.evaluate(() => {
    const sheet = document.getElementById('sheet');
    const abc = '%%jianpu\nX:1\nM:4/4\nL:1/4\nK:C\nC D E F |\n[CEG] D E F |';
    engraveAbc(null, sheet, abc, 'sans-serif 14', 1, 1, true);
    const systems = separateSystems(sheet.querySelector('svg'), 2);
    sheet.replaceChildren(...systems);
    return systems.map((system) => {
      const y = system.querySelector('.jianpu-digits').getAttribute('y').split(' ').map(Number);
      return { line: Math.max(...y) - system.querySelector('svg').viewBox.baseVal.y, heights: new Set(y).size };
    });
  });
  expect(melody.map((one) => one.heights)).toEqual([1, 3]);
  expect(Math.abs(melody[0].line - melody[1].line)).toBeLessThan(0.1);
});

test('on a phone the slider for the width is behind a button', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openTeam(page);
  await showAs(page, /Text/);
  const slider = page.locator('.team-width input');
  const stage = page.locator('.team-stage');
  await expect(slider).toBeHidden();
  await expect(page.locator('.team-stage .detail-song-part').first()).toBeVisible();
  const before = await stage.boundingBox();
  await page.locator('.team-width > button').click();
  await expect(slider).toBeVisible();
  expect((await slider.boundingBox()).width).toBeGreaterThan(250);
  // Over the page, which stays where it was.
  expect(await stage.boundingBox()).toEqual(before);
  await setWidth(page, 50);
  await expect.poll(() => beside(page, '.team-stage .detail-song-part')).toBe(2);
  expect(await stage.evaluate((stage) => stage.scrollWidth - stage.clientWidth)).toBeLessThanOrEqual(0);

  await stage.click({ position: { x: 100, y: 500 } });
  await expect(slider).toBeHidden();
});
