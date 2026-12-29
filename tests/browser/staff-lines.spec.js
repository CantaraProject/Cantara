// The notes themselves: how the systems of a tune sit on the page.

import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { show, open } from './service.js';

/// Words of very different length under the same few notes, on a narrow page:
/// one system needs more room than there is, and the others do not.
const TUNE = `X:1
L:1/4
M:2/2
K:Gm
G2 G G | F2 D2 | G A B B | c2 A2 |
w: Hör nie- mals auf, dich so zu of- fen- ba- ren,
A2 B c | d2 B2 | e e d d | c2 B2 |
w: wie wir’s bis an den heut- gen Tag er- fah- ren;
d2 c B | A2 G2 |]
w: ohn En- de! A- men.
`;

async function engraved(page, width, size, { tune = TUNE, breaks = false } = {}) {
  await page.setContent(`<div style="width:${width}px"><div id="tune"></div></div>`);
  await page.addStyleTag({ content: 'body { margin: 0 } svg { display: block; width: 100%; overflow: visible }' });
  await page.addScriptTag({ path: 'node_modules/abcjs/dist/abcjs-basic-min.js' });
  await page.addScriptTag({ content: readFileSync('assets/engrave.js', 'utf8') });
  return page.evaluate(([tune, size, breaks]) => {
    const element = document.getElementById('tune');
    window.engraveAbc(window.ABCJS, element, tune, `sans-serif ${size}`, 1, 1, breaks);
    const box = (node) => node.getBoundingClientRect();
    return {
      height: box(element.querySelector('.abcjs-staff')).height,
      systems: [...element.querySelectorAll('.abcjs-staff-wrapper')].map((system) => {
        const words = [...system.querySelectorAll('.abcjs-lyric')];
        return {
          text: words.map((word) => word.textContent.trim()).join(' '),
          // The system they were written in.
          from: [...new Set(words.map((word) => /abcjs-l(\d+)/.exec(word.getAttribute('class'))[1]))].join(),
        };
      }),
      ends: [...element.querySelectorAll('.abcjs-staff')].map((staff) => box(staff).right),
      words: [...element.querySelectorAll('.abcjs-lyric')].map((word) => {
        const { left, right, top } = box(word);
        return { left, right, top, text: word.textContent };
      }),
    };
  }, [tune, size, breaks]);
}

for (const [width, size] of [[360, 14], [360, 24], [900, 30], [1800, 14]]) {
  test(`every system ends where the others do, ${width} wide with words of ${size}`, async ({ page }) => {
    const { ends, words } = await engraved(page, width, size);
    expect(ends).toHaveLength(3);
    expect(Math.max(...ends) - Math.min(...ends)).toBeLessThan(0.2);
    // At the edge, and not past it.
    expect(Math.abs(ends[0] - width)).toBeLessThan(2);

    // There is a gap between one syllable and the next.
    expect(words.length).toBeGreaterThan(20);
    for (const [index, word] of words.entries()) {
      const next = words[index + 1];
      if (next && Math.abs(next.top - word.top) < 1) {
        const gap = (next.left - word.right) / (word.right - word.left) * word.text.length;
        expect(gap, `${word.text}|${next.text}`).toBeGreaterThan(0.2);
      }
    }
  });
}

/// Short lines, each begun before its first bar.
const SHORT = `X:1
L:1/4
M:4/4
K:D
D2 | F E F G | A2 F
w: Ach nein, das ist kein Ster- ben,
B | A G F E | F3 |]
w: wenn Chris- ten heim- wärts geh’n.
`;

test('on a page long systems are broken and the notes keep their size', async ({ page }) => {
  const short = await engraved(page, 450, 14, { tune: SHORT, breaks: true });
  expect(short.systems).toHaveLength(2);
  const long = await engraved(page, 450, 14, { breaks: true });
  expect(long.height / short.height).toBeGreaterThan(0.94);
  expect(long.height / short.height).toBeLessThan(1.06);

  // What fits is left alone, and every line of words begins a system.
  expect(long.systems.map(({ from }) => from)).toEqual(['0', '0', '1', '1', '2']);
  expect(long.systems[0].text).toMatch(/^Hör/);
  expect(long.systems[2].text).toMatch(/^wie/);
  expect(long.systems[4].text).toMatch(/^ohn/);
  expect(Math.max(...long.ends) - Math.min(...long.ends)).toBeLessThan(0.2);

  // Not a syllable is lost, and a slide has its three systems still.
  const slide = await engraved(page, 450, 14);
  expect(slide.systems).toHaveLength(3);
  expect(slide.height / short.height).toBeLessThan(0.94);
  expect(long.words.map(({ text }) => text)).toEqual(slide.words.map(({ text }) => text));
});

test('a bar that is wider than the page is drawn smaller', async ({ page }) => {
  const { ends, systems } = await engraved(page, 150, 24, { breaks: true });
  expect(systems.length).toBeGreaterThan(5);
  expect(Math.max(...ends)).toBeLessThan(152);
});

test('a key that changes in a system goes on in its next part', async ({ page }) => {
  const tune = `X:1
L:1/4
M:4/4
K:D
D E F G | [K:Bb] A B c d | d c B A | G F E D |]
w: Un- ter- wegs sind wir und wan- dern im- mer wei- ter durch das Land hier.
`;
  const { systems } = await engraved(page, 260, 14, { tune, breaks: true });
  expect(systems.length).toBeGreaterThan(1);
  const last = page.locator('.abcjs-staff-wrapper').last();
  expect(await last.locator('.abcjs-key-signature path').count()).toBe(2);
});

test('a phone in the network is shown the same staff', async ({ page, request }) => {
  await show(request, 'plain staff');
  const stage = await open(page, '/');
  await expect(stage.locator('.abcjs-staff-wrapper').first()).toBeAttached({ timeout: 15000 });
});
