// Puts the library that draws PowerPoint and OpenDocument slides into one
// folder, `node_modules/cantara-office`, which is what the program embeds.
//
// Published, it is some two hundred files that import one another by the names
// of packages, which only a bundler understands. A page can load what comes
// out of this. The files the library fetches while it works — the two parsers
// as WebAssembly, and the worker they run in — have to lie beside it, under
// the names it asks for.
//
// Run by npm after every install; see `package.json`.

import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const modules = join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'node_modules');
const target = join(modules, 'cantara-office');
const ooxml = join(modules, '@silurus', 'ooxml');
const opendocument = join(modules, '@silurus', 'ooxml-opendocument');

if (!existsSync(ooxml) || !existsSync(opendocument)) {
    console.log('bundle-office: the library is not installed; nothing to do');
    process.exit(0);
}

const { build } = await import('esbuild');

rmSync(target, { recursive: true, force: true });
mkdirSync(target, { recursive: true });

await build({
    stdin: {
        contents: `
            export { PptxPresentation } from '@silurus/ooxml/pptx';
            export { odp, createOdp } from '@silurus/ooxml-opendocument/odp';
            export { chartEx } from '@silurus/ooxml/chart-ex';
            export { threeD } from '@silurus/ooxml/three-d';
            export { tiff } from '@silurus/ooxml/tiff';
        `,
        resolveDir: modules,
    },
    bundle: true,
    format: 'esm',
    minify: true,
    // The oldest web views Cantara runs in.
    target: ['es2022', 'safari16.4', 'chrome111'],
    outfile: join(target, 'office.mjs'),
    logLevel: 'warning',
});

const beside = [
    [ooxml, 'pptx-source-worker.mjs'],
    [ooxml, 'pptx-font-demand.mjs'],
    [ooxml, 'pptx_parser_bg.wasm'],
    [opendocument, 'odp-source-module.mjs'],
    [opendocument, 'opendocument_odp_bg.wasm'],
];
for (const [source, name] of beside) {
    cpSync(join(source, 'dist', name), join(target, name));
}

// The licences ask to be kept with every copy.
const notices = [ooxml, opendocument]
    .flatMap((source) => ['LICENSE', 'THIRD_PARTY_NOTICES.md'].map((name) => join(source, name)))
    .filter((path) => existsSync(path))
    .map((path) => readFileSync(path, 'utf8'))
    .join('\n\n');
writeFileSync(join(target, 'LICENSES.txt'), notices);
console.log('bundle-office: written to node_modules/cantara-office');
