// An X server whose monitors can be unplugged.
//
// Xorg with its dummy driver, and not Xvfb: Xvfb has one output, and monitors
// added to it with `xrandr --setmonitor` have none behind them, which GTK
// ignores. The dummy driver has sixteen outputs. Switching one off is, to every
// program on the display, what pulling its cable is: the server says that the
// screens have changed, and GTK's list of monitors is a shorter one.

import { spawn, execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { until } from './patience.js';

/// The operator's screen, the beamer, and one on the balcony. The names are the
/// driver's.
const OUTPUTS = {
  DUMMY0: { mode: '1920x1080', place: [0, 0, 1920, 1080] },
  DUMMY1: { mode: '1280x800', place: [1920, 0, 1280, 800] },
  DUMMY2: { mode: '1600x900', place: [3200, 0, 1600, 900] },
};

const CONFIGURATION = `
Section "ServerFlags"
  Option "AutoAddDevices" "false"
EndSection
Section "Device"
  Identifier "dummy"
  Driver "dummy"
  VideoRam 256000
EndSection
Section "Monitor"
  Identifier "monitor"
  HorizSync 5.0-1000.0
  VertRefresh 5.0-200.0
EndSection
Section "Screen"
  Identifier "screen"
  Device "dummy"
  Monitor "monitor"
  DefaultDepth 24
  SubSection "Display"
    Depth 24
    Virtual 4800 1080
  EndSubSection
EndSection
`;

export class XServer {
  /// The screens the two views belong on.
  screens = ['DUMMY1', 'DUMMY2'];

  static async start(folder) {
    const display = new XServer();
    const configuration = join(folder, 'xorg.conf');
    writeFileSync(configuration, CONFIGURATION);
    // The server itself and not the `Xorg` in the path, which on Debian is a
    // script that lets nobody in who does not sit at the machine.
    display.server = spawn(
      process.env.CANTARA_STRESS_XORG || '/usr/lib/xorg/Xorg',
      ['-displayfd', '3', '-config', configuration, '-logfile', join(folder, 'xorg.log'),
        '-noreset', '-nolisten', 'tcp', '-ac', '-novtswitch'],
      { stdio: ['ignore', 'ignore', 'ignore', 'pipe'] },
    );
    // Also when the run is broken off and nobody gets to stop anything.
    process.once('exit', () => display.stop());
    let failure;
    display.server.on('error', (error) => { failure = error; });
    let said = '';
    display.server.stdio[3].on('data', (data) => { said += data; });
    await until('the X server did not start; is xserver-xorg-video-dummy installed?', () => {
      if (failure) throw failure;
      return said.includes('\n');
    });
    display.name = `:${said.trim()}`;
    display.environment = { DISPLAY: display.name };

    for (const [output, { mode }] of Object.entries(OUTPUTS)) {
      // Only an output that is connected has modes, and connecting it takes one.
      if (output !== 'DUMMY0') display.xrandr('--addmode', output, mode);
    }
    display.xrandr('--output', 'DUMMY0', '--primary', '--mode', OUTPUTS.DUMMY0.mode, '--pos', '0x0');
    display.plugged = new Set(['DUMMY0']);
    display.plug('DUMMY1');
    display.plug('DUMMY2');

    // Without a window manager nothing is ever made to fill a screen.
    display.manager = spawn('openbox', ['--sm-disable'], {
      env: { ...process.env, DISPLAY: display.name, HOME: folder, XDG_CONFIG_HOME: folder },
      stdio: 'ignore',
    });
    display.manager.on('error', (error) => { failure = error; });
    await until('openbox did not start; is it installed?', () => {
      if (failure) throw failure;
      const root = execFileSync('xprop', ['-root', '_NET_SUPPORTING_WM_CHECK'], {
        env: { ...process.env, DISPLAY: display.name }, encoding: 'utf8',
      });
      return root.includes('window id');
    });
    return display;
  }

  xrandr(...options) {
    execFileSync('xrandr', options, { env: { ...process.env, DISPLAY: this.name }, stdio: 'pipe' });
  }

  /// Has the server look at its outputs again. The dummy driver takes an output
  /// for connected when it is in use, but only finds that out when asked, and
  /// GTK leaves out a monitor whose output is not connected.
  look() {
    this.xrandr('--query');
  }

  plug(output) {
    const { mode, place } = OUTPUTS[output];
    this.xrandr('--output', output, '--mode', mode, '--pos', `${place[0]}x${place[1]}`);
    this.look();
    this.plugged.add(output);
  }

  unplug(output) {
    this.xrandr('--output', output, '--off');
    this.look();
    this.plugged.delete(output);
  }

  /// Where on the desktop a monitor is, as x, y, width and height.
  placeOf(output) {
    return OUTPUTS[output].place;
  }

  /// The program goes first, or it dies of losing its display.
  stop() {
    this.manager?.kill();
    this.server?.kill();
  }
}
