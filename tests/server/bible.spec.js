// Translations of the Bible put onto the server in the administration: they
// are there at once, whatever their files are called.

import { test, expect } from '@playwright/test';
import { libraryWith, logIn } from './server.js';

test.use({ locale: 'en-US' });

const verses = (text) => [{ book_num: 45, chapter: 3, verse: 1, text }];

/// An archive of uncompressed files. Node has nothing to write one with.
function zip(files) {
  const crcOf = (data) => {
    let crc = ~0;
    for (const byte of data) {
      crc ^= byte;
      for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
    }
    return ~crc >>> 0;
  };
  const locals = [];
  const central = [];
  let offset = 0;
  for (const [name, text] of Object.entries(files)) {
    const data = Buffer.from(text);
    const shared = Buffer.alloc(26);
    shared.writeUInt16LE(20, 0);
    shared.writeUInt32LE(crcOf(data), 10);
    shared.writeUInt32LE(data.length, 14);
    shared.writeUInt32LE(data.length, 18);
    shared.writeUInt16LE(name.length, 22);
    const local = Buffer.concat([Buffer.from('PK\x03\x04'), shared, Buffer.from(name), data]);
    const rest = Buffer.alloc(14);
    rest.writeUInt32LE(offset, 10);
    central.push(Buffer.concat([Buffer.from('PK\x01\x02\x14\x00'), shared, rest, Buffer.from(name)]));
    locals.push(local);
    offset += local.length;
  }
  const directory = Buffer.concat(central);
  const end = Buffer.alloc(18);
  end.writeUInt16LE(central.length, 4);
  end.writeUInt16LE(central.length, 6);
  end.writeUInt32LE(directory.length, 8);
  end.writeUInt32LE(offset, 12);
  return Buffer.concat([...locals, directory, Buffer.from('PK\x05\x06'), end]);
}

test('a translation uploaded in the administration is in the settings at once', async ({ page }) => {
  const target = await libraryWith('Bibeln', {});
  await logIn(page, '/admin');
  const library = page.locator('article').filter({ has: page.locator('h6', { hasText: 'Bibeln' }) });
  await library.locator('input[type=file]').setInputFiles([
    {
      name: 'from a tool.json',
      mimeType: 'application/json',
      buffer: Buffer.from(JSON.stringify({
        translation: { id: 'ONE', name: 'Bible One', language: 'en' },
        verses: verses('What advantage then'),
      })),
    },
    {
      name: 'eng-two_usfm.zip',
      mimeType: 'application/zip',
      buffer: zip({
        'a/02-GEN.usfm': '\\id GEN\n\\h Genesis\n\\c 1\n\\v 1 In the beginning',
        'a/75-ROM.usfm': '\\id ROM\n\\h Romans\n\\c 3\n\\v 1 What advantage',
      }),
    },
  ]);
  await expect(page.locator('.admin-message')).toContainText('2');
  // One file for each, not one for each book.
  await expect.poll(async () => Boolean(await target.entryOf('ONE.bible.json'))).toBe(true);
  expect(await target.entryOf('75-ROM.usfm')).toBeFalsy();

  // Without loading the page again.
  await page.evaluate(() => { window.stillHere = true; });
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  await page.getByRole('button', { name: 'Settings' }).first().click();
  const modules = page.locator('.bible-modules li');
  await expect(modules.filter({ hasText: 'Bible One' })).toHaveCount(1);
  await expect(modules).toHaveCount(2);
  expect(await page.evaluate(() => window.stillHere)).toBe(true);

  // And for whoever comes later.
  await page.reload();
  await expect(modules).toHaveCount(2);
});
