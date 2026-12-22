// Puts a compressed copy beside every text file and WebAssembly module of a
// web build: `app.wasm.br` and `app.wasm.gz` next to `app.wasm`.
//
// `cantara-server` sends those to browsers that take them. The program itself
// is several megabytes, so compressing it as well as possible is worth the
// seconds it takes — once here, rather than on every request. Node does it,
// because every build of the web app has Node already.
//
//   node packaging/scripts/precompress-web.mjs <web build>

import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { brotliCompress, constants, gzip } from 'node:zlib';

const root = process.argv[2];
if (!root) {
  console.error('usage: precompress-web.mjs <web build>');
  process.exit(2);
}

const files = readdirSync(root, { recursive: true, withFileTypes: true })
  .filter((entry) => entry.isFile() && /\.(wasm|m?js|css|html|svg|json|txt)$/.test(entry.name))
  .map((entry) => join(entry.parentPath, entry.name));

let before = 0;
let after = 0;
await Promise.all(
  files.map(async (file) => {
    const content = readFileSync(file);
    const [br, gz] = await Promise.all([
      promisify(brotliCompress)(content, {
        params: {
          [constants.BROTLI_PARAM_QUALITY]: 11,
          [constants.BROTLI_PARAM_LGWIN]: 24,
          [constants.BROTLI_PARAM_SIZE_HINT]: content.length,
        },
      }),
      promisify(gzip)(content, { level: 9 }),
    ]);
    writeFileSync(`${file}.br`, br);
    writeFileSync(`${file}.gz`, gz);
    before += content.length;
    after += br.length;
  }),
);
console.log(`${files.length} files: ${before} bytes, ${after} with brotli`);
