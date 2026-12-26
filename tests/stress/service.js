// The service that is presented, and where it has to stand.
//
// What a surface shows is never compared with what the program says it shows,
// but with this: a second, far simpler account of the same button presses. The
// songs are made here as well, so that which words belong to which slide is
// not taken from the program either.

import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

/// How many verses each song has. On its slides come the title, the verses, and
/// an empty one at the end.
const SONGS = { A: 4, B: 2, C: 6, D: 3 };

/// The mark of a slide: the song and the verse. Number 0 is the title.
const mark = (song, verse) => `${song}${String(verse).padStart(2, '0')}`;

/// Every mark in a text, each once.
export const marksIn = (text) => [...new Set(text.match(/\b[A-D]\d\d\b/g) || [])].sort();

/// Writes the songs, each verse with its mark in it.
export function writeSongs(library) {
  mkdirSync(library, { recursive: true });
  for (const [song, verses] of Object.entries(SONGS)) {
    const text = Array.from({ length: verses }, (_, verse) =>
      `The verse ${mark(song, verse + 1)} is sung\nand everybody sees it.`);
    writeFileSync(join(library, `${song}.song`), `#title: ${mark(song, 0)}\n\n${text.join('\n\n')}\n`);
  }
}

export class Service {
  constructor() {
    this.slides = Object.entries(SONGS).flatMap(([song, verses], chapter) =>
      Array.from({ length: verses + 2 }, (_, verse) => ({
        chapter,
        // A verse has the beginning of the next one under it.
        marks: [verse, ...(verse > 0 ? [verse + 1] : [])]
          .filter((number) => number <= verses)
          .map((number) => mark(song, number))
          .join(),
      })));
    this.chapters = Object.keys(SONGS).length;
    this.end();
  }

  /// As it is at this moment.
  copy() {
    return Object.assign(Object.create(Service.prototype), this);
  }

  start() {
    this.running = true;
    this.at = 0;
    this.black = false;
  }

  end() {
    this.running = false;
  }

  next() {
    this.at = Math.min(this.at + 1, this.slides.length - 1);
  }

  previous() {
    this.at = Math.max(this.at - 1, 0);
  }

  chapter(chapter) {
    this.at = this.slides.findIndex((slide) => slide.chapter === chapter);
  }

  toggleBlack() {
    this.black = !this.black;
  }

  /// The marks on the slide, as `marksIn` finds them.
  get marks() {
    return this.slides[this.at].marks;
  }

  get counter() {
    return `${this.at + 1} / ${this.slides.length}`;
  }
}
