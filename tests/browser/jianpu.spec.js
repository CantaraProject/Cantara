// Numbered notation (jianpu): that the right digits are written, and that they
// are where they belong. The rules are in `docs/specs/0013-jianpu.md`.
//
// The first two parts need no program, only the scripts it draws with. The
// last one goes through the settings.

import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';
import { WEB } from '../../playwright.config.js';
import { openLibrary, openSelection } from './library.js';
import { show, open } from './service.js';

const JIANPU = readFileSync('assets/jianpu.js', 'utf8');
const ENGRAVE = readFileSync('assets/engrave.js', 'utf8');

// ── What is written ────────────────────────────────────────────────────────

const script = vm.createContext({});
vm.runInContext(JIANPU, script);

const tuneOf = (music, { key = 'C', meter = '4/4', unit = '1/4', octave = 4 } = {}) =>
  `%%jianpu ${octave}\nX:1\nM:${meter}\nL:${unit}\nK:${key}\nV:1\n${music}\n`;

/// The tune as text: `'` and `,` for the dots above and below a digit, `_` for
/// each line under it, `.` for a dot behind it, `(` before one whose line goes
/// on to the next.
function written(music, options) {
  const tune = script.spellTune(script.readTune(tuneOf(music, options)));
  const signs = { '-2': 'bb', '-1': 'b', 0: 'n', 1: '#', 2: '##' };
  return tune.systems.map((system) => system.items.map((item, at) => {
    if (item.bar) return item.bar;
    if (!item.digit) return '-';
    const digits = (item.event.pitches ?? [{ degree: 0, octave: 0, sign: null }]).map((pitch) =>
      (item.first && pitch.sign !== null ? signs[pitch.sign] : '') + pitch.degree
      + (pitch.octave > 0 ? "'" : ',').repeat(Math.abs(pitch.octave))).join('+');
    const next = system.items[at + 1];
    return (next?.joined ? '(' : '') + digits + '_'.repeat(item.lines) + '.'.repeat(item.dots);
  }).join(' ')).join(' / ');
}

test('the scale is 1 to 7 in every major key', () => {
  const scales = {
    C: 'C D E F G A B c', G: 'G A B c d e f g', D: 'D E F G A B c d', A: 'A B c d e f g a',
    F: 'F G A B c d e f', Bb: 'B c d e f g a b', Eb: 'E F G A B c d e', 'F#': 'F G A B c d e f',
    Db: 'D E F G A B c d', Cb: 'C D E F G A B c', 'C#': 'C D E F G A B c',
  };
  for (const [key, scale] of Object.entries(scales)) {
    expect(written(scale, { key }), key).toBe("1 2 3 4 5 6 7 1'");
  }
});

test('a minor key and the old modes are read from the 1 of their major key', () => {
  const key = (name) => {
    const { letter, sign } = script.readKey(name);
    return letter + ({ '-1': 'b', 0: '', 1: '#' })[sign];
  };
  expect(Object.fromEntries(
    ['Am', 'Dm', 'F#m', 'Cm', 'G#m', 'Ddor', 'Ephr', 'Flyd', 'Gmix', 'Bloc', 'Bbmix', 'none']
      .map((name) => [name, key(name)]))).toEqual({
    Am: 'C', Dm: 'F', 'F#m': 'A', Cm: 'Eb', 'G#m': 'B', Ddor: 'C', Ephr: 'C', Flyd: 'C',
    Gmix: 'C', Bloc: 'C', Bbmix: 'Eb', none: 'C',
  });
  // It ends on 6, and the leading note is a sharp 5.
  expect(written('D E F ^c d', { key: 'Dm' })).toBe('6, 7, 1 #5 6');
});

test('dots tell the octaves apart', () => {
  expect(written("C,, C, C c c'")).toBe("1,, 1, 1 1' 1''");
  // B is still in the octave of the C below it, whatever the key.
  expect(written('E F G', { key: 'F' })).toBe('7, 1 2');
  expect(written('C c', { octave: 5 })).toBe('1, 1');
});

test('a sign says how far a note is from the scale, not what the staff writes', () => {
  // The staff has a natural in both. In F it raises the note, in D it lowers it.
  expect(written('=B', { key: 'F' })).toBe('#4');
  expect(written('=c', { key: 'D' })).toBe('b7');
  expect(written('^^F __B')).toBe('##4 bb7');
});

test('a sign holds to the end of the bar, for its own octave', () => {
  expect(written('^F F f =F | F ^F | F')).toBe("#4 4 4' n4 | 4 #4 | 4");
  // Over the end of a line as well, if the bar goes on there.
  expect(written('^F F\n=F F |')).toBe('#4 4 / n4 4 |');
});

test('how long a note is', () => {
  expect(written('C C2 C3 C4', { meter: '' })).toBe('1 1 - 1 - - 1 - - -');
  expect(written('C/ C/4 C/8 C3/2 C3/4 C3/8 C7/4', { meter: '' }).replaceAll('(', ''))
    .toBe('1_ 1__ 1___ 1. 1_. 1__. 1..');
  // What no single digit says is two that are tied.
  expect(written('C5/2 C5/4', { meter: '' })).toBe('1 - 1_ 1 1__');
  const { arcs } = script.spellTune(script.readTune(tuneOf('C5/2')));
  expect(arcs).toHaveLength(1);
  expect(arcs[0].tie).toBe(true);
  // The unit of the tune is not the quarter.
  expect(written('C2 C C4', { unit: '1/8', meter: '' })).toBe('1 1_ 1 -');
});

test('every length adds up to what was written', () => {
  for (const compound of [false, true]) {
    for (const rest of [false, true]) {
      for (let sixteenths = 1; sixteenths <= 64; sixteenths += 1) {
        const pieces = script.spellLength(sixteenths / 4, compound, rest);
        expect(pieces.reduce((sum, piece) => sum + piece.length, 0)).toBe(sixteenths / 4);
        for (const piece of pieces.filter((piece) => piece.digit)) {
          const plain = 1 / 2 ** piece.lines;
          expect(piece.length).toBe(plain * (2 - 1 / 2 ** piece.dots));
        }
      }
    }
  }
});

test('a rest is a nought for every beat, never a dash', () => {
  expect(written('z z2 z/ z3/2 | z4 |', { meter: '' })).toBe('0 0 0 0_ 0 0_ | 0 0 0 0 |');
  expect(written('z6 | z3 z2 z |', { meter: '6/8', unit: '1/8' })).toBe('0. 0. | 0. 0 0_ |');
});

test('lines are joined within a beat and nowhere else', () => {
  expect(written('C/ D/ E/ F/ | G/ A B/ c |')).toBe("(1_ 2_ (3_ 4_ | 5_ 6 7_ 1' |");
  expect(written('C/4 D/4 E/ F3/4 G/4 |', { meter: '2/4' })).toBe('(1__ (2__ 3_ (4_. 5__ |');
  // In 6/8 a beat is three eighths, and one that fills it has a dot.
  expect(written('C D E F G A | B3 c2 d | e6 |', { meter: '6/8', unit: '1/8' }))
    .toBe("(1_ (2_ 3_ (4_ (5_ 6_ | 7. 1' 2'_ | 3'. 3'. |");
});

test('an upbeat is the end of its bar', () => {
  // Three eighths before the bar: one alone, two in the last beat.
  expect(written('C/ D/ E/ | F4 |')).toBe('1_ (2_ 3_ | 4 - - - |');
  // A bar that is divided by a repeat goes on after it.
  expect(written('C4 | D2 D/ :| E/ F/ G/ | A4 |]')).toBe('1 - - - | 2 - 2_ :| 3_ (4_ 5_ | 6 - - - |]');
  // And one that is divided by the end of a line after that.
  expect(written('C4 | C2 C/\nC/ C |')).toBe('1 - - - | 1 - 1_ / 1_ 1 |');
});

test('no line begins with the end of a bar', () => {
  expect(written('C4\n| D4 |]')).toBe('1 - - - | / 2 - - - |]');
  expect(written('| C4 |\n|: D4 :|')).toBe('1 - - - | / |: 2 - - - :|');
});

test('chords, labels and what else there is in a tune', () => {
  const { lines } = script.readTune(tuneOf('"^Refrain" "Bm"C "F#7"[CEG]2 x (D E) F- F)'));
  const [first, chord, hidden, ...rest] = lines[0].events;
  expect([first.label, first.chord]).toEqual(['Refrain', 'Bm']);
  expect(chord.chord).toBe('F#7');
  expect(chord.pitches.map((pitch) => pitch.degree)).toEqual([1, 3, 5]);
  expect(hidden.hidden).toBe(true);
  expect(rest.map((note) => [note.slurStarts, note.slurEnds, note.tie]))
    .toEqual([[1, 0, false], [0, 1, false], [0, 0, true], [0, 1, false]]);
});

test('words belong to the notes they are sung to', () => {
  const tune = script.readTune(tuneOf('A B c d | e f |\nw:1.~A-ma-zing _ * grace\\-ful more words'));
  const { events, rows } = tune.lines[0];
  expect(rows).toBe(1);
  expect(events.filter((event) => event.pitches).map((note) => note.words[0] ?? null)).toEqual([
    { text: '1. A', hyphen: true }, { text: 'ma', hyphen: true }, { text: 'zing', hyphen: false },
    null, null, { text: 'grace-ful more words', hyphen: false },
  ].map((word) => word && expect.objectContaining(word)));
});

// ── Where it is ────────────────────────────────────────────────────────────

const GRACE = `%%jianpu 4
X:1
M:3/4
L:1/4
K:F
V:1
"F"C | F2 (A/ F/) | "C7"A2 G | "Bb"F2 D | C2 C |
w:1.~A-ma-zing _ grace, How sweet the sound That
w:2.~Twas grace that _ taught my heart to fear, And
F2 (A/ F/) | A2 G | c3- | c2 A |]
w:saved a _ wretch like me. _ I
w:grace my _ fears re-lieved. _ How
`;
const DENSE = tuneOf(
  `F3/2 G/ F/4 E/4 D/ [B,DF] | z z/ ^F/ =B/ B/ c/ _d/ | (F/ G/ A/) B/- B3/2 b/ | B4 | |: B,,/4B,,/4B,,/4B,,/4 B,,2 z :|
w:奇 异 恩 典， 何 等 甘 甜！ 我 罪 已 得 赦 免。 前 我
B4- |
w:失 丧
B4 |]
w:今`, { key: 'Bb' });
const COMPOUND = tuneOf(`A | d2 e f2 g | a3- a2 A | B6 | z3 z2 z |]
w:Lo, how a rose e'er bloom-ing _ from`, { key: 'Dm', meter: '6/8', unit: '1/8' });

async function drawn(page, tune, { width = 900, size = 18, scale = 1, zoom = 1 } = {}) {
  await page.setContent(`<div style="width:${width}px;color:rgb(1, 2, 3)"><div id="tune"></div></div>`);
  await page.addStyleTag({ content: 'body { margin: 0 }' });
  await page.addScriptTag({ content: JIANPU + ENGRAVE });
  return page.evaluate(([tune, size, scale, zoom]) => {
    const element = document.getElementById('tune');
    // What is drawn is measured on the page, what it is comes from the model.
    let model;
    const draw = window.drawJianpu;
    window.drawJianpu = (...all) => { model = draw(...all); };
    // No abcjs: it is not needed, so it need not be loaded.
    window.engraveAbc(null, element, tune, `sans-serif ${size}`, scale, zoom);
    window.drawJianpu = draw;

    const svg = element.querySelector('svg');
    const factor = svg.getBoundingClientRect().width / svg.viewBox.baseVal.width;
    const box = (node) => {
      const { left, right, top, bottom } = node.getBBox
        ? (({ x, y, width, height }) => ({ left: x, right: x + width, top: y, bottom: y + height }))(node.getBBox())
        : node.getBoundingClientRect();
      return { left, right, top, bottom };
    };
    /// Every closed outline of a path, as a box.
    const outlines = (group, name) => {
      const path = group.querySelector(`.jianpu-${name}`);
      return (path?.getAttribute('d') ?? '').split(/(?=M)/).filter(Boolean).map((d) => {
        const one = path.cloneNode();
        one.setAttribute('d', d);
        path.after(one);
        const found = box(one);
        one.remove();
        return found;
      });
    };
    return {
      factor,
      page: { width: svg.getBoundingClientRect().width, height: svg.getBoundingClientRect().height },
      sheet: { width: svg.viewBox.baseVal.width, height: svg.viewBox.baseVal.height },
      D: model.digit,
      nodes: svg.querySelectorAll('*').length,
      systems: [...element.querySelectorAll('.jianpu-system')].map((group, index) => ({
        line: model.systems[index].line,
        items: model.systems[index].items.map((item) => ({
          bar: item.bar, digit: item.digit, x: item.x, lines: item.lines, joined: item.joined,
          top: item.top, octave: item.event?.pitches?.[0].octave, text: item.texts?.map((text) => text?.text),
        })),
        box: box(group),
        digits: group.querySelector('.jianpu-digits').textContent,
        ...Object.fromEntries(['lines', 'dashes', 'bars', 'octaves', 'arcs', 'signs', 'dots']
          .map((name) => [name, outlines(group, name)])),
        words: [...group.querySelectorAll('.abcjs-lyric')].map((note) =>
          [...note.children].map((word) => {
            const letters = word.getNumberOfChars();
            if (!letters) return null;
            const [first, last] = [word.getExtentOfChar(0), word.getExtentOfChar(letters - 1)];
            return { text: word.textContent, left: first.x, right: last.x + last.width, top: first.y };
          })),
      })),
    };
  }, [tune, size, scale, zoom]);
}

const TUNES = { grace: GRACE, dense: DENSE, compound: COMPOUND };
const SIZES = [{ width: 360, size: 14 }, { width: 900, size: 18 }, { width: 1800, size: 30 },
  { width: 900, size: 14, zoom: 2 }, { width: 900, size: 18, scale: 1.5 }];

for (const [name, tune] of Object.entries(TUNES)) {
  for (const options of SIZES) {
    test(`${name} is well set at ${JSON.stringify(options)}`, async ({ page }) => {
      const { systems, sheet, page: shown, D } = await drawn(page, tune, options);
      const near = (a, b, by = 0.05 * D) => expect(Math.abs(a - b)).toBeLessThan(by);

      // It fills the page, and nothing is cut off.
      expect(Math.abs(shown.width - options.width)).toBeLessThan(1);
      for (const { box } of systems) {
        expect(box.left).toBeGreaterThan(-1);
        expect(box.right).toBeLessThan(sheet.width + 1);
        expect(box.bottom).toBeLessThan(sheet.height + 0.1 * D);
        expect(box.top).toBeGreaterThan(-0.1 * D);
      }
      // One system is below the other.
      systems.slice(1).forEach((system, at) =>
        expect(system.box.top).toBeGreaterThan(systems[at].box.bottom - 0.05 * D));

      for (const { items, line, lines, octaves, words, arcs, box } of systems) {
        // From left to right with room between them.
        items.slice(1).forEach((item, at) => expect(item.x - items[at].x).toBeGreaterThan(0.3 * D));

        // As many lines as the rhythm asks for, each going under all its digits.
        const digits = items.filter((item) => item.digit);
        expect(lines).toHaveLength(
          digits.reduce((sum, item) => sum + item.lines - item.joined, 0));
        for (const item of digits) {
          const under = lines.filter((one) => one.left < item.x && one.right > item.x);
          expect(under).toHaveLength(item.lines);
          expect(under.every((one) => one.top > line)).toBe(true);
          // Octave dots are exactly above or below, and outside of the lines.
          const dots = octaves.filter((dot) => Math.abs((dot.left + dot.right) / 2 - item.x) < 0.02 * D);
          if (item.octave < 0) {
            const lowest = Math.max(line, ...under.map((one) => one.bottom));
            expect(dots.filter((dot) => dot.top > lowest)).toHaveLength(-item.octave);
          } else if (item.octave > 0) {
            expect(dots.filter((dot) => dot.bottom < line - 0.72 * D)).toHaveLength(item.octave);
          }
        }

        // Arcs begin and end above digits, and touch none.
        for (const arc of arcs) {
          const spanned = items.filter((item) => item.digit && item.x > arc.left - 0.1 * D && item.x < arc.right + 0.1 * D);
          expect(spanned.length).toBeGreaterThan(0);
          for (const item of spanned) expect(arc.bottom).toBeLessThan(line - item.top);
        }

        // Words are below everything else, and never run into one another.
        const rows = Math.max(0, ...words.map((note) => note.length));
        for (let row = 0; row < rows; row += 1) {
          const inRow = words.map((note) => note[row]).filter(Boolean);
          inRow.slice(1).forEach((word, at) =>
            expect(word.left, `${inRow[at].text}|${word.text}`).toBeGreaterThan(inRow[at].right));
        }
        const lowest = Math.max(line, ...lines.map((one) => one.bottom), ...octaves.map((dot) => dot.bottom));
        for (const note of words) for (const word of note) if (word) expect(word.top).toBeGreaterThan(lowest - 0.3 * D);
        near(box.left < 1 ? 0 : box.left, 0, D);
      }
      // All systems end at the right edge.
      for (const { items } of systems) {
        if (items.at(-1).bar) expect(sheet.width - items.at(-1).x).toBeLessThan(0.6 * D);
      }
    });
  }
}

test('a word is centred under its note, without its number or its stop', async ({ page }) => {
  const { systems: [first], D } = await drawn(page, DENSE);
  const notes = first.items.filter((item) => item.text?.[0]);
  const stopped = first.words.map(([word]) => word).filter(Boolean);
  expect(stopped.map((word) => word.text).slice(0, 4)).toEqual(['奇', '异', '恩', '典，']);
  const letter = stopped[0].right - stopped[0].left;
  stopped.forEach((word, at) =>
    expect(Math.abs(word.left + letter / 2 - notes[at].x)).toBeLessThan(0.05 * D));
  // No hyphen between Chinese syllables, one between those of a word.
  await expect(page.locator('.jianpu-hyphen')).toHaveCount(0);
  await drawn(page, GRACE);
  await expect(page.locator('.jianpu-system').first().locator('.jianpu-hyphen')).toHaveCount(2);
});

test('the key and the time stand above the first system, once', async ({ page }) => {
  await drawn(page, GRACE);
  await expect(page.locator('.jianpu-key')).toHaveText(['1=', 'F']);
  await expect(page.locator('.jianpu-meter')).toHaveText(['3', '4']);
  await expect(page.locator('.jianpu-key-sign')).toHaveCount(0);
  // The flat of the key is before its letter.
  await drawn(page, DENSE);
  await expect(page.locator('.jianpu-key')).toHaveText(['1=', 'B']);
  const [one, sign, letter] = await Promise.all(
    ['.jianpu-key >> nth=0', '.jianpu-key-sign', '.jianpu-key >> nth=1'].map((name) => page.locator(name).boundingBox()));
  expect(sign.x).toBeGreaterThan(one.x + one.width - 1);
  expect(letter.x).toBeGreaterThan(sign.x + sign.width - 1);
});

test('a tie goes on in the next system', async ({ page }) => {
  const { systems, sheet, D } = await drawn(page, DENSE);
  const [, second, third] = systems;
  expect(second.arcs).toHaveLength(1);
  expect(sheet.width - second.arcs[0].right).toBeLessThan(0.2 * D);
  expect(third.arcs).toHaveLength(1);
  expect(third.arcs[0].left).toBeLessThan(0.2 * D);
});

test('larger notes break the systems at a bar line, and no word is lost', async ({ page }) => {
  const small = await drawn(page, GRACE, { width: 500, size: 14 });
  const large = await drawn(page, GRACE, { width: 500, size: 14, zoom: 2 });
  expect(large.systems.length).toBeGreaterThan(small.systems.length);
  expect(large.factor).toBeGreaterThan(1.3 * small.factor);
  for (const { items } of large.systems) expect(items.at(-1).bar).toBeTruthy();
  const all = ({ systems }) => systems.flatMap(({ digits }) => [...digits]).join('');
  expect(all(large)).toBe(all(small));
  const words = ({ systems }) => systems.flatMap((system) => system.words.flat()).filter(Boolean).map((word) => word.text);
  expect(words(large)).toEqual(words(small));
});

test('it is drawn in the colour of the text, with few elements', async ({ page }) => {
  const { nodes } = await drawn(page, GRACE);
  expect(nodes).toBeLessThan(90);
  const colours = await page.locator('#tune svg').evaluate((svg) =>
    [...svg.querySelectorAll('text, path')].map((node) => getComputedStyle(node).fill));
  expect(new Set(colours)).toEqual(new Set(['rgb(1, 2, 3)']));
});

test('a staff that was here before leaves nothing behind', async ({ page }) => {
  await drawn(page, GRACE);
  await page.addScriptTag({ path: 'node_modules/abcjs/dist/abcjs-basic-min.js' });
  const result = await page.evaluate((tune) => {
    const element = document.getElementById('tune');
    const height = element.getBoundingClientRect().height;
    window.engraveAbc(window.ABCJS, element, tune.replace(/^%%jianpu.*\n/, ''), 'sans-serif 18', 1);
    const staffs = element.querySelectorAll('.abcjs-staff').length;
    window.engraveAbc(null, element, tune, 'sans-serif 18', 1);
    return {
      staffs, left: element.querySelectorAll('.abcjs-staff').length,
      grown: element.getBoundingClientRect().height - height,
    };
  }, GRACE);
  expect(result.staffs).toBeGreaterThan(0);
  expect(result.left).toBe(0);
  expect(Math.abs(result.grown)).toBeLessThan(1);
});

test('a PowerPoint file gets a picture of it, in the colour of the design', async ({ page }) => {
  await page.setContent('<div></div>');
  const drawing = {
    staff: GRACE, vocal_font: 'sans-serif 22', scale: 1, width: 1240, color: 'ff0000', shadow: null,
  };
  const inline = readFileSync('assets/staff_export_inline.js', 'utf8')
    .replace('/*CANTARA_ENGRAVE*/', () => JIANPU + ENGRAVE)
    .replace('__DRAWING__', () => JSON.stringify(drawing))
    // Not there, and not asked for.
    .replace('__ABCJS_URL__', '"/no-engraver.js"');
  const picture = await page.evaluate(async (inline) => {
    const Script = (async () => {}).constructor;
    const answer = await new Script(inline)();
    if (!answer.ok) return answer;
    const image = new Image();
    image.src = answer.data;
    await image.decode();
    const canvas = Object.assign(document.createElement('canvas'), { width: image.width, height: image.height });
    const context = canvas.getContext('2d');
    context.drawImage(image, 0, 0);
    const { data } = context.getImageData(0, 0, image.width, image.height);
    let drawn = 0;
    let other = 0;
    for (let at = 0; at < data.length; at += 4) {
      if (data[at + 3] < 200) continue;
      drawn += 1;
      if (data[at] < 250 || data[at + 1] > 5 || data[at + 2] > 5) other += 1;
    }
    return { ok: true, width: image.width, height: image.height, drawn, other };
  }, inline);
  expect(picture).toMatchObject({ ok: true, width: 3720, other: 0 });
  expect(picture.drawn).toBeGreaterThan(20_000);
  expect(picture.height).toBeLessThan(picture.width);
});

// ── In the program ─────────────────────────────────────────────────────────

test('a phone in the network is shown the digits, and fetches no engraver', async ({ page, request }) => {
  const fetched = [];
  page.on('request', (asked) => fetched.push(asked.url()));
  await show(request, 'plain digits');
  const stage = await open(page, '/');
  await expect(stage.locator('.jianpu-digits')).toHaveText('11171223', { timeout: 15000 });
  await expect(stage.locator('.jianpu-key')).toHaveText(['1=', 'F']);
  expect(fetched.filter((url) => url.includes('abcjs'))).toEqual([]);
});

test.describe('in the settings', () => {
  test.use({ baseURL: WEB, locale: 'en-US' });

  /// Written in F major.
  const SONG = 'Amazing Grace';

  test.beforeEach(async ({ page }) => {
    await page.route('**/abcjs-basic-min.js', (route) =>
      route.fulfill({ path: 'node_modules/abcjs/dist/abcjs-basic-min.js' }));
  });

  const higher = (page) =>
    page.locator('.transpose-control').getByRole('button', { name: 'Half a tone higher', exact: true });
  const choose = (page) => page.locator('.selection_item').filter({ hasText: SONG }).last().click();

  test('they are for every page with notes, but not for the slides', async ({ page }) => {
    await openLibrary(page);
    await page.goto('/Cantara/settings');
    await page.locator('#settings-jianpu').check();

    await openLibrary(page);
    const fetched = [];
    page.on('request', (asked) => fetched.push(asked.url()));
    await choose(page);
    await page.locator('.detail-tabs button').nth(1).click();
    const notes = page.locator('.detail-song-notation');
    const digits = async () => (await notes.locator('.jianpu-digits').allTextContents()).join('');
    await expect(notes.locator('.jianpu-key')).toHaveText(['1=', 'F']);
    await expect(notes.locator('.abcjs-staff')).toHaveCount(0);
    const before = await digits();
    expect(before).toMatch(/^51313216/);

    // In another key it is 1= that changes, and nothing else.
    const dots = await notes.locator('.jianpu-octaves').count();
    await higher(page).click();
    await expect(notes.locator('.jianpu-key')).toHaveText(['1=', 'G']);
    await expect(notes.locator('.jianpu-key-sign')).toHaveCount(1);
    await higher(page).click();
    await expect(notes.locator('.jianpu-key-sign')).toHaveCount(0);
    expect(await digits()).toBe(before);
    expect(await notes.locator('.jianpu-octaves').count()).toBe(dots);

    // The PDF is made of the same.
    await page.locator('#detail-export').click();
    await page.locator('[data-export="pdf-notes"]').click();
    const download = page.waitForEvent('download');
    await page.locator('.element-export .primary').click();
    const bytes = readFileSync(await (await download).path());
    expect(bytes.subarray(0, 5).toString()).toBe('%PDF-');
    expect(bytes.length).toBeGreaterThan(150_000);
    expect(fetched.filter((url) => url.includes('abcjs'))).toEqual([]);

    await openSelection(page);
    await choose(page);
    await page.locator('.selected-item').click();
    await page.getByRole('button', { name: 'Specific' }).click();
    await page.locator('.song-options-content select').selectOption('notes');
    const slide = page.locator('.presentation-preview');
    await slide.click();
    await expect(slide.locator('.abcjs-staff').first()).toBeAttached();
    await expect(slide.locator('.jianpu')).toHaveCount(0);
  });

  test('and for the slides in the slide settings', async ({ page }) => {
    await openLibrary(page);
    await page.goto('/Cantara/settings');
    await page.locator('#settings-slides').getByRole('button', { name: 'Edit' }).click();
    await page.locator('#slides-jianpu').check();
    await page.locator('.bottom-bar button').click();
    await expect(page.locator('.slide-settings-summary')).toContainText('Jianpu');

    await openSelection(page);
    await choose(page);
    await page.locator('.selected-item').click();
    await page.getByRole('button', { name: 'Specific' }).click();
    await page.locator('.song-options-content select').selectOption('notes');
    const slide = page.locator('.presentation-preview');
    await slide.click();
    await expect(slide.locator('.jianpu-key').first()).toHaveText('1=');
    const digits = slide.locator('.jianpu-digits').first();
    const before = await digits.textContent();
    await higher(page).click();
    await higher(page).click();
    await expect(slide.locator('.jianpu-key').nth(1)).toHaveText('G');
    await expect(digits).toHaveText(before);
    // On the slide, all of it.
    await slide.scrollIntoViewIfNeeded();
    const around = await slide.boundingBox();
    const notes = await slide.locator('svg.jianpu').first().boundingBox();
    expect(notes.width).toBeGreaterThan(around.width / 2);
    expect(notes.x).toBeGreaterThanOrEqual(around.x);
    expect(notes.x + notes.width).toBeLessThanOrEqual(around.x + around.width + 1);
    expect(notes.y).toBeGreaterThanOrEqual(around.y);
    expect(notes.y + notes.height).toBeLessThanOrEqual(around.y + around.height + 1);
    await slide.screenshot({ path: test.info().outputPath('slide.png') });
  });
});
