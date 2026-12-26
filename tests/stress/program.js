// The program under test, and its control port. See `src/logic/stress.rs`.

import { spawn } from 'node:child_process';
import { createWriteStream, readdirSync, readFileSync, readlinkSync, existsSync } from 'node:fs';
import net from 'node:net';
import { until } from './patience.js';

const PROGRAM = './target/debug/cantara';

async function freePort() {
  const server = net.createServer();
  await new Promise((listening) => server.listen(0, '0.0.0.0', listening));
  const { port } = server.address();
  await new Promise((closed) => server.close(closed));
  return port;
}

export class Program {
  static async start(folder, display, log) {
    if (!existsSync(PROGRAM)) {
      throw new Error(`${PROGRAM} is not there: cargo build --features test-harness`);
    }
    const program = new Program();
    program.streamPort = await freePort();
    const control = await freePort();
    program.control = `http://127.0.0.1:${control}`;
    program.said = '';
    // In a group of its own, so that its helper goes with it.
    program.process = spawn(
      PROGRAM,
      ['--test-harness', 'stress', folder, String(control), String(program.streamPort)],
      { env: { ...process.env, DISPLAY: display }, stdio: ['ignore', 'pipe', 'pipe'], detached: true },
    );
    // Also when the run is broken off and nobody gets to stop anything.
    process.once('exit', () => program.stop());
    const file = createWriteStream(log);
    for (const stream of [program.process.stdout, program.process.stderr]) {
      stream.pipe(file, { end: false });
      stream.on('data', (data) => {
        const panic = /panicked at.*/.exec(data.toString());
        if (panic) program.panic ??= panic[0];
      });
    }
    program.process.on('exit', (code, signal) => { program.ended = `${signal || code}`; });
    program.process.on('error', (error) => { program.ended = error.message; });
    await until('the library did not come up', () => program.ask('/select'), 60000);
    return program;
  }

  async ask(path) {
    if (this.ended !== undefined) throw new Error(`the program has ended (${this.ended})`);
    const response = await fetch(`${this.control}${path}`, { signal: AbortSignal.timeout(40000) });
    const text = await response.text();
    if (!response.ok) throw new Error(`${path}: ${text}`);
    return text;
  }

  async state() {
    return JSON.parse(await this.ask('/state'));
  }

  press(control) {
    return this.ask(`/console?press=${control}`);
  }

  /// How many processes it has begun and not ended: the helper, and those of
  /// the web views.
  processes() {
    return readdirSync('/proc').filter((name) => /^\d+$/.test(name)).filter((pid) => {
      try {
        const [, parent] = /\) \S (\d+)/.exec(readFileSync(`/proc/${pid}/stat`, 'utf8'));
        return Number(parent) === this.process.pid;
      } catch {
        return false;
      }
    }).length;
  }

  /// The process that serves the network, if there is one.
  helper() {
    for (const pid of readdirSync('/proc').filter((name) => /^\d+$/.test(name))) {
      try {
        const [, parent] = /\) \S (\d+)/.exec(readFileSync(`/proc/${pid}/stat`, 'utf8'));
        if (Number(parent) === this.process.pid
          && readFileSync(`/proc/${pid}/cmdline`, 'utf8').includes('--remote-console')
          && readFileSync(`/proc/${pid}/status`, 'utf8').match(/^State:\s+[^Z]/m)) {
          return Number(pid);
        }
      } catch {
        // It ended while it was being looked at.
      }
    }
    return null;
  }

  stop() {
    try {
      process.kill(-this.process.pid, 'SIGKILL');
    } catch {
      // It is gone already.
    }
  }
}

/// How many sockets a process holds.
export function socketsOf(pid) {
  return readdirSync(`/proc/${pid}/fd`).filter((fd) => {
    try {
      return readlinkSync(`/proc/${pid}/fd/${fd}`).startsWith('socket:');
    } catch {
      return false;
    }
  }).length;
}

/// How much memory a process holds, in megabytes.
export function memoryOf(pid) {
  const [, kilobytes] = /^VmRSS:\s+(\d+)/m.exec(readFileSync(`/proc/${pid}/status`, 'utf8'));
  return Math.round(kilobytes / 1024);
}
