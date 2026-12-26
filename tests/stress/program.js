// The program under test, and its control port. See `src/logic/stress.rs`.

import { execFileSync, spawn } from 'node:child_process';
import { createWriteStream, existsSync } from 'node:fs';
import net from 'node:net';
import { until } from './patience.js';
import { helperOf, memoryOf, processesOf, socketsOf } from './processes.js';

const WINDOWS = process.platform === 'win32';
const PROGRAM = `./target/debug/cantara${WINDOWS ? '.exe' : ''}`;

export async function freePort() {
  const server = net.createServer();
  await new Promise((listening) => server.listen(0, '0.0.0.0', listening));
  const { port } = server.address();
  await new Promise((closed) => server.close(closed));
  return port;
}

/// What the test asks of the program, wherever that runs.
export class Operated {
  said = '';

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

  /// Finds a panic in what the program says.
  listen(stream) {
    stream.on('data', (data) => {
      const panic = /panicked at.*/.exec(data.toString());
      if (panic) this.panic ??= panic[0];
    });
  }
}

/// The program on this computer.
export class Program extends Operated {
  /// What is open during a presentation.
  windows = ['console', 'view', 'view'];

  static async start(folder, display, log) {
    if (!existsSync(PROGRAM)) {
      throw new Error(`${PROGRAM} is not there: cargo build --features test-harness`);
    }
    const program = new Program();
    program.streamPort = await freePort();
    const control = await freePort();
    program.control = `http://127.0.0.1:${control}`;
    // In a group of its own, so that its helper goes with it.
    program.process = spawn(
      PROGRAM,
      ['--test-harness', 'stress', folder, String(control), String(program.streamPort), ...display.screens],
      { env: { ...process.env, ...display.environment }, stdio: ['ignore', 'pipe', 'pipe'], detached: !WINDOWS },
    );
    // Also when the run is broken off and nobody gets to stop anything.
    process.once('exit', () => program.stop());
    const file = createWriteStream(log);
    for (const stream of [program.process.stdout, program.process.stderr]) {
      stream.pipe(file, { end: false });
      program.listen(stream);
    }
    program.process.on('exit', (code, signal) => { program.ended = `${signal || code}`; });
    program.process.on('error', (error) => { program.ended = error.message; });
    await until('the library did not come up', () => program.ask('/select'), 90000);
    return program;
  }

  /// How many processes it has begun and not ended.
  processes() {
    return processesOf(this.process.pid);
  }

  /// The process that serves the network, if there is one.
  helper() {
    return helperOf(this.process.pid);
  }

  async connections() {
    return socketsOf(await this.helper());
  }

  async memory() {
    return { program: await memoryOf(this.process.pid), helper: await memoryOf(await this.helper()) };
  }

  stop() {
    try {
      if (WINDOWS) execFileSync('taskkill', ['/T', '/F', '/PID', String(this.process.pid)], { stdio: 'ignore' });
      else process.kill(-this.process.pid, 'SIGKILL');
    } catch {
      // It is gone already.
    }
  }
}
