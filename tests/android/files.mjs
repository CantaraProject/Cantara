// Files in and out of Cantara on a running emulator: a selection as a PDF, and
// a file from the phone into the library.
//
//     node tests/android/files.mjs <cantara.apk> <output dir>
//
// Both pass through Android itself, the fonts of the phone, its share sheet
// and its file picker, so nothing that runs on another system says anything
// about them. The page is driven through the web view's own debugging port,
// which an emulator that allows `adb root` opens for every app.

import { _android } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const PACKAGE = 'app.cantara.Cantara';
const DATA = `/data/data/${PACKAGE}`;
const LIBRARY = '/sdcard/CantaraTest';
const SONGS = ['Amazing Grace.song.yml', 'Banner.png', 'example.md'];

const [apk, out] = process.argv.slice(2);
if (!apk || !out) {
  console.error('usage: node tests/android/files.mjs <cantara.apk> <output dir>');
  process.exit(2);
}

const adb = (...parts) =>
  execFileSync('adb', parts, { maxBuffer: 256 * 1024 * 1024, timeout: 120_000 });
const shell = (command) => adb('shell', command).toString().trim();
const pause = (seconds) => new Promise((done) => setTimeout(done, seconds * 1000));
const processId = () => {
  try {
    return shell(`pidof ${PACKAGE}`);
  } catch {
    return '';
  }
};

async function until(condition, what, seconds = 60) {
  const end = Date.now() + seconds * 1000;
  while (Date.now() < end) {
    const found = await condition();
    if (found) {
      console.log(`ok: ${what}`);
      return found;
    }
    await pause(1);
  }
  throw new Error(`not so after ${seconds}s: ${what}`);
}

// What does not come to an end by itself, as a page that Android has paused.
function within(seconds, promise, what) {
  let timer;
  const late = new Promise((_, refuse) => {
    timer = setTimeout(() => refuse(new Error(`${what} took more than ${seconds}s`)), seconds * 1000);
  });
  return Promise.race([promise, late]).finally(() => clearTimeout(timer));
}

// A tap where the element is, wherever it has scrolled to: what is tested
// here is not the layout.
const press = (locator) => locator.evaluate((element) => element.click());

// Taps on what Android itself shows, if it is there: other apps have no page.
function tapOn(text) {
  shell('uiautomator dump /sdcard/screen.xml >/dev/null 2>&1 || true');
  const screen = shell('cat /sdcard/screen.xml 2>/dev/null || true');
  writeFileSync(join(out, 'picker.xml'), screen);
  const node = screen
    .split('<node ')
    .find((node) => text.test(node.match(/ text="([^"]*)"/)?.[1] ?? '') && !node.includes(PACKAGE));
  const box = node?.match(/bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/)?.slice(1).map(Number);
  if (!box) {
    const seen = [...screen.matchAll(/ text="([^"]+)"/g)].map((found) => found[1]);
    console.log(`on the screen: ${seen.slice(0, 25).join(' | ')}`);
    return false;
  }
  shell(`input tap ${(box[0] + box[2]) >> 1} ${(box[1] + box[3]) >> 1}`);
  return true;
}

function prepare() {
  adb('wait-for-device');
  adb('root');
  adb('wait-for-device');
  adb('install', '-r', apk);
  shell(`am force-stop ${PACKAGE}`);
  shell(`pm clear ${PACKAGE}`);
  shell(`appops set ${PACKAGE} MANAGE_EXTERNAL_STORAGE allow`);
  shell('settings put global hide_error_dialogs 1');

  shell(`rm -rf ${LIBRARY} /sdcard/Download/Picked.song.yml && mkdir -p ${LIBRARY}`);
  for (const song of SONGS) adb('push', `testfiles/${song}`, `${LIBRARY}/${song}`);
  adb('push', 'testfiles/Sei nicht stolz auf das, was du bist.song.yml', '/sdcard/Download/Picked.song.yml');
  // What root writes passes Android's list of files by, and the picker shows that
  // list. Shortly after the start Android goes through all of them by itself.
  const scanned = shell('content call --uri content://media --method scan_volume --arg external_primary');
  console.log(`the files on the phone are listed anew: ${scanned}`);

  const settings = {
    repositories: [
      {
        name: 'Songs',
        removable: true,
        writing_permissions: true,
        repository_type: { LocaleFilePath: LIBRARY },
      },
    ],
    wizard_completed: true,
  };
  const local = join(mkdtempSync(join(tmpdir(), 'cantara-')), 'settings.json');
  writeFileSync(local, JSON.stringify(settings));
  shell(`mkdir -p ${DATA}/files/cantara`);
  adb('push', local, `${DATA}/files/cantara/settings.json`);
  shell(`chown -R $(stat -c %u:%g ${DATA}) ${DATA}/files && restorecon -R ${DATA}/files`);
  adb('logcat', '-c');
}

async function open() {
  shell('input keyevent KEYCODE_WAKEUP');
  shell('wm dismiss-keyguard');
  shell(`am start -W -n ${PACKAGE}/dev.dioxus.main.MainActivity`);
  const [device] = await _android.devices();
  device.setDefaultTimeout(120_000);
  const page = await (await device.webView({ pkg: PACKAGE })).page();
  page.setDefaultTimeout(60_000);
  await page.locator('.selection_item').first().waitFor({ state: 'attached' });
  return { device, page };
}

async function exportSelection(page) {
  const chosen = page.locator('.selection_item.selected-item');
  for (const [index, name] of ['Amazing Grace', 'Banner', 'example'].entries()) {
    await page.locator('#searchinput').fill(name);
    await press(page.locator('.search-result-title').first());
    await until(async () => (await chosen.count()) === index + 1, `${name} is in the running order`);
  }
  const before = processId();
  await press(page.locator('#export-selection'));
  await press(page.locator('.export-category[data-category="pdf"]'));
  await until(
    () => page.locator('.export-menu-actions .primary').isEnabled(),
    'the slides are ready',
    120,
  );
  await press(page.locator('.export-menu-actions .primary'));
  const shared = await until(
    () => {
      if (processId() !== before) throw new Error('Cantara was gone while the PDF was made');
      return shell(`ls ${DATA}/cache/shared 2>/dev/null || true`);
    },
    'a file is offered to be shared',
    180,
  );
  const pdf = adb('exec-out', `cat '${DATA}/cache/shared/${shared.split('\n')[0]}'`);
  writeFileSync(join(out, 'selection.pdf'), pdf);
  if (pdf.subarray(0, 5).toString() !== '%PDF-') throw new Error(`${shared} is no PDF`);
  console.log(`ok: ${shared} is a PDF of ${pdf.length} bytes`);
}

async function addFile(page) {
  await press(page.locator('#view-mode-toggle'));
  await press(page.locator('#new-element'));
  await press(page.locator('input[name="new-element-kind"]').last());
  // A real click: a page may open a file picker only for one.
  await page.locator('#new-element-files').click();
  await until(() => tapOn(/Picked/), 'the file is chosen in the picker of Android');
  await until(
    () => page.locator('.export-menu-actions .primary').isEnabled(),
    'the file was handed over',
  );
  await press(page.locator('.export-menu-actions .primary'));
  await until(
    () => shell(`ls ${LIBRARY}`).includes('Picked.song.yml'),
    'the file is in the library',
  );
  const there = adb('exec-out', `cat ${LIBRARY}/Picked.song.yml`);
  const original = adb('exec-out', 'cat /sdcard/Download/Picked.song.yml');
  if (!there.equals(original)) throw new Error('the file is not what was picked');
  await page.locator('.modal-overlay').waitFor({ state: 'detached' });
  await press(page.locator('#view-mode-toggle'));
}

mkdirSync(out, { recursive: true });
let failed = false;
let opened;
try {
  prepare();
  // The first web view of a fresh emulator is not always announced.
  opened = await within(120, open(), 'the start').catch((problem) => {
    console.log(`once more: ${problem.message}`);
    shell(`am force-stop ${PACKAGE}`);
    return within(200, open(), 'the start');
  });
  const steps = {
    'a file into the library': () => addFile(opened.page),
    // Last, because the share sheet then lies over the app.
    'a selection as a PDF': () => exportSelection(opened.page),
  };
  for (const [name, step] of Object.entries(steps)) {
    try {
      if (!processId()) opened = await within(200, open(), 'the start');
      console.log(`${name}: from ${shell('date +%T')}, process ${processId()}`);
      await within(400, step(), name);
    } catch (problem) {
      failed = true;
      console.log(`::error::${name}: ${problem.message}`);
      const dialog = opened.page.evaluate(
        () => document.querySelector('.modal-overlay')?.innerText.slice(0, 600),
      );
      const shown = await within(10, dialog, 'the page').catch(String);
      console.log(`the dialog: ${shown}`);
      console.log(`at ${shell('date +%T')}, process ${processId() || 'gone'}`);
      writeFileSync(join(out, `${name.replaceAll(' ', '-')}.png`), adb('exec-out', 'screencap -p'));
    }
  }
} catch (problem) {
  failed = true;
  console.log(`::error::${problem.stack}`);
} finally {
  const log = adb('logcat', '-b', 'main,system,crash,events', '-d').toString();
  writeFileSync(join(out, 'logcat.txt'), log);
  writeFileSync(join(out, 'screenshot.png'), adb('exec-out', 'screencap -p'));
  if (failed) {
    // The artifact has all of it; this is for a look at the run alone.
    const trouble =
      /panicked|FATAL|Fatal signal|Abort message|backtrace| F DEBUG|lowmemorykiller|lmkd|(Killing|died|Process|Start proc|ANR|WIN DEATH|finishing).*(antara|webview)|RustStdoutStderr.*(WARN|ERROR|panic)|chromium.*(ERROR|CONSOLE)|Render process/i;
    console.log(log.split('\n').filter((line) => trouble.test(line)).slice(-200).join('\n'));
    console.log('--- what Cantara wrote down');
    console.log(shell(`tail -n 60 ${DATA}/files/cantara/logs/cantara.log || true`));
  }
}
process.exit(failed ? 1 : 0);
