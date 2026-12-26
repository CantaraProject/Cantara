// A presentation is operated for a long time while everything around it goes
// wrong, and everybody has to end up on the same slide every time.
//
// See `docs/specs/0012-stress-test.md` for what it covers and how to read a
// run that fails.

import { expect, test } from '@playwright/test';
import { appendFileSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { MINUTES, HASTY, SEED, STRICT } from '../../playwright.stress.config.js';
import { Console, Listener, Phone } from './clients.js';
import { Display, OUTPUTS } from './display.js';
import { Network } from './network.js';
import { sleep, until } from './patience.js';
import { memoryOf, Program, socketsOf } from './program.js';
import { marksIn, Service, writeSongs } from './service.js';

/// How long everybody may take to agree when nothing is wrong, and after the
/// network was. A browser waits three seconds before it connects again, and a
/// console asks every two.
const PROMPTLY = 10000;
const RECOVERED = 25000;
/// After how long without any movement a press counts as lost.
const LOST = 4000;
const LOST_PRESS = 'a press is lost';

/// The same numbers for the same seed (mulberry32).
function randomness(seed) {
  let state = seed;
  const random = () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
  };
  const between = (least, most) => least + Math.floor(random() * (most - least + 1));
  const oneOf = (things) => things[between(0, things.length - 1)];
  const shuffled = (things) => {
    const deck = [...things];
    for (let last = deck.length - 1; last > 0; last -= 1) {
      const other = between(0, last);
      [deck[last], deck[other]] = [deck[other], deck[last]];
    }
    return deck;
  };
  return { between, oneOf, shuffled };
}

/// Everything that takes part, and what can be done to it.
class Run {
  constructor(results) {
    this.random = randomness(SEED);
    this.service = new Service();
    this.clients = [];
    this.results = results;
    this.journal = join(results, 'journal.log');
    this.agreements = [];
    this.known = {};
    this.presses = 0;
    this.began = Date.now();
    writeFileSync(this.journal, '');
  }

  note(text) {
    const at = ((Date.now() - this.began) / 1000).toFixed(1).padStart(7);
    appendFileSync(this.journal, `${at}  ${text}\n`);
  }

  /// Something that is known to go wrong has. See "What it found" in the spec.
  knownDefect(what) {
    this.note(`known defect: ${what}`);
    if (STRICT) throw new Error(`known defect: ${what}`);
    this.known[what] = (this.known[what] ?? 0) + 1;
  }

  // ── Operating the presentation ─────────────────────────────────────────

  /// Presses something, in the program's console or in a browser's, and in the
  /// account of where the service should be.
  async press(control, from = null) {
    const chapter = control === 'chapter' ? this.random.between(0, this.service.chapters - 1) : null;
    this.note(`press ${control}${chapter ?? ''}${from ? ' in the browser' : ''}`);
    const press = () => (from
      ? from.press(control, chapter)
      : this.program.press(control === 'chapter' ? `chapter&chapter=${chapter}` : control));
    const before = this.service.copy();
    this.presses += 1;
    await press();

    if (control === 'black') this.service.toggleBlack();
    else this.service[control](chapter);
    if (!HASTY) await this.taken(before, press, from);
  }

  /// Waits until the program and its windows show what was pressed, and so does
  /// the browser it was pressed in. Nobody else is waited for: a phone that is
  /// slow or gone must not hold the operator up.
  ///
  /// A press can be lost, which is known. It is lost, and not late, when all of
  /// these have stood where they were before for longer than anything here is
  /// delayed. Then it is pressed again.
  async taken(before, press, from) {
    const asked = Date.now();
    let unmoved = asked;
    let problems;
    do {
      const state = await this.program.state();
      problems = await this.operated(state, from, this.service);
      if (!problems.length) return;
      if ((await this.operated(state, from, before)).length) unmoved = Date.now();
      if (Date.now() - unmoved > LOST) {
        this.knownDefect(LOST_PRESS);
        await press();
        unmoved = Date.now();
      }
      await sleep(20);
    } while (Date.now() - asked < RECOVERED);
    throw new Error(`a press was not taken up in ${RECOVERED} ms:\n  ${problems.join('\n  ')}`);
  }

  async operate(times, from = null) {
    for (let press = 0; press < times; press += 1) {
      await this.press(this.random.oneOf(['next', 'next', 'next', 'previous', 'chapter', 'black']), from);
    }
  }

  async startService() {
    this.note('start');
    const start = () => until('the presentation cannot be started', () => this.program.ask('/start'));
    await start();
    this.service.start();
    let since = Date.now();
    await until('the windows did not open', async () => {
      const { windows, presentation } = await this.program.state();
      if (windows.length === 3) return true;
      // Now and then nothing begins, which is known.
      if (!presentation && !windows.length && Date.now() - since > 8000) {
        this.knownDefect('the start button does nothing after a presentation has ended');
        await start();
        since = Date.now();
      }
      return false;
    }, 90000);
  }

  // ── Who is connected ───────────────────────────────────────────────────

  async join(client) {
    const joined = await client;
    this.note(`${joined.name} joins`);
    this.clients.push(joined);
    return joined;
  }

  phone(path) {
    return this.join(Phone.open(this.browser, this.network.address, path));
  }

  console() {
    return this.join(Console.open(this.browser, this.network.address));
  }

  crowd(size) {
    return Promise.all(Array.from({ length: size }, () => {
      this.listeners = (this.listeners ?? 0) + 1;
      return this.join(new Listener(this.network.address, this.listeners));
    }));
  }

  async leave(client) {
    this.note(`${client.name} leaves`);
    this.clients = this.clients.filter((other) => other !== client);
    await client.close();
  }

  all(kind) {
    return this.clients.filter((client) => client instanceof kind);
  }

  // ── Whether everybody agrees ───────────────────────────────────────────

  /// What the operator sees that `service` is not: the program, its windows,
  /// and the browser, if one is used.
  async operated(state, from, service) {
    const problems = this.shown(state, service);
    const problem = await from?.problem(service).catch((error) => error.message.split('\n')[0]);
    return problem ? [...problems, `the ${from.name} it was pressed in ${problem}`] : problems;
  }

  /// What the program and its own windows show wrongly.
  shown(state, service = this.service) {
    const { problems, expect } = comparison();
    expect('the presentation', state.presentation && [state.presentation.slide, state.presentation.black],
      service.running ? [service.at, service.black] : null);
    for (const { kind, on, shows } of service.running ? state.windows : []) {
      const name = `the ${kind} on ${on}`;
      if (!shows) problems.push(`${name} does not answer`);
      else if (kind === 'console') expect(name, [shows.counter, shows.black], [service.counter, service.black]);
      else expect(name, [marksIn(shows.text).join(), shows.black], [service.marks, service.black]);
    }
    return problems;
  }

  /// Everything that is not as it should be at this moment.
  async problems() {
    const { service } = this;
    const state = await this.program.state();
    const { problems, expect } = comparison();
    expect('the windows', state.windows.map((window) => window.kind).sort(),
      service.running ? ['console', 'view', 'view'] : []);
    expect('the monitors', state.monitors.map((monitor) => monitor.name).sort(), [...this.display.plugged].sort());
    expect('the sharing', state.sharing, true);
    expect('the consoles that are counted', state.consoles, this.all(Console).length);
    problems.unshift(...this.shown(state));

    const said = await Promise.all(this.clients.map(async (client) => {
      const problem = await client.problem(service).catch((error) => error.message.split('\n')[0]);
      return problem && `${client.name} ${problem}`;
    }));
    return problems.concat(said.filter(Boolean));
  }

  /// Waits until everybody agrees, and still does a moment later.
  async agree(what, limit = PROMPTLY) {
    const asked = Date.now();
    let problems;
    for (let agreed = 0; agreed < 2;) {
      if (this.program.ended !== undefined) throw new Error(`the program has ended (${this.program.ended})`);
      if (this.program.panic) throw new Error(`the program ${this.program.panic}`);
      for (const console of this.all(Console).filter(({ torn }) => torn)) {
        this.knownDefect('a console that broke off while loading stays dead until it is reloaded');
        await console.page.reload().catch(() => {});
      }
      problems = await this.problems();
      agreed = problems.length ? 0 : agreed + 1;
      if (!agreed && Date.now() - asked > limit) {
        throw new Error(`${limit} ms after "${what}", not everybody agrees:\n  ${problems.join('\n  ')}`);
      }
      await sleep(problems.length ? 100 : 200);
    }
    const took = Date.now() - asked;
    this.agreements.push(took);
    this.note(`all agree on ${this.service.running ? `slide ${this.service.counter}` : 'nothing'} (${took} ms)`);
  }

  async endService() {
    this.note('end');
    await this.program.press('end');
    this.service.end();
    await this.agree('the end');
  }

  /// The windows that are not where they belong, and whether the program knows.
  async misplaced() {
    const { windows, pending } = await this.program.state();
    const { plugged } = this.display;
    const misplaced = windows.filter(({ kind, on, place }) => {
      const output = on?.split('#')[0];
      if (!plugged.has(output)) return true;
      const [x, y, width, height] = OUTPUTS[output].place;
      if (kind === 'view') return place.join() !== [x, y, width, height].join();
      // The console is maximised, and has a frame.
      return place[0] < x || place[1] < y || place[0] >= x + width || place[1] >= y + height;
    });
    // With both there, each view is on its own. With one gone the program
    // decides, and any screen that exists will do.
    const views = windows.filter(({ kind }) => kind === 'view').map(({ on }) => on?.split('#')[0]).sort();
    const assigned = plugged.size < Object.keys(OUTPUTS).length || views.join() === 'DUMMY1,DUMMY2';
    return { misplaced, pending, assigned };
  }

  /// "Apply now" in the settings, and every window where it then belongs.
  async applyScreens() {
    this.note('apply the screens');
    await this.program.ask('/apply-screens');
    let last;
    const arrived = async () => {
      last = await this.misplaced();
      if (last.misplaced.length || last.pending || !last.assigned) throw new Error(JSON.stringify(last));
      return true;
    };
    try {
      await until('the windows are not on their screens', arrived, 5000);
    } catch (error) {
      // The window manager moved a window off a screen that went away, and the
      // screen is back: the program goes by where it put the window, and finds
      // nothing to do. Anything else that is misplaced is not this.
      if (last.pending || !last.assigned || !last.misplaced.every(({ on }) => on && this.display.plugged.has(on.split('#')[0]))) {
        throw error;
      }
      this.knownDefect('a window is left on the wrong screen, and "apply now" does not see it');
      await this.endService();
      await this.startService();
      await until('the windows are not on their screens after a new start', arrived);
      await this.agree('a new start');
    }
  }
}

function comparison() {
  const problems = [];
  const expect = (what, shown, wanted) => {
    if (JSON.stringify(shown) !== JSON.stringify(wanted)) {
      problems.push(`${what}: ${JSON.stringify(shown)} instead of ${JSON.stringify(wanted)}`);
    }
  };
  return { problems, expect };
}

/// What can happen. Each leaves everything whole again, and everybody has to
/// agree afterwards; what happens in between is where they get the chance not to.
const EVENTS = {
  async 'somebody operates it in the program'(run) {
    await run.operate(run.random.between(3, 12));
  },

  async 'somebody operates it in a browser'(run) {
    const [console] = run.all(Console);
    await run.operate(run.random.between(3, 8), console);
  },

  async 'both operate it in turns'(run) {
    const [console] = run.all(Console);
    for (let turn = 0; turn < 3; turn += 1) {
      await run.operate(2, console);
      // One after the other. Two who press at the same moment overwrite one
      // another by design: a console sends where it stands, not what was pressed.
      await run.agree('a turn in the browser');
      await run.operate(2);
      await run.agree('a turn in the program');
    }
  },

  async 'phones come and go'(run) {
    const paths = run.random.shuffled(['/', '/stage']);
    await run.phone(paths[0]);
    await run.operate(2);
    await run.leave(run.random.oneOf(run.all(Phone)));
    await run.phone(paths[1]);
    await run.operate(2);
    await run.leave(run.random.oneOf(run.all(Phone)));
  },

  async 'a crowd comes and goes'(run) {
    const crowd = await run.crowd(run.random.between(20, 40));
    await run.operate(3);
    await run.agree('a crowd came');
    // Some while the slides change.
    await Promise.all([
      run.operate(4),
      ...crowd.map(async (listener) => {
        await sleep(run.random.between(0, 400));
        await run.leave(listener);
      }),
    ]);
  },

  async 'a console goes and another comes'(run) {
    const [console] = run.all(Console);
    await run.leave(console);
    await run.operate(2);
    await run.agree('the console left');
    await run.console();
  },

  async 'a monitor is unplugged'(run) {
    const output = run.random.oneOf(['DUMMY1', 'DUMMY2']);
    run.note(`unplug ${output}`);
    run.display.unplug(output);
    await run.operate(3);
    await run.agree(`${output} was unplugged`);
    await run.applyScreens();
    await run.operate(3);
    await run.agree('the windows moved to what is left');
    run.note(`plug ${output} in`);
    run.display.plug(output);
    await run.operate(2);
    await run.agree(`${output} was plugged in`);
    await run.applyScreens();
  },

  async 'every other monitor is unplugged'(run) {
    for (const output of run.random.shuffled(['DUMMY1', 'DUMMY2'])) {
      run.note(`unplug ${output}`);
      run.display.unplug(output);
      await run.operate(2);
    }
    await run.agree('only the operator has a screen');
    await run.applyScreens();
    for (const output of run.random.shuffled(['DUMMY1', 'DUMMY2'])) {
      run.note(`plug ${output} in`);
      run.display.plug(output);
      await run.operate(1);
    }
    await run.agree('the monitors are back');
    await run.applyScreens();
  },

  async 'a loose cable'(run) {
    const output = run.random.oneOf(['DUMMY1', 'DUMMY2']);
    for (let time = 0; time < 5; time += 1) {
      run.note(`${output} flickers`);
      run.display.unplug(output);
      await sleep(run.random.between(0, 300));
      run.display.plug(output);
      await run.operate(1);
    }
    await run.agree('the cable is in again');
    await run.applyScreens();
  },

  async 'every connection breaks'(run) {
    run.note('cut');
    run.network.cut();
    await run.operate(3);
  },

  async 'the network is gone for a while'(run) {
    run.note('refuse');
    run.network.refuse();
    await run.operate(3);
    await sleep(run.random.between(500, 3000));
    await run.operate(2);
  },

  async 'the network falls silent and comes back'(run) {
    run.note('silent');
    run.network.fallSilent();
    await run.operate(4);
    await sleep(run.random.between(500, 3000));
  },

  async 'the network falls silent and the connections are dead'(run) {
    run.note('silent');
    run.network.fallSilent();
    await run.operate(4);
    await sleep(run.random.between(500, 3000));
    run.note('cut');
    run.network.cut();
  },

  async 'the network is slow'(run) {
    run.note('slow');
    run.network.slow(50, run.random.between(200, 600));
    await run.operate(5);
    await run.agree('slowly', RECOVERED);
    await run.phone(run.random.oneOf(['/', '/stage']));
    await run.operate(3, run.all(Console)[0]);
    await run.agree('slowly, from the browser', RECOVERED);
    await run.leave(run.random.oneOf(run.all(Phone)));
  },

  async 'connections break in the middle of a message'(run) {
    run.note('tear');
    run.network.tear(100, 30000);
    for (let time = 0; time < 4; time += 1) {
      await run.operate(2);
      await sleep(run.random.between(200, 800));
    }
  },

  async 'the sharing is switched off and on'(run) {
    run.note('share off');
    await run.program.ask('/share-off');
    await until('the helper did not end', () => run.program.helper() === null);
    await run.operate(3);
    run.note('share on');
    await run.program.ask('/share-on');
  },

  async 'the helper dies'(run) {
    run.note('kill the helper');
    process.kill(run.program.helper(), 'SIGKILL');
    // The program finds out when it next has something to say to it.
    await until('the program did not notice', async () => {
      await run.press('next');
      await run.press('previous');
      return !(await run.program.state()).sharing;
    });
    run.note('share on');
    await run.program.ask('/share-on');
  },

  async 'the presentation ends and another begins'(run) {
    await run.endService();
    await run.startService();
    await run.operate(2);
  },

  async 'everything at once'(run) {
    const output = run.random.oneOf(['DUMMY1', 'DUMMY2']);
    run.note(`refuse, and unplug ${output}`);
    run.network.refuse();
    run.display.unplug(output);
    await run.operate(3);
    run.network.repair();
    const crowd = await run.crowd(15);
    run.note('silent');
    run.network.fallSilent();
    run.display.plug(output);
    await run.operate(3);
    await Promise.all(crowd.slice(0, 8).map((listener) => run.leave(listener)));
    run.note('cut');
    run.network.cut();
    run.network.repair();
    await run.operate(3);
    await run.agree('everything at once', RECOVERED);
    await run.applyScreens();
    await Promise.all(crowd.slice(8).map((listener) => run.leave(listener)));
  },
};

test(`everybody stays on the same slide for ${MINUTES} min (seed ${SEED})`, async ({ browser }, info) => {
  const folder = mkdtempSync(join(tmpdir(), 'cantara-stress-'));
  const results = info.outputPath();
  mkdirSync(results, { recursive: true });
  const run = new Run(results);
  run.browser = browser;
  console.log(`seed ${SEED}, journal in ${run.journal}`);

  try {
    writeSongs(join(folder, 'library'));
    run.display = await Display.start(folder);
    run.program = await Program.start(folder, run.display.name, join(results, 'program.log'));
    run.network = await Network.start(run.program.streamPort);
    await run.program.ask('/share-on');

    // Two are there before it begins, and one comes when it has.
    await run.phone('/');
    await run.console();
    await run.agree('nothing has begun');
    await run.startService();
    await run.phone('/stage');
    await run.crowd(3);
    await run.agree('the start', RECOVERED);
    await run.applyScreens();

    const memory = () => ({
      program: memoryOf(run.program.process.pid),
      helper: memoryOf(run.program.helper()),
    });
    const processesBefore = run.program.processes();
    const memoryBefore = memory();
    const deadline = Date.now() + MINUTES * 60000;
    let rounds = 0;
    // Whole decks rather than one draw after the other, so that a short run has
    // had everything once as well. What is begun after the time is up is only
    // what is left of the first round.
    while (Date.now() < deadline) {
      for (const name of run.random.shuffled(Object.keys(EVENTS))) {
        if (rounds > 0 && Date.now() >= deadline) break;
        run.note(`── ${name}`);
        await EVENTS[name](run);
        run.network.repair();
        await run.agree(name, RECOVERED);
      }
      rounds += 1;
    }
    const memoryAfter = memory();
    const processesAfter = run.program.processes();

    // Everybody goes, and nothing of them is left.
    for (const client of [...run.clients]) await run.leave(client);
    await until('connections are left in the helper', () => {
      const sockets = socketsOf(run.program.helper());
      if (sockets > 10) throw new Error(`${sockets} sockets`);
      return true;
    }, 30000);
    await run.agree('everybody left');

    // One now and then is known. Many are something else.
    expect(run.known[LOST_PRESS] ?? 0, 'presses that were lost').toBeLessThan(Math.max(3, run.presses / 20));

    const sorted = [...run.agreements].sort((a, b) => a - b);
    const summary = {
      seed: SEED,
      minutes: Number(((Date.now() - run.began) / 60000).toFixed(1)),
      rounds,
      presses: run.presses,
      agreements: sorted.length,
      knownDefects: run.known,
      milliseconds: { median: sorted[sorted.length >> 1], slowest: sorted.at(-1) },
      megabytes: { before: memoryBefore, after: memoryAfter },
      processes: { before: processesBefore, after: processesAfter },
    };
    writeFileSync(join(results, 'summary.json'), `${JSON.stringify(summary, null, 2)}\n`);
    console.log(JSON.stringify(summary, null, 2));
    for (const [description, times] of Object.entries(run.known)) {
      info.annotations.push({ type: 'known defect', description: `${description} (${times}×)` });
    }
  } catch (error) {
    run.note(`FAILED: ${error.message}`);
    for (const [number, client] of run.clients.entries()) {
      await client.page?.screenshot({ path: join(results, `client-${number}.png`) }).catch(() => {});
    }
    error.message += `\n\nAgain with CANTARA_STRESS_SEED=${SEED}. What led here: ${run.journal}`;
    throw error;
  } finally {
    for (const client of run.clients) await client.close().catch(() => {});
    run.network?.stop();
    run.program?.stop();
    run.display?.stop();
    const log = join(folder, 'xorg.log');
    if (existsSync(log)) copyFileSync(log, join(results, 'xorg.log'));
    rmSync(folder, { recursive: true, force: true });
  }
});
