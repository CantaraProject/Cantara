// Puts the current lists of public song repositories and hymnals into
// `assets/song-directory/`, from where they are compiled into Cantara: it uses
// them until it has reached the network itself. See `src/logic/song_directory.rs`.
//
//   node packaging/scripts/fetch-song-directory.mjs
//
// CI runs this before every build that is given to anybody. The copies in the
// repository are what a build without this step has, so that Cantara can be
// built without a network; committing newer ones now and then does no harm.
//
// Ends with an error if a list cannot be had, rather than shipping an old one
// unnoticed. Nothing is written unless both are there.

import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const upstream =
  process.env.SONG_DIRECTORY_URL ??
  'https://raw.githubusercontent.com/CantaraProject/song-repository-directory/master';
const target = resolve(dirname(fileURLToPath(import.meta.url)), '../../assets/song-directory');

/// What every entry of a list has to begin with, or have.
const files = { 'repositories.yml': 'url', 'hymnaries.yml': 'key' };
const attempts = 5;

async function fetched(file, field) {
  for (let attempt = 1; ; attempt++) {
    try {
      const response = await fetch(`${upstream}/${file}`, { signal: AbortSignal.timeout(30000) });
      if (!response.ok) throw new Error(`the server answered ${response.status}`);
      const text = await response.text();
      if (!new RegExp(`^(- |  )${field}: *\\S`, 'm').test(text)) {
        throw new Error(`it has no entry with "${field}"`);
      }
      return text;
    } catch (error) {
      if (attempt === attempts) throw new Error(`${file}: ${error.message}`);
      console.warn(`${file}: ${error.message}; trying again`);
      await new Promise((done) => setTimeout(done, attempt * 2000));
    }
  }
}

const texts = await Promise.all(
  Object.entries(files).map(async ([file, field]) => [file, await fetched(file, field)]),
);
mkdirSync(target, { recursive: true });
for (const [file, text] of texts) {
  writeFileSync(resolve(target, file), text);
  console.log(`${upstream}/${file} -> ${resolve(target, file)}`);
}
