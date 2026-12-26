// The wi-fi between the program and the browsers, and what goes wrong with it.
//
// A TCP proxy in front of the program's port. Every browser of the test comes
// through here; the control port does not, so that the test can go on operating
// the presentation while nobody can see it.

import net from 'node:net';

export class Network {
  static async start(port) {
    const network = new Network();
    network.links = new Set();
    network.target = port;
    network.repair();
    network.server = net.createServer((client) => network.connect(client));
    await new Promise((listening) => network.server.listen(0, '127.0.0.1', listening));
    network.address = `http://127.0.0.1:${network.server.address().port}`;
    return network;
  }

  connect(client) {
    if (this.refusing) {
      client.resetAndDestroy();
      return;
    }
    const upstream = net.connect(this.target, '127.0.0.1');
    const link = { client, upstream, budget: this.budget() };
    this.links.add(link);
    const end = () => {
      this.links.delete(link);
      client.destroy();
      upstream.destroy();
    };
    for (const socket of [client, upstream]) {
      socket.setNoDelay(true);
      // The error of one end is the end of the other, and nothing else.
      socket.on('error', end);
      socket.on('close', end);
    }
    this.pass(link, client, upstream);
    this.pass(link, upstream, client);
    if (this.silent) hold(link);
  }

  /// Hands on what `from` says to `to`, in order and as late as it is told.
  pass(link, from, to) {
    const waiting = [];
    let due = 0;
    const deliver = () => {
      const chunk = waiting.shift();
      if (to.destroyed) return;
      if (chunk === null) {
        to.end();
        return;
      }
      if (chunk.length > link.budget) {
        // In the middle of a message, which is where a connection breaks.
        to.write(chunk.subarray(0, link.budget), () => reset(link));
        return;
      }
      link.budget -= chunk.length;
      if (!to.write(chunk)) {
        from.pause();
        to.once('drain', () => this.silent || from.resume());
      }
    };
    const take = (chunk) => {
      waiting.push(chunk);
      due = Math.max(due, Date.now() + this.delay());
      // Whichever timer comes first takes what has waited longest, so two that
      // are due in the same millisecond cannot change places.
      setTimeout(deliver, due - Date.now());
    };
    from.on('data', take);
    from.on('end', () => take(null));
  }

  /// Every connection breaks at once, and new ones are taken.
  cut() {
    for (const link of [...this.links]) reset(link);
  }

  /// Nobody gets in, and whoever was in is thrown out.
  refuse() {
    this.refusing = true;
    this.cut();
  }

  /// Nothing comes through and nobody is told: a phone out of reach.
  fallSilent() {
    this.silent = true;
    this.links.forEach(hold);
  }

  /// Everything takes between `least` and `most` milliseconds, each way.
  slow(least, most) {
    this.delay = () => least + Math.random() * (most - least);
  }

  /// New connections break after so many bytes, those there are right now.
  tear(least, most) {
    this.budget = () => Math.round(least + Math.random() * (most - least));
    this.cut();
  }

  /// All is well again. What had been held back arrives.
  repair() {
    this.refusing = false;
    this.delay = () => 0;
    this.budget = () => Infinity;
    const wasSilent = this.silent;
    this.silent = false;
    this.links.forEach((link) => {
      link.budget = Infinity;
      if (wasSilent) {
        link.client.resume();
        link.upstream.resume();
      }
    });
  }

  stop() {
    this.cut();
    this.server.close();
  }
}

function hold(link) {
  link.client.pause();
  link.upstream.pause();
}

/// A connection that breaks rather than ends.
function reset(link) {
  link.client.resetAndDestroy();
  link.upstream.resetAndDestroy();
}
