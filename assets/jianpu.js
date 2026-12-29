// Draws a tune in numbered notation (jianpu, 简谱), as it is read in China.
//
// Put in front of `engrave.js`, which hands a tune over to `drawJianpu` when
// it says `%%jianpu`. It reads the ABC that the song library writes, so that a
// tune reaches every page the same way whichever notation it is shown in, and
// it needs no abcjs: half a megabyte that a phone in the network does not have
// to fetch. The rules it follows are in `docs/specs/0013-jianpu.md`.
//
// Three steps, each a function of its own: `readTune` (what is sung),
// `spellTune` (which digits, dashes and lines say so) and `drawJianpu` (where
// they go). The first two need no browser.
//
// Durations are counted in quarter notes, which is what a plain digit lasts.

var JIANPU_STEPS = 'CDEFGAB';
// Where the 1 is from the first note of a mode, in steps: D minor has 1=F.
var JIANPU_MODES = { m: 2, min: 2, aeo: 2, dor: -1, phr: -2, lyd: -3, mix: -4, loc: 1 };
// The same in fifths, for the signs of the key.
var JIANPU_MODE_FIFTHS = { m: -3, min: -3, aeo: -3, dor: -2, phr: -4, lyd: 1, mix: -1, loc: -5 };

// ── What is sung ────────────────────────────────────────────────────────────

// `Bb`, `F#m`, `Ddor`: the letter that is the 1, its own sign, and what the
// key does to each of the seven letters.
function readKey(text) {
    var found = /^([A-G])([#b]*)\s*([a-z]*)/i.exec(text.trim());
    if (!found || /^none/i.test(text.trim())) found = ['', 'C', '', ''];
    var word = found[3].toLowerCase().slice(0, 3);
    if (word === 'maj' || word === 'ion') word = '';
    var tonic = JIANPU_STEPS.indexOf(found[1].toUpperCase());
    var own = found[2].split('').reduce(function (sum, sign) {
        return sum + (sign === '#' ? 1 : -1);
    }, 0);
    // How many sharps or, below nought, flats.
    var fifths = [0, 2, 4, -1, 1, 3, 5][tonic] + 7 * own + (JIANPU_MODE_FIFTHS[word] || 0);
    var signs = [0, 0, 0, 0, 0, 0, 0];
    for (var count = 0; count < Math.abs(fifths); count += 1) {
        // F C G D A E B, and backwards for flats.
        var place = fifths > 0 ? count % 7 : 6 - count % 7;
        signs[(3 + 4 * place) % 7] += fifths > 0 ? 1 : -1;
    }
    var one = (tonic + (JIANPU_MODES[word] || 0) + 7) % 7;
    return { step: one, letter: JIANPU_STEPS[one], sign: signs[one], signs: signs };
}

function readMeter(text) {
    text = text.trim();
    if (text === 'C') return [4, 4];
    if (text === 'C|') return [2, 2];
    var found = /^(\d+)\/(\d+)$/.exec(text);
    return found ? [Number(found[1]), Number(found[2])] : null;
}

function readFraction(text, otherwise) {
    var found = /^(\d*)(\/*)(\d*)$/.exec(text);
    if (!found || !text) return otherwise;
    var above = found[1] ? Number(found[1]) : 1;
    if (!found[2]) return above;
    return above / (found[3] ? Number(found[3]) : Math.pow(2, found[2].length));
}

// One line of words: an entry for each note, `null` where a syllable is held
// or there is none.
function readWords(line) {
    var words = [];
    var text = '';
    function finish(hyphen) {
        if (text) words.push({ text: text, hyphen: hyphen });
        text = '';
    }
    for (var at = 0; at < line.length; at += 1) {
        var letter = line[at];
        if (letter === '\\' && at + 1 < line.length) {
            at += 1;
            text += line[at];
        } else if (letter === '-') {
            finish(true);
        } else if (letter === '_' || letter === '*') {
            finish(false);
            words.push(null);
        } else if (letter === '~') {
            text += ' ';
        } else if (/\s/.test(letter) || letter === '|') {
            finish(false);
        } else {
            text += letter;
        }
    }
    finish(false);
    return words;
}

// One line of notes.
function readMusic(line, tune, bar) {
    var events = [];
    var chord = null;
    var label = null;
    var slurs = 0;
    var rest = line;
    function take(pattern) {
        var found = pattern.exec(rest);
        if (found) rest = rest.slice(found[0].length);
        return found;
    }
    function pitch() {
        var found = take(/^(\^\^|\^|__|_|=)?([A-Ga-g])([',]*)/);
        if (!found) return null;
        var step = JIANPU_STEPS.indexOf(found[2].toUpperCase());
        var octave = found[2] === found[2].toLowerCase() ? 5 : 4;
        found[3].split('').forEach(function (mark) { octave += mark === "'" ? 1 : -1; });
        var steps = 7 * octave + step - (7 * tune.octave + tune.key.step);
        var note = { degree: ((steps % 7) + 7) % 7 + 1, octave: Math.floor(steps / 7), sign: null };
        // A sign says how far a note is from the one of the scale, whatever
        // the staff writes: a B natural in F major is a sharp 4. As on the
        // staff it holds to the end of the bar.
        if (found[1]) {
            var alter = { '^^': 2, '^': 1, '=': 0, '_': -1, '__': -2 }[found[1]]
                - tune.key.signs[step];
            if ((bar[steps] || 0) !== alter) note.sign = alter;
            bar[steps] = alter;
        }
        return note;
    }
    function length() {
        return readFraction(take(/^\d*\/*\d*/)[0], 1) * tune.unit;
    }
    while (rest) {
        var found;
        if (take(/^\s+/)) continue;
        if ((found = take(/^"([^"]*)"?/))) {
            if (/^[\^_<>@]/.test(found[1])) label = found[1].slice(1);
            else chord = found[1];
        } else if ((found = take(/^(::|:\||\|:|\|\]|\[\||\|\||\|)/))) {
            Object.keys(bar).forEach(function (known) { delete bar[known]; });
            events.push({ bar: found[1] });
        } else if (take(/^\((?!\d)/)) {
            slurs += 1;
        } else if (take(/^\)/)) {
            for (var last = events.length - 1; last >= 0; last -= 1) {
                if (events[last].pitches) { events[last].slurEnds += 1; break; }
            }
        } else if (take(/^-/)) {
            if (events.length) events[events.length - 1].tie = true;
        } else if ((found = take(/^[zxZ]/))) {
            events.push({ rest: true, hidden: found[0] === 'x', length: length(), chord: chord, label: label });
            chord = label = null;
        } else {
            var pitches = [];
            if (take(/^\[(?=[\^_=A-Ga-g])/)) {
                for (var next = pitch(); next; next = pitch()) pitches.push(next);
                take(/^[^\]]*\]/);
                pitches.sort(function (a, b) {
                    return 7 * (a.octave - b.octave) + a.degree - b.degree;
                });
            } else {
                var single = pitch();
                // Nothing the song library writes, and no reason to stop.
                if (!single) { rest = rest.slice(1); continue; }
                pitches.push(single);
            }
            events.push({
                pitches: pitches, length: length(), tie: false,
                slurStarts: slurs, slurEnds: 0, chord: chord, label: label, words: []
            });
            slurs = 0;
            chord = label = null;
        }
    }
    return events;
}

function readTune(abc) {
    var lines = abc.split('\n');
    function field(name, otherwise) {
        var line = lines.find(function (line) { return line.indexOf(name) === 0; });
        return line === undefined ? otherwise : line.slice(name.length).trim();
    }
    var tune = {
        key: readKey(field('K:', 'C')),
        meter: readMeter(field('M:', '')),
        unit: 4 * readFraction(field('L:', '1/4'), 1 / 4),
        // The octave the 1 without a dot is in, 4 being that of middle C.
        octave: parseInt(field('%%jianpu', ''), 10) || 4,
        separation: parseFloat(field('%%staffsep', '')) || null,
        lines: []
    };
    var section = 0;
    var bar = {};
    var inHeader = true;
    lines.forEach(function (line) {
        if (inHeader) {
            inHeader = line.indexOf('K:') !== 0;
            return;
        }
        if (line.indexOf('w:') === 0) {
            var current = tune.lines[tune.lines.length - 1];
            if (!current) return;
            var row = current.rows;
            current.rows += 1;
            var notes = current.events.filter(function (event) { return event.pitches; });
            readWords(line.slice(2)).forEach(function (word, index) {
                if (index < notes.length) {
                    notes[index].words[row] = word;
                } else if (word && notes.length) {
                    // More words than notes: all of them are still shown.
                    var last = notes[notes.length - 1];
                    var before = last.words[row];
                    last.words[row] = before
                        ? { text: before.text + (before.hyphen ? '' : ' ') + word.text, hyphen: word.hyphen }
                        : word;
                }
            });
        } else if (line.trim() === '%') {
            section += 1;
            bar = {};
        } else if (!/^(%|[A-Za-z]:)/.test(line) && line.trim()) {
            tune.lines.push({
                section: section, rows: 0, index: tune.lines.length, events: readMusic(line, tune, bar)
            });
        }
    });
    return tune;
}

// ── How it is written ───────────────────────────────────────────────────────

// Everything shorter than a quarter that is one digit: how long it lasts, how
// many lines are under it and how many dots behind it.
var JIANPU_SHORT = [
    [7 / 8, 1, 2], [3 / 4, 1, 1], [1 / 2, 1, 0], [7 / 16, 2, 2], [3 / 8, 2, 1], [1 / 4, 2, 0],
    [3 / 16, 3, 1], [1 / 8, 3, 0], [3 / 32, 4, 1], [1 / 16, 4, 0]
];

// The digits and dashes a note or a rest is written with. More than one digit
// for a note are tied to each other.
function spellLength(length, compound, isRest) {
    var pieces = [];
    function digit(lasts, lines, dots) {
        pieces.push({ digit: true, length: lasts, lines: lines, dots: dots });
        length -= lasts;
    }
    // Where three eighths are a beat, a beat is a digit with a dot.
    while (compound && length >= 1.5) digit(1.5, 0, 1);
    if (length === 1.5 && !isRest) digit(1.5, 0, 1);
    if (length === 1.75 && !isRest) digit(1.75, 0, 2);
    var first = pieces.length === 0;
    while (length >= 1) {
        // A rest has no dashes: it is a 0 for every beat.
        if (first || isRest) {
            digit(1, 0, 0);
        } else {
            pieces.push({ digit: false, length: 1, lines: 0, dots: 0 });
            length -= 1;
        }
        first = false;
    }
    while (length >= 1 / 16) {
        var short = JIANPU_SHORT.find(function (short) { return short[0] <= length; });
        // A length that is no sum of these, such as a third.
        if (length * 32 % 1 !== 0) {
            short = JIANPU_SHORT.reduce(function (best, other) {
                return Math.abs(other[0] - length) < Math.abs(best[0] - length) ? other : best;
            });
            length = short[0];
        }
        digit(short[0], short[1], short[2]);
    }
    return pieces;
}

// Turns every line of the tune into what stands in it from left to right, and
// says which lines under the digits are one: those within a beat.
function spellTune(tune) {
    var meter = tune.meter;
    var compound = !!meter && meter[1] === 8 && meter[0] % 3 === 0;
    var beat = compound ? 1.5 : 1;
    var barLength = meter ? 4 * meter[0] / meter[1] : 0;

    var systems = tune.lines.map(function (line) {
        var items = [];
        line.events.forEach(function (event) {
            if (event.bar) {
                items.push({ bar: event.bar });
                return;
            }
            spellLength(event.length, compound, event.rest).forEach(function (piece, index) {
                piece.event = event;
                piece.first = index === 0;
                items.push(piece);
            });
        });
        return { section: line.section, index: line.index, rows: line.rows, items: items };
    });

    // A line of music does not begin with the end of a bar. It belongs to the
    // line before, or to one that is not shown.
    systems.forEach(function (system, index) {
        if (!system.items.length || !/^(\||\|\||\|\]|:\|)$/.test(system.items[0].bar || '')) return;
        var bar = system.items.shift();
        var before = systems[index - 1];
        if (before && before.section === system.section) {
            var end = before.items[before.items.length - 1];
            if (!end || !end.bar) before.items.push(bar);
        } else {
            system.begins = true;
        }
    });

    // Where in its bar everything is. A bar goes on over the end of a line.
    var bars = [];
    var section = -1;
    var bar = null;
    systems.forEach(function (system) {
        if (system.section !== section) {
            section = system.section;
            bar = { pieces: [], length: 0, first: !system.begins, closed: false };
            bars.push(bar);
        }
        system.items.forEach(function (item) {
            if (item.bar) {
                bar.closed = true;
                bar = { pieces: [], length: 0, first: false, closed: false };
                bars.push(bar);
            } else {
                item.at = bar.length;
                bar.length += item.length;
                bar.pieces.push(item);
            }
        });
    });
    bars.forEach(function (bar, index) {
        var before = bars[index - 1];
        var missing = barLength - bar.length;
        var offset = 0;
        if (missing > 0 && bar.closed) {
            // An upbeat is the end of a bar, and so is what follows a repeat
            // in the middle of one.
            if (bar.first) offset = missing;
            else if (before && before.length === missing) offset = missing;
        }
        bar.pieces.forEach(function (piece, at) {
            piece.at += offset;
            piece.beat = Math.floor(piece.at / beat + 1e-6);
            var last = bar.pieces[at - 1];
            // How many of its lines go on from the digit before.
            piece.joined = last && last.beat === piece.beat ? Math.min(last.lines, piece.lines) : 0;
        });
    });

    // The arcs: ties and slurs, from one digit to another.
    var arcs = [];
    var open = [];
    var tied = null;
    var last = null;
    systems.forEach(function (system) {
        system.items.forEach(function (item, at) {
            var event = item.event;
            if (!event || !event.pitches) return;
            if (item.digit) {
                if (tied) arcs.push({ from: tied, to: item, tie: true });
                tied = null;
                for (var more = 0; item.first && more < event.slurStarts; more += 1) open.push(item);
            }
            // An arc goes from digit to digit, over the dashes between them.
            if (item.digit) last = item;
            var next = system.items[at + 1];
            if (next && next.event === event) {
                if (next.digit) tied = last;
                return;
            }
            for (var ends = 0; ends < event.slurEnds; ends += 1) {
                var from = open.pop();
                if (from && from !== last) arcs.push({ from: from, to: last, tie: false });
            }
            if (event.tie) tied = last;
        });
    });
    // What was still open where the tune was cut off.
    if (tied) open.push(tied);
    open.forEach(function (from) { arcs.push({ from: from, to: null, tie: from === tied }); });

    return { key: tune.key, meter: meter, separation: tune.separation, systems: systems, arcs: arcs };
}

// ── Where it goes ───────────────────────────────────────────────────────────

var JIANPU_DIGITS = 'Helvetica, Arial, "Liberation Sans", "Noto Sans", sans-serif';
// Letters that are as wide as they are high and need no hyphen between them.
var JIANPU_HAN = /[\u2e80-\u9fff\uf900-\ufaff\uff00-\uffef]/;
var JIANPU_HAN_STOPS = /[\u3001\u3002\u300d\u300f\u3011\uff01\uff09\uff0c\uff1a\uff1b\uff1f]+$/;

// The signs as outlines, in a box one unit high around nought. As outlines and
// not as letters, because many a font has none.
var JIANPU_SIGNS = {
    '1': { width: 0.42, path: [[-0.11, -0.44, 0.05, 0.92], [0.06, -0.5, 0.05, 0.92], 'bars'] },
    '0': { width: 0.36, path: [[-0.14, -0.5, 0.05, 0.74], [0.09, -0.24, 0.05, 0.74], 'bars'] },
    '-1': { width: 0.36, path: 'flat' }
};

// `data` moved to x, y and made as large as `size`.
function signPath(sign, x, y, size) {
    function at(across, down) {
        return round(x + across * size) + ' ' + round(y + down * size);
    }
    function box(left, top, width, height, rise) {
        return 'M' + at(left, top) + 'L' + at(left + width, top - rise) +
            'L' + at(left + width, top - rise + height) + 'L' + at(left, top + height) + 'Z';
    }
    if (sign === 2) {
        // Two sharps in one: a cross.
        return 'M' + at(-0.18, -0.13) + 'L' + at(-0.13, -0.18) + 'L' + at(0.18, 0.13) + 'L' + at(0.13, 0.18) + 'Z' +
            'M' + at(0.13, -0.18) + 'L' + at(0.18, -0.13) + 'L' + at(-0.13, 0.18) + 'L' + at(-0.18, 0.13) + 'Z';
    }
    if (sign === -2) {
        return signPath(-1, x - 0.14 * size, y, size) + signPath(-1, x + 0.14 * size, y, size);
    }
    var shape = JIANPU_SIGNS[sign];
    if (!shape) return '';
    if (shape.path === 'flat') {
        return box(-0.15, -0.55, 0.05, 1, 0) +
            'M' + at(-0.1, 0.06) + 'C' + at(0, -0.1) + ' ' + at(0.17, -0.07) + ' ' + at(0.17, 0.08) +
            'C' + at(0.17, 0.24) + ' ' + at(0.02, 0.36) + ' ' + at(-0.1, 0.45) +
            'L' + at(-0.1, 0.38) + 'C' + at(-0.02, 0.3) + ' ' + at(0.08, 0.2) + ' ' + at(0.08, 0.09) +
            'C' + at(0.08, -0.02) + ' ' + at(-0.03, 0) + ' ' + at(-0.1, 0.12) + 'Z';
    }
    var reach = sign === 1 ? 0.21 : 0.14;
    return shape.path.map(function (part) {
        if (part !== 'bars') return box(part[0], part[1], part[2], part[3], 0);
        return box(-reach, -0.13, 2 * reach, 0.1, 0.09) + box(-reach, 0.17, 2 * reach, 0.1, 0.09);
    }).join('');
}

function signWidth(sign) {
    if (Math.abs(sign) === 2) return sign > 0 ? 0.42 : 0.64;
    return JIANPU_SIGNS[sign] ? JIANPU_SIGNS[sign].width : 0;
}

function round(number) {
    return Math.round(number * 100) / 100;
}

function box(x, y, width, height) {
    return 'M' + round(x) + ' ' + round(y) + 'h' + round(width) + 'v' + round(height) + 'h' + round(-width) + 'Z';
}

function dot(x, y, radius) {
    return 'M' + round(x - radius) + ' ' + round(y) +
        'a' + round(radius) + ' ' + round(radius) + ' 0 1 0 ' + round(2 * radius) + ' 0' +
        'a' + round(radius) + ' ' + round(radius) + ' 0 1 0 ' + round(-2 * radius) + ' 0Z';
}

// Draws `abc` into `element` and returns what was drawn, for the tests.
//
// `options`: `width` in the units that are drawn in; `words`, the size of the
// words, and `family`, their font; `size`, that of the digits; `zoom`, how many
// times larger than they would be; `apart`, for a drawing of each system;
// `breaks`, to go on in another system where one does not fit, rather than to
// draw all of them smaller.
function drawJianpu(element, abc, options) {
    var tune = spellTune(readTune(abc));
    var words = options.words;
    var D = options.size;
    var family = options.family;
    var smaller = 0.62 * D;

    var context = document.createElement('canvas').getContext('2d');
    var known = {};
    function widthOf(text, size, font) {
        var name = size + 'px ' + font;
        var key = name + '\n' + text;
        if (!(key in known)) {
            context.font = name;
            known[key] = context.measureText(text).width;
        }
        return known[key];
    }
    var digitWidth = widthOf('0', D, JIANPU_DIGITS);

    // ── How much room each thing takes on either side of its middle

    tune.systems.forEach(function (system) {
        system.items.forEach(function (item, at) {
            if (item.bar) {
                var thick = /[\[\]:]/.test(item.bar);
                item.left = item.right = (thick ? 0.28 : 0.05) * D + (item.bar.length > 1 ? 0.08 * D : 0);
                item.weight = 0.55;
                return;
            }
            item.left = item.right = digitWidth / 2;
            item.weight = item.length >= 1 ? Math.min(item.length, 1.3) : 0.35 + 0.65 * item.length;
            if (item.dots) item.right += (0.08 + 0.17 * item.dots) * D;
            var event = item.event;
            if (!item.first) return;
            (event.pitches || []).forEach(function (pitch) {
                if (pitch.sign !== null) {
                    item.left = Math.max(item.left, digitWidth / 2 + (signWidth(pitch.sign) * 0.62 + 0.04) * D);
                }
            });
            item.texts = [];
            (event.words || []).forEach(function (word, row) {
                if (!word) return;
                var whole = widthOf(word.text, words, family);
                var middle = whole / 2;
                // The number of a verse stands before the word, and the stop
                // after a Chinese one behind it: the word is under its note.
                var number = /^\d+\. /.exec(word.text);
                var before = number ? widthOf(number[0], words, family) : 0;
                var stop = JIANPU_HAN.test(word.text) && JIANPU_HAN_STOPS.exec(word.text);
                var after = stop ? widthOf(stop[0], words, family) : 0;
                middle = before + (whole - before - after) / 2;
                item.texts[row] = {
                    text: word.text, left: middle, right: whole - middle, hyphen: word.hyphen
                };
            });
            if (event.chord) {
                item.chord = event.chord.replace(/([A-G])b/g, '$1\u266d').replace(/#/g, '\u266f');
                item.chordWidth = widthOf(item.chord, smaller, family);
            }
            // In front of it nothing is, so it must not run into what follows.
            item.label = at === 0 || event.label ? event.label : null;
        });
    });

    // Puts the items of a system in their places, pulled apart by `pull`, and
    // says how wide that makes it.
    function place(items, pull) {
        var last = null;
        var x = 0;
        var end = 0;
        var chordEnd = -Infinity;
        var rows = [];
        items.forEach(function (item) {
            x = last ? Math.max(
                x + pull * last.weight * (item.bar ? 0.75 : 1),
                x + last.right + item.left + (item.bar || last.bar ? 0.3 : 0.16) * D
            ) : item.left;
            (item.texts || []).forEach(function (text, row) {
                if (!text) return;
                var before = rows[row];
                x = Math.max(x, before
                    ? before.x + before.text.right + text.left + words * (before.text.hyphen ? 0.55 : 0.32)
                    : text.left);
            });
            if (item.chord) x = Math.max(x, chordEnd + digitWidth / 2 + 0.25 * smaller);
            item.x = x;
            (item.texts || []).forEach(function (text, row) {
                if (!text) return;
                rows[row] = { x: x, text: text };
                end = Math.max(end, x + text.right);
            });
            if (item.chord) {
                chordEnd = x - digitWidth / 2 + item.chordWidth;
                end = Math.max(end, chordEnd);
            }
            end = Math.max(end, x + item.right);
            last = item;
        });
        return end;
    }

    function widest(systems) {
        return Math.max.apply(null, systems.map(function (system) { return place(system.items, 0); }));
    }

    // Larger notes are notes on a narrower page that is shown as wide as
    // before. What does not fit there goes on in another system, from a bar
    // line on.
    var zoom = options.zoom || 1;
    var systems = tune.systems.filter(function (system) { return system.items.length; });
    if (!systems.length) throw new Error('there are no notes to draw');
    var width = (options.breaks ? options.width : Math.max(options.width, widest(systems))) / zoom;
    if (zoom > 1 || options.breaks) {
        systems = systems.reduce(function (all, system) {
            if (options.breaks && place(system.items, 0) <= width) return all.concat([system]);
            var line = [];
            var bar = [];
            function part(items) {
                return { section: system.section, index: system.index, rows: system.rows, items: items };
            }
            system.items.forEach(function (item, at) {
                bar.push(item);
                if (!item.bar && at + 1 < system.items.length) return;
                if (line.length && place(line.concat(bar), 1.1 * D) > width) {
                    all.push(part(line));
                    line = [];
                }
                line = line.concat(bar);
                bar = [];
            });
            all.push(part(line));
            return all;
        }, []);
    }
    width = Math.max(width, widest(systems));

    systems.forEach(function (system) {
        // Every system ends where the others do.
        var low = 0;
        var high = width;
        if (system.items.length > 1) {
            for (var step = 0; step < 30; step += 1) {
                var pull = (low + high) / 2;
                if (place(system.items, pull) > width) high = pull;
                else low = pull;
            }
        }
        place(system.items, low);
    });

    // ── How high it gets

    var TOP = 0.74 * D;          // of a digit, above the line it stands on
    var LINE = 0.055 * D;        // thickness of the lines under it
    var LINES = 0.13 * D;        // from one of them to the next
    var DOTS = 0.19 * D;         // from one octave dot to the next
    var DOT = 0.062 * D;
    // How far down a digit with its lines reaches.
    function foot(item) {
        return item.lines ? 0.09 * D + item.lines * LINES : 0.07 * D;
    }
    systems.forEach(function (system) {
        system.up = TOP;
        system.down = 0.12 * D;
        system.items.forEach(function (item) {
            item.top = TOP;
            if (item.bar || !item.digit) return;
            item.down = foot(item);
            item.digits = [];
            var line = 0;
            (item.event.pitches || [{ degree: 0, octave: 0, sign: null }]).forEach(function (pitch, index) {
                if (index) {
                    // The next note of a chord stands on top of this one.
                    line = item.top + 0.14 * D + Math.max(0, -pitch.octave) * DOTS;
                }
                item.digits.push({ pitch: pitch, line: line });
                item.top = line + TOP + Math.max(0, pitch.octave) * DOTS;
                if (!index && pitch.octave < 0) item.down += -pitch.octave * DOTS;
            });
            if (item.event.hidden) item.digits = [];
            system.up = Math.max(system.up, item.top);
            system.down = Math.max(system.down, item.down);
        });
    });

    // An arc that goes on in the next system is two: one to the end of the
    // line and one from its beginning.
    systems.forEach(function (system) { system.arcs = []; });
    function placeOf(item) {
        return systems.findIndex(function (system) { return system.items.indexOf(item) >= 0; });
    }
    tune.arcs.forEach(function (arc) {
        var from = placeOf(arc.from);
        var to = arc.to ? placeOf(arc.to) : from + 1;
        for (var index = from; index <= Math.min(to, systems.length - 1); index += 1) {
            if (index > from && !arc.to) break;
            var items = systems[index].items;
            var first = index === from ? items.indexOf(arc.from) : 0;
            var last = index === to ? items.indexOf(arc.to) : items.length - 1;
            systems[index].arcs.push({
                first: first, last: last,
                left: index === from ? arc.from.x : 0,
                right: index === to ? arc.to.x : width,
                tie: arc.tie
            });
        }
    });
    systems.forEach(function (system) {
        // The inner ones first, so that those around them go above them.
        system.arcs.sort(function (a, b) { return (a.right - a.left) - (b.right - b.left); });
        system.arcs.forEach(function (arc, index) {
            var line = 0;
            system.items.slice(arc.first, arc.last + 1).forEach(function (item) {
                line = Math.max(line, item.top);
            });
            arc.line = line + 0.1 * D;
            system.arcs.slice(0, index).forEach(function (inner) {
                if (inner.first >= arc.first && inner.last <= arc.last) {
                    arc.line = Math.max(arc.line, inner.line + inner.height + 0.06 * D);
                }
            });
            arc.height = Math.min(0.34 * D, Math.max(0.16 * D, 0.12 * (arc.right - arc.left)));
            system.up = Math.max(system.up, arc.line + arc.height);
        });
    });

    // ── The drawing

    var NAMESPACE = 'http://www.w3.org/2000/svg';
    function node(name, attributes, parent, text) {
        var made = document.createElementNS(NAMESPACE, name);
        Object.keys(attributes).forEach(function (key) { made.setAttribute(key, attributes[key]); });
        if (text !== undefined) made.textContent = text;
        if (parent) parent.appendChild(made);
        return made;
    }
    function write(parent, name, x, y, size, font, text, more) {
        return node('text', Object.assign({
            'class': name, x: round(x), y: round(y), fill: 'currentColor', stroke: 'none',
            'font-size': round(size), 'font-family': font
        }, more), parent, text);
    }

    // The key and the time: `1=D` and one number above the other.
    function heading(group, line) {
        var size = 0.8 * D;
        var x = 0;
        write(group, 'jianpu-key', x, line, size, JIANPU_DIGITS, '1=');
        x += widthOf('1=', size, JIANPU_DIGITS) + 0.03 * D;
        var sign = tune.key.sign;
        if (sign) {
            // Before the letter, as it is written there: 1=♭B.
            x += signWidth(sign) * 0.36 * D;
            node('path', { 'class': 'jianpu-key-sign', fill: 'currentColor', d: signPath(sign, x, line - 0.36 * D, 0.62 * D) }, group);
            x += signWidth(sign) * 0.36 * D;
        }
        write(group, 'jianpu-key', x, line, size, JIANPU_DIGITS, tune.key.letter);
        x += widthOf(tune.key.letter, size, JIANPU_DIGITS) + 0.4 * D;
        if (!tune.meter) return;
        var small = 0.52 * D;
        var above = String(tune.meter[0]);
        var below = String(tune.meter[1]);
        var across = Math.max(widthOf(above, small, JIANPU_DIGITS), widthOf(below, small, JIANPU_DIGITS));
        var middle = x + across / 2 + 0.04 * D;
        var centred = { 'text-anchor': 'middle' };
        write(group, 'jianpu-meter', middle, line - 0.36 * D, small, JIANPU_DIGITS, above, centred);
        write(group, 'jianpu-meter', middle, line + 0.18 * D, small, JIANPU_DIGITS, below, centred);
        node('path', { fill: 'currentColor', d: box(x, line - 0.29 * D, across + 0.08 * D, LINE) }, group);
    }

    function drawBar(item, line) {
        var top = line - 0.86 * D;
        var height = 1.0 * D;
        var thin = LINE;
        var thick = 0.13 * D;
        var gap = 0.09 * D;
        var parts = {
            '|': 'i', '||': 'ii', '|]': 'iI', '[|': 'Ii', ':|': ':iI', '|:': 'Ii:', '::': ':iIi:'
        }[item.bar].split('');
        var wide = { i: thin, I: thick, ':': 2 * DOT };
        var x = item.x - parts.reduce(function (sum, part) { return sum + wide[part] + gap; }, -gap) / 2;
        return parts.map(function (part) {
            var drawn = part === ':'
                ? dot(x + DOT, line - 0.52 * D, DOT) + dot(x + DOT, line - 0.2 * D, DOT)
                : box(x, top, wide[part], height);
            x += wide[part] + gap;
            return drawn;
        }).join('');
    }

    // Thickest in the middle, as a pen draws it.
    function drawArc(arc, line) {
        var y = line - arc.line;
        var inset = Math.min(0.06 * D, (arc.right - arc.left) / 6);
        var left = arc.left + inset;
        var right = arc.right - inset;
        var bend = Math.min((right - left) / 3, 0.6 * D);
        // A curve goes up to three quarters of where it is pulled to.
        var outer = arc.height * 4 / 3;
        var inner = outer - 0.085 * D;
        return 'M' + round(left) + ' ' + round(y) +
            'C' + round(left + bend) + ' ' + round(y - outer) + ' ' + round(right - bend) + ' ' + round(y - outer) + ' ' + round(right) + ' ' + round(y) +
            'C' + round(right - bend) + ' ' + round(y - inner) + ' ' + round(left + bend) + ' ' + round(y - inner) + ' ' + round(left) + ' ' + round(y) + 'Z';
    }

    function drawSystem(parent, system, top) {
        // Named as abcjs names them, because the team view looks for the words
        // by these names: see `team_follow_inline.js`.
        var group = node('g', { 'class': 'jianpu-system abcjs-staff-wrapper' }, parent);
        var y = top;
        if (system.heading) {
            heading(group, y + 0.78 * D);
            y += 1.3 * D;
        }
        var label = system.items.find(function (item) { return item.label; });
        if (label) {
            write(group, 'jianpu-label', 0, y + 0.8 * smaller, smaller, family, label.label);
            y += 1.3 * smaller;
        }
        if (system.items.some(function (item) { return item.chord; })) {
            system.items.forEach(function (item) {
                if (item.chord) {
                    write(group, 'jianpu-chord', item.x - digitWidth / 2, y + 0.8 * smaller, smaller, family, item.chord);
                }
            });
            y += 1.15 * smaller;
        }
        var line = y + system.up;
        system.line = line;

        var paths = { lines: '', dashes: '', bars: '', dots: '', octaves: '', signs: '', arcs: '' };
        var digits = { x: [], y: [], text: '' };
        system.items.forEach(function (item, at) {
            if (item.bar) {
                paths.bars += drawBar(item, line);
                return;
            }
            if (!item.digit) {
                paths.dashes += box(item.x - 0.27 * D, line - 0.37 * D, 0.54 * D, 0.065 * D);
                return;
            }
            if (!item.digits.length) return;
            item.digits.forEach(function (digit) {
                var on = line - digit.line;
                digits.x.push(round(item.x));
                digits.y.push(round(on));
                digits.text += digit.pitch.degree;
                for (var more = 0; more < item.dots; more += 1) {
                    paths.dots += dot(item.x + digitWidth / 2 + (0.14 + 0.17 * more) * D, on - 0.34 * D, DOT);
                }
                if (item.first && digit.pitch.sign !== null) {
                    var sign = digit.pitch.sign;
                    paths.signs += signPath(sign, item.x - digitWidth / 2 - (signWidth(sign) * 0.31 + 0.02) * D, on - 0.52 * D, 0.62 * D);
                }
                var octave = digit.pitch.octave;
                // Below the lines, not between them and the digit.
                var under = digit.line ? 0.07 * D : foot(item);
                for (var up = 0; up < octave; up += 1) paths.octaves += dot(item.x, on - TOP - 0.1 * D - up * DOTS, DOT);
                for (var down = 0; down < -octave; down += 1) paths.octaves += dot(item.x, on + under + 0.1 * D + down * DOTS, DOT);
            });
            for (var level = 0; level < item.lines; level += 1) {
                // One line under all digits it belongs to, drawn by the first.
                if (level < item.joined && at && system.items[at - 1].digit) continue;
                var end = at;
                while (system.items[end + 1] && system.items[end + 1].joined > level) end += 1;
                var last = system.items[end];
                var from = item.x - digitWidth / 2;
                var to = last.x + digitWidth / 2 + (last.dots ? (0.03 + 0.17 * last.dots) * D : 0);
                paths.lines += box(from, line + 0.09 * D + level * LINES, to - from, LINE);
            }
        });
        system.arcs.forEach(function (arc) { paths.arcs += drawArc(arc, line); });
        Object.keys(paths).forEach(function (name) {
            if (paths[name]) node('path', { 'class': 'jianpu-' + name, fill: 'currentColor', stroke: 'none', d: paths[name] }, group);
        });
        // One element for all of them. Each is still in a place of its own.
        node('text', {
            'class': 'jianpu-digits', x: digits.x.join(' '), y: digits.y.join(' '), fill: 'currentColor', stroke: 'none',
            'font-size': round(D), 'font-family': JIANPU_DIGITS, 'text-anchor': 'middle'
        }, group, digits.text);

        y = line + system.down;
        if (!system.rows) return y;
        var before = [];
        system.items.forEach(function (item) {
            if (!item.texts || !item.texts.length) return;
            var under = write(group, 'abcjs-lyric abcjs-l' + system.index, item.x, y, words, family, undefined);
            for (var row = 0; row < system.rows; row += 1) {
                var text = item.texts[row];
                var on = y + (1.05 + 1.25 * row) * words;
                node('tspan', { x: round(item.x - (text ? text.left : 0)), y: round(on) }, under, text ? text.text : '');
                if (!text) continue;
                var last = before[row];
                if (last && last.text.hyphen && !(JIANPU_HAN.test(last.text.text) && JIANPU_HAN.test(text.text))) {
                    var from = last.x + last.text.right;
                    write(group, 'jianpu-hyphen', (from + item.x - text.left) / 2, on, words, family, '-', { 'text-anchor': 'middle' });
                }
                before[row] = { x: item.x, text: text };
            }
        });
        return y + (1.35 + 1.25 * (system.rows - 1)) * words;
    }

    // What abcjs did to the element when it drew here before.
    element.innerHTML = '';
    element.classList.remove('abcjs-container');
    ['padding-bottom', 'overflow', 'height', 'display', 'position', 'vertical-align'].forEach(function (name) {
        element.style.removeProperty(name);
    });

    function sheet() {
        return node('svg', { 'class': 'jianpu' }, element);
    }
    function finish(svg, height) {
        svg.setAttribute('viewBox', '0 0 ' + round(width) + ' ' + round(height));
        svg.setAttribute('width', round(width));
        svg.setAttribute('height', round(height));
        // As wide as the page, whatever it was drawn for.
        if (!options.apart) svg.setAttribute('style', 'display:block;width:100%;height:auto');
    }

    // 46 is what the design calls normal: see `staff_separation`.
    var gap = 0.55 * D * (tune.separation || 46) / 46;
    systems[0].heading = true;
    var svg = null;
    var y = 0;
    systems.forEach(function (system, index) {
        if (!svg) svg = sheet();
        y = drawSystem(svg, system, y);
        if (options.apart) {
            finish(svg, y + gap);
            svg = null;
            y = 0;
        } else if (index + 1 < systems.length) {
            y += gap;
        } else {
            finish(svg, y);
        }
    });
    return { key: tune.key, meter: tune.meter, width: width, digit: D, digitWidth: digitWidth, systems: systems };
}
