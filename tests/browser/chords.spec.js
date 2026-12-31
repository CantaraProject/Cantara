// The chords of a song over its words, everywhere a song is shown.
//
// Where a chord belongs is worked out by the song library and tested there.
// What only a browser can say is whether it is drawn there: over its syllable,
// beside the next chord and not on top of it, nearer to its own words than to the
// line above, with the words still in one line.

import { test, expect } from '@playwright/test';
import { STREAM, WEB } from '../../playwright.config.js';
import { openLibrary, openSelection } from './library.js';
import { ADDRESSES, next, open, show } from './service.js';

test.use({ baseURL: WEB, locale: 'en-US' });

const TITLE = 'Tochter Zion';
/// Its first lines, by hand from the score.
const LINES = [
  '[D]Tochter Zion, [A]fre[D]ue [A]dich!',
  '[D]Jauch[A]ze [Bm]laut, [D7]Je[G]ru[A]sa[D]lem!',
  'Sieh, dein [A]Kö[Bm]nig [Em]kommt[E] zu [F#]dir!',
  '[Bm]Ja, er [E]kommt, [E7]der [F#m]Frie[Bm][E]dens[A]fürst.',
];

const slide = (page) => page.locator('.presentation-preview');
const chordLines = (place) => place.locator('.chord-line');

/// What is drawn, line by line, as ChordPro writes it.
const written = (place) =>
  chordLines(place).evaluateAll((lines) => {
    const read = (node) =>
      node.nodeType === Node.TEXT_NODE
        ? node.data
        : (node.dataset?.chord ? `[${node.dataset.chord}]` : '') +
          [...node.childNodes].map(read).join('');
    return lines.map((line) => read(line).replace(/\s+/g, ' ').trim());
  });

/// What is wrong with how the chords are drawn, in words. `[]` is well.
const faults = (place) =>
  place.first().evaluate((root) => {
    const found = [];
    const boxOf = (node) => {
      const range = document.createRange();
      range.selectNodeContents(node);
      return range.getBoundingClientRect();
    };
    // The room a chord takes, which its style says: a drawn chord is no
    // element that could be measured.
    const sizeOf = (piece) => {
      const style = getComputedStyle(piece, '::before');
      const canvas = document.createElement('canvas').getContext('2d');
      canvas.font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
      return {
        width: canvas.measureText(piece.dataset.chord).width,
        height: parseFloat(style.height),
      };
    };
    for (const line of root.querySelectorAll('.chord-line')) {
      // A preview is the slide at full size, made smaller as a whole.
      const scale = line.getBoundingClientRect().width / line.offsetWidth;
      const pieces = [...line.querySelectorAll('[data-chord]')];
      const chords = pieces.map((piece) => {
        const syllable = piece.querySelector('.chord-syllable');
        const box = piece.getBoundingClientRect();
        const size = sizeOf(piece);
        const name = `${piece.dataset.chord} over "${syllable.textContent}"`;
        const text = syllable.getBoundingClientRect();
        if (text.top - box.top < size.height * scale - 1) found.push(`${name} is not above it`);
        // One that comes while a syllable is held has none to begin with.
        if (syllable.textContent && Math.abs(boxOf(syllable).left - box.left) > 1) found.push(`${name} does not begin there`);
        if (size.width * scale > box.width + 0.5) found.push(`${name} has no room`);
        return { name, left: box.left, right: box.left + size.width * scale, top: box.top, bottom: text.bottom };
      });
      chords.forEach((chord, index) => {
        const next = chords[index + 1];
        if (next && Math.abs(next.top - chord.top) < 1 && next.left < chord.right) {
          found.push(`${chord.name} runs into ${next.name}`);
        }
      });
      // Words with and without a chord stand on the same line.
      const walker = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
      const rows = [];
      while (walker.nextNode()) {
        if (!walker.currentNode.data.trim()) continue;
        for (const box of (() => {
          const range = document.createRange();
          range.selectNodeContents(walker.currentNode);
          return [...range.getClientRects()];
        })()) {
          const row = rows.find((other) => Math.abs(other.bottom - box.bottom) < box.height / 2);
          if (!row) rows.push(box);
          else if (Math.abs(row.bottom - box.bottom) > 0.1 * scale) found.push(`"${walker.currentNode.data}" is not on the line`);
        }
      }
      if (line.scrollWidth > line.clientWidth + 1) found.push(`"${line.textContent}" is cut off`);
    }
    return found;
  });

/// How far each chord is from its own words and from the line above, in ems of
/// the text: from the baseline of one to the top of the capitals of the other,
/// and above from where a `g` ends.
const distances = (place) =>
  place.first().evaluate((root) => {
    const context = document.createElement('canvas').getContext('2d');
    const metrics = (style, text) => {
      context.font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
      return context.measureText(text);
    };
    const found = [];
    const rows = [];
    for (const line of root.querySelectorAll('.chord-line')) {
      const scale = line.getBoundingClientRect().width / line.offsetWidth;
      const style = getComputedStyle(line);
      const letters = metrics(style, 'Hg');
      // The box of a text begins where its font does, whatever the line height.
      const walker = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
      while (walker.nextNode()) {
        if (!walker.currentNode.data.trim()) continue;
        const range = document.createRange();
        range.selectNodeContents(walker.currentNode);
        for (const box of range.getClientRects()) {
          const baseline = box.top + letters.fontBoundingBoxAscent * scale;
          if (!rows.some((row) => Math.abs(row - baseline) < 2 * scale)) rows.push(baseline);
        }
      }
      for (const piece of line.querySelectorAll('[data-chord]')) {
        const own = getComputedStyle(piece, '::before');
        const chord = metrics(own, 'H');
        const content = chord.fontBoundingBoxAscent + chord.fontBoundingBoxDescent;
        const baseline =
          piece.getBoundingClientRect().top +
          (parseFloat(own.paddingTop) +
            (parseFloat(own.lineHeight) - content) / 2 +
            chord.fontBoundingBoxAscent) * scale;
        const em = parseFloat(style.fontSize) * scale;
        const words = Math.min(...rows.filter((row) => row > baseline));
        const above = Math.max(...rows.filter((row) => row < baseline));
        if (above === -Infinity) continue;
        found.push({
          chord: piece.dataset.chord,
          below: (words - letters.actualBoundingBoxAscent * scale - baseline) / em,
          above:
            (baseline - chord.actualBoundingBoxAscent * scale -
              above - letters.actualBoundingBoxDescent * scale) / em,
        });
      }
    }
    return found;
  });

/// Every chord is visibly nearer to its own words.
async function expectNearer(place, where) {
  const found = await distances(place);
  expect(found.length, where).toBeGreaterThan(5);
  for (const { chord, below, above } of found) {
    expect(below, `${chord} touches its words, ${where}`).toBeGreaterThan(0.05);
    expect(above, `${chord} is nearer to the line above, ${where}`).toBeGreaterThan(below + 0.03);
  }
}

/// Puts the song into the running order and shows it with chords.
async function chooseChords(page) {
  await openSelection(page);
  await page.locator('.selection_item', { hasText: TITLE }).first().click();
  await page.locator('.selected-item').click();
  await page.getByRole('button', { name: 'Specific' }).click();
  await page.locator('.song-options-content select').selectOption('text_and_chords');
  await expect(slide(page)).toBeVisible();
}

test('a slide has the chords over the syllables', async ({ page }) => {
  await chooseChords(page);
  await slide(page).click();
  await expect(chordLines(slide(page)).first()).toBeVisible();
  expect((await written(slide(page))).slice(0, 4)).toEqual(LINES);
  expect(await faults(slide(page))).toEqual([]);
  // The words are words, whatever stands over them.
  await expect(slide(page)).toContainText('Tochter Zion, freue dich!');
  await expect(slide(page).locator('svg')).toHaveCount(0);

  const content = page.locator('.song-options-content select');
  await content.selectOption('text');
  await expect(chordLines(slide(page))).toHaveCount(0);
  await expect(slide(page)).toContainText('Tochter Zion, freue dich!');

  // In another key the same syllables have other chords.
  await content.selectOption('text_and_chords');
  await page.locator('.song-options').getByRole('button', { name: 'Half a tone higher' }).click();
  await expect
    .poll(async () => (await written(slide(page)))[0])
    .toBe('[Eb]Tochter Zion, [Bb]fre[Eb]ue [Bb]dich!');
});

test('a chord is nearer to its words than to the line above', async ({ page }) => {
  await chooseChords(page);
  await slide(page).click();
  await expect(chordLines(slide(page)).first()).toBeVisible();
  await expectNearer(slide(page), 'as the design has it');
  // What designs may choose, from lines that nearly touch to wide ones.
  for (const font of ['sans-serif', 'serif', 'monospace']) {
    for (const height of [0.8, 1, 1.2, 1.5, 2, 3]) {
      await chordLines(slide(page)).evaluateAll((lines, [family, lineHeight]) => {
        for (const line of lines) Object.assign(line.style, { fontFamily: family, lineHeight });
      }, [font, height]);
      await expectNearer(slide(page), `${font} at ${height}`);
    }
  }
});

test('the console shows them whatever is projected', async ({ page, context }) => {
  await openSelection(page);
  await page.locator('.selection_item', { hasText: TITLE }).first().click();
  const opened = context.waitForEvent('page');
  await page.getByRole('button', { name: 'Start presentation' }).click();
  const projection = await opened;
  await page.bringToFront();

  const words = page.locator('.presenter-text-panel');
  await expect(words).toContainText('Tochter Zion, freue dich!');
  await expect(chordLines(words)).toHaveCount(0);
  const button = page.locator('.presenter-header').getByRole('button', { name: 'Text with chords' });
  await button.click();
  await expect(button).toHaveAttribute('aria-pressed', 'true');
  await expect(chordLines(words).first()).toBeVisible();
  expect((await written(words)).slice(0, 4)).toEqual(LINES);
  expect(await faults(words)).toEqual([]);
  await expectNearer(words, 'in this view');
  await page.keyboard.press('ArrowRight');
  await expect(projection.locator('body')).toContainText('Tochter Zion');
  await expect(chordLines(projection)).toHaveCount(0);

  await button.click();
  await expect(chordLines(words)).toHaveCount(0);
});

test('the team can play from them', async ({ page }) => {
  await openSelection(page);
  await page.locator('.selection_item', { hasText: TITLE }).first().click();
  await page.getByRole('button', { name: 'Open the team view' }).click();
  await page.locator('.team-modes').getByRole('button', { name: 'Text with chords' }).click();
  const stage = page.locator('.team-stage');
  await expect(chordLines(stage).first()).toBeVisible();
  expect((await written(stage)).slice(0, 4)).toEqual(LINES);
  expect(await faults(stage)).toEqual([]);
  await expectNearer(stage, 'in this view');

  // Narrow verses stand beside each other with their chords too.
  await page.setViewportSize({ width: 1500, height: 900 });
  await page.locator('.team-width input').fill('50');
  await expect.poll(() => stage.locator('.detail-song-part').evaluateAll((found) => {
    const tops = found.map((one) => one.getBoundingClientRect().top);
    return tops.filter((top) => Math.abs(top - tops[0]) < 2).length;
  })).toBe(2);
  expect(await faults(stage)).toEqual([]);
  // The distances are measured to every line above, so in one column only.
  await page.locator('.team-width input').fill('100');

  // As large as it goes, on a phone.
  await page.setViewportSize({ width: 360, height: 740 });
  const larger = page.getByRole('button', { name: 'Larger' });
  while (await larger.isEnabled()) await larger.click();
  expect(await faults(stage)).toEqual([]);
  await expectNearer(stage, 'on a phone');
});

test('the detail view has them in the key that is chosen', async ({ page }) => {
  await openLibrary(page);
  const tabs = page.locator('.detail-tabs button');
  await page.locator('.selection_item', { hasText: 'Sei nicht stolz' }).last().click();
  await expect(tabs).toHaveText(['Text', 'Notation']);

  await page.locator('.selection_item', { hasText: TITLE }).last().click();
  await tabs.getByText('Text with chords').click();
  const text = page.locator('.detail-song-text');
  await expect(chordLines(text).first()).toBeVisible();
  expect((await written(text)).slice(0, 4)).toEqual(LINES);
  expect(await faults(text)).toEqual([]);
  await expectNearer(text, 'in this view');
  await page.getByRole('button', { name: 'Half a tone higher' }).click();
  await expect.poll(async () => (await written(text))[0]).toContain('[Eb]Tochter');

  // A song without chords is shown as words, and this one with them again.
  await page.locator('.selection_item', { hasText: 'Alas' }).last().click();
  await expect(page.locator('.detail-song-text')).toContainText('Alas! and did my Savior bleed');
  await page.locator('.selection_item', { hasText: TITLE }).last().click();
  await expect(chordLines(text).first()).toBeVisible();
});

test('the phones in the room have them, and so has a monitor', async ({ page, request }) => {
  await show(request, 'chords');
  const stage = await open(page, `${STREAM}${ADDRESSES.congregation}`);
  await expect(chordLines(stage).first()).toBeVisible();
  expect(await written(stage)).toEqual(['[C]Eine Zei[G]le', 'geht zu [C]Ende']);
  expect(await faults(stage)).toEqual([]);

  // Small enough that a line has to go on in the next one.
  await page.setViewportSize({ width: 200, height: 700 });
  expect(await faults(stage)).toEqual([]);
  await next(request);
  await expect(stage).toContainText('Nun noch einmal');
  expect((await written(stage))[0]).toBe('[C]Nun noch ein[G]mal');

  await page.setViewportSize({ width: 900, height: 700 });
  const list = await open(page, `${STREAM}${ADDRESSES.stage}`);
  await expect(chordLines(list)).toHaveCount(4);
  expect(await faults(list)).toEqual([]);
});
