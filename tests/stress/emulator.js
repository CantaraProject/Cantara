// Cantara on an Android phone, which is an emulator that is already running.
//
// The app is a build with `--features test-harness`. A phone starts no program
// with arguments, so the test leaves the songs and a note in the app's folder,
// for `begin_on_a_phone` in `src/logic/stress.rs`. That takes `adb root`, which
// the emulators without Google Play allow.

import { execFile, spawn } from 'node:child_process';
import { createWriteStream, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { promisify } from 'node:util';
import { sleep, until } from './patience.js';
import { freePort, Operated } from './program.js';

const PACKAGE = 'app.cantara.Cantara';
const DATA = `/data/data/${PACKAGE}`;
/// On the phone.
const CONTROL = 8431;
const STREAM = 8420;

const adb = async (...parts) =>
  (await promisify(execFile)('adb', parts, { timeout: 180000, maxBuffer: 64 * 1024 * 1024 })).stdout.trim();
const shell = (command) => adb('shell', command);

/// The one screen of a phone.
export class PhoneScreen {
  screens = [];

  plugged = new Set();

  static async start() {
    await adb('wait-for-device');
    await shell('settings put system accelerometer_rotation 0');
    await shell('settings put system user_rotation 0');
    return new PhoneScreen();
  }

  turn(quarters) {
    return shell(`settings put system user_rotation ${quarters}`);
  }

  /// Another app is in front.
  leave() {
    return shell('input keyevent KEYCODE_HOME');
  }

  goDark() {
    return shell('input keyevent KEYCODE_SLEEP');
  }

  /// Lit, unlocked, and with Cantara on it.
  async comeBack() {
    await shell('input keyevent KEYCODE_WAKEUP');
    await shell('wm dismiss-keyguard');
    await shell(`am start -W -n ${PACKAGE}/dev.dioxus.main.MainActivity`);
  }

  wifi(on) {
    return shell(`svc wifi ${on ? 'enable' : 'disable'}`);
  }

  async stop() {
    await this.turn(0).catch(() => {});
  }
}

export class App extends Operated {
  windows = ['console'];

  static async start(folder, display, log, apk) {
    const app = new App();
    await adb('root');
    await sleep(2000);
    await adb('wait-for-device');
    await adb('install', '-r', apk);
    await shell(`am force-stop ${PACKAGE}`);
    await shell(`pm clear ${PACKAGE}`);
    await shell(`appops set ${PACKAGE} MANAGE_EXTERNAL_STORAGE allow`);
    await shell(`pm grant ${PACKAGE} android.permission.POST_NOTIFICATIONS`).catch(() => {});
    await shell('settings put global hide_error_dialogs 1');
    // Nothing goes dark by itself.
    await shell('svc power stayon true');

    const note = join(mkdtempSync(join(tmpdir(), 'cantara-note-')), 'stress.txt');
    writeFileSync(note, `${CONTROL} ${STREAM}\n`);
    await shell(`mkdir -p ${DATA}/files/cantara`);
    await adb('push', join(folder, 'library'), `${DATA}/files/cantara/`);
    await adb('push', note, `${DATA}/files/cantara/stress.txt`);
    await shell(`chown -R $(stat -c %u:%g ${DATA}) ${DATA}/files && restorecon -R ${DATA}/files`);

    await adb('logcat', '-c').catch(() => {});
    app.log = spawn('adb', ['logcat'], { stdio: ['ignore', 'pipe', 'ignore'] });
    // Of what the whole phone says, only what the app does and how it ends.
    const kept = createWriteStream(log);
    createInterface({ input: app.log.stdout }).on('line', (line) => {
      const [, , pid] = line.split(/\s+/);
      if (pid !== app.pid && !/AndroidRuntime|DEBUG +:|app\.cantara|panicked/.test(line)) return;
      kept.write(`${line}\n`);
    });
    app.listen(app.log.stdout);
    process.once('exit', () => app.log.kill());

    app.streamPort = await freePort();
    const control = await freePort();
    app.control = `http://127.0.0.1:${control}`;
    await adb('forward', `tcp:${control}`, `tcp:${CONTROL}`);
    await adb('forward', `tcp:${app.streamPort}`, `tcp:${STREAM}`);

    await display.comeBack();
    app.pid = await until('Cantara did not start', () => shell(`pidof ${PACKAGE}`), 60000);
    app.watch = setInterval(async () => {
      const pid = await shell(`pidof ${PACKAGE}`).catch(() => '');
      if (pid !== app.pid) app.ended ??= pid ? 'Android started it anew' : 'it is gone from the phone';
    }, 3000);
    await until('the library did not come up', () => app.ask('/select'), 120000);
    return app;
  }

  /// Everything is one process here, the app's.
  async processes() {
    return (await shell(`ps -A -o PID,PPID | awk '$2 == ${this.pid}' | wc -l`)) * 1;
  }

  /// The browsers that are connected. In `/proc/net/tcp`, a port is written in
  /// hexadecimal digits and 01 is a connection.
  async connections() {
    const all = await shell('cat /proc/net/tcp /proc/net/tcp6');
    const port = STREAM.toString(16).toUpperCase().padStart(4, '0');
    return all.split('\n').map((line) => line.trim().split(/\s+/))
      .filter(([, local, , state]) => local?.endsWith(`:${port}`) && state === '01').length;
  }

  async memory() {
    const [, kilobytes] = /VmRSS:\s+(\d+)/.exec(await shell(`cat /proc/${this.pid}/status`));
    return { program: Math.round(kilobytes / 1024) };
  }

  stop() {
    clearInterval(this.watch);
    this.log?.kill();
    execFile('adb', ['shell', 'am', 'force-stop', PACKAGE], () => {});
  }
}
