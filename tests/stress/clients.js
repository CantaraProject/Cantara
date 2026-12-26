// Whoever is connected: phones that watch, consoles that operate, and a crowd.
//
// Each can say what is wrong with what it shows, compared with the `Service`:
// `problem` is an answer in words, or nothing when all is well.

import http from 'node:http';
import { serveAssets } from '../browser/service.js';
import { marksIn } from './service.js';

const wrong = (what, shown, wanted) => (shown === wanted ? null : `${what} ${shown} instead of ${wanted}`);

/// A browser on one of the two addresses that show the presentation.
export class Phone {
  static async open(browser, address, path) {
    const phone = new Phone();
    phone.name = `phone at ${path}`;
    phone.page = await browser.newPage();
    phone.shows = path === '/stage' ? '.monitor-speaker-current' : '#stage';
    await phone.page.goto(`${address}${path}`);
    return phone;
  }

  async problem(service) {
    const { text, black, connection, all } = await this.page.evaluate((shows) => ({
      text: document.querySelector(shows)?.innerText ?? '',
      all: document.querySelector('#stage').innerText,
      black: document.documentElement.dataset.blank === 'yes',
      connection: document.querySelector('#connection').dataset.state,
    }), this.shows);
    if (!service.running) return all.includes('Waiting for') ? null : `shows "${all.slice(0, 80)}" after the end`;
    return wrong('is', connection, 'open')
      ?? wrong('shows', marksIn(text).join(), service.marks)
      ?? wrong('has black', black, service.black);
  }

  close() {
    return this.page.close();
  }
}

/// A browser with the presenter console in it.
export class Console {
  static async open(browser, address) {
    const console = new Console();
    console.name = 'console';
    console.page = await browser.newPage();
    // A page that breaks off while it is loading has not got the script that
    // would load it again, which comes at its end. Only that is noted here: a
    // whole page that does not come back by itself is a failure.
    console.page.on('requestfailed', (request) => { if (request.isNavigationRequest()) console.torn = true; });
    console.page.on('requestfinished', (request) => { if (request.isNavigationRequest()) console.torn = false; });
    await serveAssets(console.page);
    await console.page.goto(`${address}/console`);
    return console;
  }

  async problem(service) {
    const { lost, counter, black } = await this.page.evaluate(() => ({
      lost: document.querySelector('#console-lost')?.hidden === false,
      counter: document.querySelector('.presenter-controls .slide-counter')?.textContent.trim() ?? null,
      black: !!document.querySelector('.chapter-select + button.contrast'),
    }));
    if (lost) return 'has lost its connection';
    if (!service.running) return wrong('counts', counter, null);
    return wrong('counts', counter, service.counter) ?? wrong('has black', black, service.black);
  }

  async press(control, chapter) {
    const bar = this.page.locator('.presenter-controls');
    // By their place in the bar: what they are called depends on the language.
    const buttons = { previous: 'button >> nth=0', next: 'button >> nth=1', black: '.chapter-select + button' };
    if (control === 'chapter') await bar.locator('.chapter-select').selectOption(String(chapter));
    else await bar.locator(buttons[control]).click();
  }

  close() {
    return this.page.close();
  }
}

/// A connection to the stream without a browser around it: enough of an
/// `EventSource` to be there by the dozen, and to see every single message.
export class Listener {
  constructor(address, name) {
    this.name = `listener ${name}`;
    // The view at `/`; the number is `logic::stress`'s.
    this.url = `${address}/events?view=00000000-0000-0000-0000-000000000003`;
    this.faults = [];
    this.connect();
  }

  connect() {
    if (this.closed) return;
    this.state = null;
    let revision = 0;
    let rest = '';
    this.request = http.get(this.url, { agent: false }, (response) => {
      response.setEncoding('utf8');
      response.on('data', (data) => {
        const messages = (rest + data).split('\n\n');
        rest = messages.pop();
        for (const message of messages.filter((text) => text.startsWith('data: '))) {
          try {
            this.state = JSON.parse(message.slice(6));
          } catch {
            this.faults.push(`cannot read "${message.slice(0, 80)}"`);
            continue;
          }
          // Nought is what is said before there is anything to show.
          if (this.state.revision !== 0 && this.state.revision <= revision) {
            this.faults.push(`was told ${this.state.revision} after ${revision}`);
          }
          revision = this.state.revision;
        }
      });
      response.on('error', () => {});
      response.on('close', () => this.again());
    });
    this.request.on('error', () => this.again());
  }

  again() {
    // An error and a close are often the same end.
    clearTimeout(this.timer);
    this.state = null;
    this.timer = setTimeout(() => this.connect(), 500);
  }

  async problem(service) {
    if (this.faults.length) return this.faults[0];
    if (!this.state) return 'is not connected';
    if (!service.running) return wrong('has running', this.state.running, false);
    const text = this.state.html.replace(/<[^>]*>/g, ' ');
    return wrong('was told', marksIn(text).join(), service.marks)
      ?? wrong('has black', this.state.blacked_out, service.black);
  }

  /// Gone without a word, as a phone that leaves the wi-fi.
  async close() {
    this.closed = true;
    clearTimeout(this.timer);
    this.request.destroy();
  }
}
