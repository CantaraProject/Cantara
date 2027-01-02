// A folder of this computer as a repository of the web build.
//
// No test can work the browser's own dialog for a folder. The page is handed
// one out of the browser's private file system instead: a real handle, which
// is listed, read and kept in the database like any other. What it does not do
// is ask for permission, so that part is put in front of it.

import { test as base, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openSelection } from './library.js';

/// A browser with a profile on the disk, as its users have. The contexts
/// Playwright opens otherwise are private windows, and there Chrome 153 crashes
/// as a whole when a page reads the handle of a folder back from its database.
const test = base.extend({
  context: async ({ playwright, launchOptions }, use, testInfo) => {
    const context = await playwright.chromium.launchPersistentContext(testInfo.outputPath('profile'), {
      ...launchOptions,
      baseURL: WEB,
      locale: 'en-US',
      serviceWorkers: 'block',
    });
    await use(context);
    await context.close();
  },
});

const SONG = '#title: Aus dem Ordner\n\nErste Zeile\n';

/// A PDF of one page that says `text`, made `padding` bytes larger by a stream
/// nobody looks at.
function pdf(text, padding = 0) {
  const words = `BT /F1 48 Tf 50 100 Td (${text}) Tj ET`;
  const objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 200] /Contents 4 0 R'
      + ' /Resources << /Font << /F1 5 0 R >> >> >>',
    `<< /Length ${words.length} >>\nstream\n${words}\nendstream`,
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',
    `<< /Length ${padding} >>\nstream\n${'x'.repeat(padding)}\nendstream`,
  ];
  let file = '%PDF-1.4\n';
  const offsets = objects.map((object, index) => {
    const offset = file.length;
    file += `${index + 1} 0 obj\n${object}\nendobj\n`;
    return offset;
  });
  const table = file.length;
  const entries = offsets.map((offset) => `${String(offset).padStart(10, '0')} 00000 n \n`);
  return `${file}xref\n0 ${objects.length + 1}\n0000000000 65535 f \n${entries.join('')}`
    + `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${table}\n%%EOF\n`;
}

/// Puts files into the folder the page will be handed.
async function write(page, files) {
  await page.evaluate(async (entries) => {
    const root = await navigator.storage.getDirectory();
    for (const [path, content] of entries) {
      let folder = await root.getDirectoryHandle('Meine Lieder', { create: true });
      const parts = path.split('/');
      const name = parts.pop();
      for (const part of parts) {
        folder = await folder.getDirectoryHandle(part, { create: true });
      }
      const file = await (await folder.getFileHandle(name, { create: true })).createWritable();
      await file.write(content);
      await file.close();
    }
  }, Object.entries(files));
}

/// Opens the library with the folder in it.
async function openWithFolder(page, files) {
  await page.addInitScript(() => {
    window.showDirectoryPicker = async () =>
      (await navigator.storage.getDirectory()).getDirectoryHandle('Meine Lieder');
    // What a browser does on a later visit: nothing is allowed before a click.
    FileSystemHandle.prototype.queryPermission = async () =>
      (localStorage.getItem('test-withheld') ? 'prompt' : 'granted');
    FileSystemHandle.prototype.requestPermission = async () => {
      localStorage.removeItem('test-withheld');
      return 'granted';
    };
  });
  await openSelection(page);
  await write(page, files);
  await page.goto('/Cantara/settings');
  await page.locator('#add-web-folder').click();
}

const folder = (page) => page.locator('article.listed-article', { hasText: 'Meine Lieder' });
const entry = (page, name) => page.locator('.selection_item', { hasText: name });
const close = (page) => page.getByRole('button', { name: 'Close', exact: true }).click();

test('a folder is read with what lies in it, and is there on the next visit', async ({ page }) => {
  await openWithFolder(page, {
    'Aus dem Ordner.song': SONG,
    'Chor/Tiefer.song': '#title: Tiefer\n\nIm Unterordner\n',
    'notiz.txt': 'not for Cantara',
  });
  await expect(folder(page)).toContainText('2');
  await close(page);
  await expect(entry(page, 'Aus dem Ordner')).toBeVisible();
  await expect(entry(page, 'Tiefer')).toBeVisible();

  await page.reload();
  await expect(entry(page, 'Tiefer')).toBeVisible();
  await expect(page.locator('#folder-access')).toHaveCount(0);
});

test('a file that changed is read again', async ({ page }) => {
  await openWithFolder(page, { 'Aus dem Ordner.song': SONG });
  await write(page, {
    'Aus dem Ordner.song': SONG.replace('Erste Zeile', 'Inzwischen anders'),
    'Neu.song': '#title: Neu\n\nDazugekommen\n',
  });
  await page.locator('#refresh-repositories').click();
  await expect(folder(page)).toContainText('2');
  await close(page);
  await expect(entry(page, 'Neu')).toBeVisible();
  await entry(page, 'Aus dem Ordner').first().click();
  const opened = page.context().waitForEvent('page');
  await page.getByRole('button', { name: /start presentation/i }).click();
  const presentation = await opened;
  await expect(presentation.locator('.slide-container')).toContainText('Aus dem Ordner');
  await presentation.locator('.presentation').click({ position: { x: 100, y: 100 } });
  await expect(presentation.locator('.slide-container').last()).toContainText('Inzwischen anders');
});

test('a folder that is withheld is asked for, and read once it is allowed', async ({ page }) => {
  await openWithFolder(page, { 'Aus dem Ordner.song': SONG });
  await close(page);
  await expect(entry(page, 'Aus dem Ordner')).toBeVisible();

  await page.evaluate(() => localStorage.setItem('test-withheld', 'yes'));
  await page.reload();
  const notice = page.locator('#folder-access');
  await expect(notice).toContainText('Meine Lieder');
  await expect(entry(page, 'Aus dem Ordner')).toHaveCount(0);

  await notice.getByRole('button', { name: 'Allow access' }).click();
  await expect(notice).toHaveCount(0);
  await expect(entry(page, 'Aus dem Ordner')).toBeVisible();
});

test('a folder that is removed is forgotten', async ({ page }) => {
  await openWithFolder(page, { 'Aus dem Ordner.song': SONG });
  const kept = () => page.evaluate(() => new Promise((resolve) => {
    const opening = indexedDB.open('cantara');
    opening.onsuccess = () => {
      const keys = opening.result.transaction('files').objectStore('files').getAllKeys();
      keys.onsuccess = () => resolve(keys.result.filter((key) => key.startsWith('folder/')).length);
    };
  }));
  await expect(folder(page)).toBeVisible();
  expect(await kept()).toBe(1);
  await folder(page).locator('span.right-justified').click();
  await expect(folder(page)).toHaveCount(0);
  await expect.poll(kept).toBe(0);
});

// Local storage, which the two tabs talk through, holds five megabytes.
test('a PDF of eight megabytes reaches the presentation', async ({ page, context }) => {
  await openWithFolder(page, { 'Grosse Noten.pdf': pdf('Noten', 8 * 1024 * 1024) });
  await expect(folder(page)).toContainText('1');
  await close(page);
  await page.locator('#searchinput').fill('Grosse Noten');
  await page.keyboard.press('Enter');
  const opened = context.waitForEvent('page');
  await page.getByRole('button', { name: /start presentation/i }).click();
  const presentation = await opened;
  await expect.poll(() => presentation.evaluate(() =>
    [...document.querySelectorAll('canvas')].some((canvas) => {
      if (!canvas.width || !canvas.height) return false;
      const { data } = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height);
      return data.some((value, at) => at % 4 === 0 && value < 64 && data[at + 3] > 0);
    })), { timeout: 15000 }).toBe(true);
});

test('a video plays from the folder, not from memory', async ({ page, context }) => {
  await openWithFolder(page, { 'Gruss.webm': 'not really a video' });
  await expect(folder(page)).toContainText('1');
  await close(page);
  await page.locator('#searchinput').fill('Gruss');
  await page.keyboard.press('Enter');
  const opened = context.waitForEvent('page');
  await page.getByRole('button', { name: /start presentation/i }).click();
  const source = await (await opened).locator('video, video source').first()
    .evaluate((video) => video.src || video.querySelector('source')?.src);
  expect(source).toMatch(/^blob:/);
  expect(await page.evaluate(async (address) => (await fetch(address)).text(), source))
    .toBe('not really a video');
});

// Three hundred megabytes are the most that is read at once.
test('of a very large folder, a picture is read when it is used', async ({ page, context }) => {
  await openWithFolder(page, { 'Aus dem Ordner.song': SONG });
  await expect(folder(page)).toContainText('1');
  const red = await page.evaluate(async () => {
    const root = await (await navigator.storage.getDirectory()).getDirectoryHandle('Meine Lieder');
    const large = await (await root.getFileHandle('Riesig.pdf', { create: true })).createWritable();
    await large.truncate(301 * 1024 * 1024);
    await large.close();
    const canvas = new OffscreenCanvas(8, 8);
    canvas.getContext('2d').fillRect(0, 0, 8, 8);
    const picture = await canvas.convertToBlob();
    const file = await (await root.getFileHandle('Rotes Meer.png', { create: true })).createWritable();
    await file.write(picture);
    await file.close();
    return picture.size;
  });
  expect(red).toBeGreaterThan(0);
  await close(page);
  await page.reload();
  await page.locator('#searchinput').fill('Rotes Meer');
  await page.keyboard.press('Enter');
  const opened = context.waitForEvent('page');
  await page.getByRole('button', { name: /start presentation/i }).click();
  await expect((await opened).locator('.slide-container img').first())
    .toHaveAttribute('src', /^data:image\/png/);
});

test('a browser without folders says why there are none', async ({ page }) => {
  await page.addInitScript(() => { delete window.showDirectoryPicker; });
  await openSelection(page);
  await page.goto('/Cantara/settings');
  await expect(page.locator('#add-web-folder')).toBeDisabled();
  await expect(page.locator('#add-web-folder')).toHaveAttribute('title', /Chrome and Edge/);
});
