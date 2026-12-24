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

async function engraved(page, width, size) {
  await page.setContent(`<div style="width:${width}px"><div id="tune"></div></div>`);
  await page.addStyleTag({ content: 'body { margin: 0 } svg { display: block; width: 100%; overflow: visible }' });
  await page.addScriptTag({ path: 'node_modules/abcjs/dist/abcjs-basic-min.js' });
  await page.addScriptTag({ content: readFileSync('assets/engrave.js', 'utf8') });
  return page.evaluate(([tune, size]) => {
    const element = document.getElementById('tune');
    window.engraveAbc(window.ABCJS, element, tune, `sans-serif ${size}`, 1);
    const box = (node) => node.getBoundingClientRect();
    return {
      ends: [...element.querySelectorAll('.abcjs-staff')].map((staff) => box(staff).right),
      words: [...element.querySelectorAll('.abcjs-lyric')].map((word) => {
        const { left, right, top } = box(word);
        return { left, right, top, text: word.textContent };
      }),
    };
  }, [TUNE, size]);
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

test('a phone in the network is shown the same staff', async ({ page, request }) => {
  await show(request, 'plain staff');
  const stage = await open(page, '/');
  await expect(stage.locator('.abcjs-staff-wrapper').first()).toBeAttached({ timeout: 15000 });
});
