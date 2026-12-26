// What the program under test is shown on, and how it is disturbed.
//
// On a computer these are three monitors, of which two can be unplugged. How
// that is done is different on every system, and what follows from it is not:
// for every program, the monitor is gone. A phone has one screen, which turns,
// goes dark and is taken by other apps instead. See `emulator.js` for that.

import { execFileSync, spawn } from 'node:child_process';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { XServer } from './display-linux.js';

export async function startDisplay(folder) {
  switch (process.platform) {
    case 'win32': return WindowsMonitors.start();
    case 'darwin': return MacMonitors.start(folder);
    default: return XServer.start(folder);
  }
}

/// Monitors that a helper plugs in and unplugs: one command a line, and each
/// answered with the monitors there are now.
class HelpedMonitors {
  environment = {};

  constructor(command, parts) {
    this.helper = spawn(command, parts, { stdio: ['pipe', 'pipe', 'inherit'] });
    process.once('exit', () => this.stop());
    this.waiting = [];
    this.helper.on('error', (error) => this.#answer({ error: error.message }));
    this.helper.on('exit', (code) => this.#answer({ error: `it has ended (${code})` }));
    createInterface({ input: this.helper.stdout }).on('line', (line) => this.#answer(JSON.parse(line)));
  }

  #answer(answer) {
    this.waiting.shift()?.(answer);
  }

  async tell(command) {
    const { monitors, error } = await new Promise((answered) => {
      this.waiting.push(answered);
      this.helper.stdin.write(`${command}\n`);
    });
    if (error) throw new Error(`the monitors, asked to "${command}": ${error}`);
    this.monitors = monitors.filter(({ attached }) => attached !== false);
    this.plugged = new Set(this.monitors.map(({ name }) => name));
    return monitors;
  }

  /// To the right of the operator's screen, one after the other. The system may
  /// close the gap one leaves, so where a monitor is has to be asked.
  async arrange() {
    const { place: [, , width] } = this.monitors.find(({ main }) => main);
    const [first, second] = this.screens;
    this.wanted = { [first]: [width, 0, 1280, 800], [second]: [width + 1280, 0, 1600, 900] };
    await this.plug(first);
    await this.plug(second);
  }

  plug(screen) {
    return this.tell(`plug ${this.nameFor(screen)} ${this.wanted[screen].join(' ')}`);
  }

  unplug(screen) {
    return this.tell(`unplug ${this.nameFor(screen)}`);
  }

  placeOf(screen) {
    return this.monitors.find(({ name }) => name === screen).place;
  }

  stop() {
    this.helper.kill();
  }
}

class WindowsMonitors extends HelpedMonitors {
  static async start() {
    const display = new WindowsMonitors('powershell', [
      '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', 'tests/stress/monitors.ps1']);
    const virtual = (await display.tell('list')).filter(({ driver }) => driver.includes('Virtual Display'));
    if (virtual.length < 2) {
      throw new Error('there are no two virtual monitors: tests/stress/install-monitors.ps1');
    }
    display.screens = virtual.slice(0, 2).map(({ name }) => name);
    await display.arrange();
    return display;
  }

  nameFor(screen) {
    return screen;
  }
}

class MacMonitors extends HelpedMonitors {
  static async start(folder) {
    const helper = join(folder, 'monitors');
    execFileSync('clang', ['-fobjc-arc', '-framework', 'Foundation', '-framework', 'CoreGraphics',
      'tests/stress/monitors.m', '-o', helper]);
    const display = new MacMonitors(helper, []);
    await display.tell('list');
    // By their product numbers, which is what `tao` and so Cantara calls them.
    display.screens = ['Monitor #4711', 'Monitor #4712'];
    await display.arrange();
    return display;
  }

  nameFor(screen) {
    return screen.split('#')[1];
  }
}
