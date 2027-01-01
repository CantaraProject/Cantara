// Draws one tune with abcjs, the way every page of Cantara shows notes.
//
// Put into the scripts that need it (`abc_render_inline.js`, `song_pdf.js`,
// `staff_export_inline.js` and `stream_viewer.html`) where they say CANTARA_ENGRAVE, so that a phone in the
// network shows the staff the projection shows.
//
// With `breaks`, a system that is too long for the page goes on in another one.
// Without, the whole tune is drawn smaller until it fits, as a slide needs it.
function engraveAbc(ABCJS, element, abc, vocalFont, scale, zoom, breaks) {
    // The size of the words, in the units abcjs draws in.
    var words = (parseFloat(String(vocalFont).split(' ').pop()) || 14) * 4 / 3;

    // On a small screen the words of a slide are smaller than designed. A wider
    // page, shown in the same place, makes the staff smaller by as much. Not
    // `zoom`: that also shrinks a staff the screen has already made small.
    var smaller = parseFloat(
        getComputedStyle(element).getPropertyValue('--slide-type-scale')) || 1;
    var width = (element.clientWidth > 0 ? element.clientWidth : 700) / scale / smaller;
    if (isJianpu(abc)) {
        // A digit is read like a letter, so it is a little larger than the
        // words are, and grows with the scale while they do not.
        drawJianpu(element, abc, {
            width: width, words: words, family: wordFamily(vocalFont),
            size: 1.15 * words * scale, zoom: zoom || 1, breaks: breaks
        });
        return;
    }
    var render = breaks ? renderBroken : renderZoomed;
    var tune = render(ABCJS, element, abc, width, zoom || 1, {
        responsive: 'resize',
        paddingtop: 0,
        // What hangs below the last line of words, such as a g, is not in the
        // height abcjs works out.
        paddingbottom: Math.ceil(words * 0.3),
        paddingleft: 0,
        paddingright: 0,
        // Words that need more room than there is make their system wider than
        // the others. All of them are then drawn as wide as that one.
        expandToWidest: true,
        // About half a space on either side of a syllable. Without it they
        // touch where the page is narrow, and "Hör nie-mals" reads "Hörniemals".
        minPadding: words / 5,
        // The lines of the staff are hairlines otherwise, and the first thing
        // to vanish on a small screen or at the back of a hall.
        lineThickness: 0.25,
        // Names the systems, for the correction below.
        add_classes: true,
        format: {
            // abcjs only honours this as a "family size" string; an object is
            // silently ignored and the words stay at its unreadable default.
            vocalfont: vocalFont,
            // Engraving convention leaves the last system short. On a slide
            // that reads as a mistake, so it is stretched like the others.
            // This too is only honoured inside `format`.
            stretchlast: 1
        }
    });

    // abcjs approaches the width it aims for and stops when it is close, which
    // leaves the right ends of the systems a few units apart. The rest is
    // stretched away: far too little to be seen in a note.
    var widths = systemWidths(tune);
    var widest = Math.max.apply(null, widths);
    element.querySelectorAll('.abcjs-staff-wrapper').forEach(function (system, index) {
        var stretch = widest / widths[index];
        if (stretch > 1 && stretch < 1.05) {
            system.setAttribute('transform', 'scale(' + stretch + ' 1)');
        }
    });

    // abcjs draws in black; a slide or a page may well be light on dark, so
    // the colour is inherited from what is around it instead.
    element.querySelectorAll('path, rect, text, tspan').forEach(function (node) {
        if (node.getAttribute('fill') !== 'none') {
            node.setAttribute('fill', 'currentColor');
        }
        if (node.getAttribute('stroke') && node.getAttribute('stroke') !== 'none') {
            node.setAttribute('stroke', 'currentColor');
        }
    });
}

// Takes a drawn tune apart into boxes with a system each, for a page that has
// `columns` of them beside each other. Those in one row have their staff at the
// same height, whatever stands above it.
function separateSystems(svg, columns) {
    var parts = [{ nodes: [] }];
    Array.from(svg.children).forEach(function (node) {
        var isSystem = node.matches('.abcjs-staff-wrapper');
        var part = parts[parts.length - 1];
        if (isSystem && part.system) {
            part = { nodes: [] };
            parts.push(part);
        }
        part.nodes.push(node);
        if (isSystem) part.system = node;
    });
    parts = parts.filter(function (part) { return part.system; });
    parts.forEach(function (part) {
        // The composer stands beside the first system and not in it.
        var boxes = part.nodes.filter(function (node) { return node.getBBox; })
            .map(function (node) { return node.getBBox(); })
            .filter(function (box) { return box.height > 0; });
        var staff = part.system.querySelector('.abcjs-staff, .jianpu-digits');
        // A box knows nothing of how thick the lines in it are.
        part.top = Math.min.apply(null, boxes.map(function (box) { return box.y; })) - 2;
        part.bottom = Math.max.apply(null, boxes.map(function (box) { return box.y + box.height; })) + 2;
        part.staff = !staff ? part.top
            : staff.matches('.jianpu-digits') ? melodyLine(staff) : staff.getBBox().y;
    });
    var width = svg.viewBox.baseVal.width;
    return parts.map(function (part, index) {
        var first = index - index % columns;
        var above = Math.max.apply(null, parts.slice(first, first + columns).map(function (other) {
            return other.staff - other.top;
        }));
        var top = part.staff - above;
        var own = svg.cloneNode(false);
        own.setAttribute('viewBox', [0, top, width, part.bottom - top].join(' '));
        own.removeAttribute('width');
        own.removeAttribute('height');
        own.setAttribute('style', 'display:block;width:100%;height:auto');
        part.nodes.forEach(function (node) { own.appendChild(node); });
        var box = document.createElement('div');
        box.className = 'abc-system';
        box.appendChild(own);
        return box;
    });
}

// Where the melody stands in a system of digits. Those of a chord are above it.
function melodyLine(digits) {
    return Math.max.apply(null, digits.getAttribute('y').split(' ').map(Number));
}

// Whether a tune is to be shown in numbered notation, by `jianpu.js`. That
// needs no abcjs, so ask before loading it.
function isJianpu(abc) {
    return /^%%jianpu\b/m.test(abc);
}

// The family in a `"family size"` string, as CSS wants it.
function wordFamily(vocalFont) {
    var family = String(vocalFont).split(' ').slice(0, -1).join(' ');
    return family && family !== 'sans-serif' ? '"' + family + '", sans-serif' : 'sans-serif';
}

// How wide each system came out.
function systemWidths(tune) {
    return tune.lines
        .filter(function (line) { return line.staffGroup; })
        .map(function (line) { return line.staffGroup.w; });
}

// Draws a tune for a page of `width`, with notes `zoom` times as large as they
// would be on it.
//
// Engraved for a narrower page and shown across the whole width: that is what
// makes the notes larger rather than further apart. How narrow depends on how
// large they are to begin with, and that is not known before the tune was
// drawn once: words that do not fit make their system wider than the page.
// Larger notes need more systems than the song was written in, so abcjs
// breaks them again; smaller ones keep the systems.
function renderZoomed(ABCJS, element, abc, width, zoom, options) {
    function render(staffWidth, more) {
        var all = Object.assign({ staffwidth: staffWidth }, options, more);
        return withFixedLines(function () { return ABCJS.renderAbc(element, abc, all)[0]; });
    }
    var tune = render(width, {});
    if (zoom === 1) return tune;
    var widest = Math.max.apply(null, [width].concat(systemWidths(tune)));
    return render(widest / zoom, zoom > 1
        ? { wrap: { minSpacing: 1.2, maxSpacing: 2.2, preferredMeasuresPerLine: 0 } }
        : {});
}

// Draws a tune for a page of `width` with notes of one size, whatever the length
// of its systems: one that needs more than the page is broken at its bars.
//
// abcjs can break a tune by itself (`wrap`), but takes all of it for one line
// then. Here every system the song was written in begins on the left as before,
// and so do its words.
function renderBroken(ABCJS, element, abc, width, zoom, options) {
    // After which bars each system of the tune is broken, and which of them
    // each of those drawn is from.
    var cuts = [];
    var origins = [];
    // All systems, or only one of them.
    function render(staffWidth, only) {
        var all = Object.assign({}, options, {
            staffwidth: staffWidth,
            expandToWidest: false,
            afterParsing: function (tune) {
                origins = breakSystems(tune, cuts);
                if (only === undefined) return;
                tune.lines = [tune.lines.filter(function (line) { return line.staff; })[only]];
            }
        });
        return withFixedLines(function () { return ABCJS.renderAbc(element, abc, all)[0]; });
    }

    width = width / zoom;
    // abcjs stops close to the width it aims for; that is not too long, and
    // neither is a system for which the notes become only a little smaller.
    var room = width * 1.05;
    var tune = render(width);
    if (Math.max.apply(null, systemWidths(tune)) > room) {
        // One at a time, because abcjs draws what follows a long system as wide
        // as that one. Again after a cut, since a part has a clef of its own and
        // may still be too long.
        var widest = width;
        for (var index = 0; index < origins.length; index += 1) {
            for (;;) {
                var line = render(1, index).lines[0];
                if (line.staffGroup.w <= room || !cutSystem(line, index, origins, cuts, room)) break;
            }
            // A single bar can need more than the page. All are as wide then.
            widest = Math.max(widest, line.staffGroup.w);
        }
        tune = render(widest);
    }

    // Words are looked for by the system they were written in (see
    // `team_follow_inline.js`), as `jianpu.js` names them too.
    element.querySelectorAll('.abcjs-staff-wrapper').forEach(function (system) {
        var drawn = /(?:^| )abcjs-l(\d+)(?: |$)/.exec(system.getAttribute('class'));
        if (!drawn) return;
        system.querySelectorAll('.abcjs-lyric').forEach(function (words) {
            words.classList.remove('abcjs-l' + drawn[1]);
            words.classList.add('abcjs-l' + origins[drawn[1]]);
        });
    });
    return tune;
}

// Adds to `cuts` where one system, drawn by itself, is to be broken so that its
// parts fit into `room`. Says whether there was such a place.
function cutSystem(line, index, origins, cuts, room) {
    var origin = origins[index];
    var known = cuts[origin] || [];
    // The bars of the parts before this one are counted as well.
    var part = index - origins.indexOf(origin);
    var number = part ? known[part - 1] + 1 : 0;

    var voice = line.staff[0].voices[0];
    var bars = [];
    voice.forEach(function (item, at) {
        if (item.el_type !== 'bar') return;
        // Notes on both sides, and no bracket of a repeat torn off.
        var isNote = function (other) { return other.el_type === 'note'; };
        if (item.abselem && !item.startEnding &&
            voice.slice(0, at).some(isNote) && voice.slice(at).some(isNote)) {
            bars.push({ number: number, x: item.abselem.x });
        }
        number += 1;
    });
    if (!bars.length) return false;

    var needed = line.staffGroup.w;
    var parts = Math.ceil(needed / room);
    var added = [];
    for (var cut = 1; cut < parts; cut += 1) {
        var nearest = bars.reduce(function (best, bar) {
            var wanted = needed * cut / parts;
            return Math.abs(bar.x - wanted) < Math.abs(best.x - wanted) ? bar : best;
        });
        if (added.indexOf(nearest.number) < 0) added.push(nearest.number);
    }
    cuts[origin] = known.concat(added).sort(function (a, b) { return a - b; });
    return true;
}

// Breaks the systems of a parsed tune after the bars in `cuts`. Returns for each
// system there is now which one it was a part of.
function breakSystems(tune, cuts) {
    var origins = [];
    var origin = -1;
    var lines = [];
    tune.lines.forEach(function (line) {
        if (!line.staff) {
            lines.push(line);
            return;
        }
        origin += 1;
        var after = cuts[origin] || [];
        for (var part = 0; part <= after.length; part += 1) {
            lines.push(part === 0 && !after.length ? line : partOfSystem(line, after, part));
            origins.push(origin);
        }
    });
    tune.lines = lines;
    return origins;
}

function partOfSystem(line, after, part) {
    var copy = Object.assign({}, line);
    // Only the first has the room above that was asked for.
    if (part) delete copy.vskip;
    copy.staff = line.staff.map(function (staff) {
        var piece = Object.assign({}, staff);
        // A metre is written once, a key on every system.
        if (part) delete piece.meter;
        piece.voices = staff.voices.map(function (voice) {
            var bar = 0;
            var stem = null;
            var items = voice.filter(function (item) {
                var at = after.filter(function (cut) { return cut < bar; }).length;
                if (item.el_type === 'bar') bar += 1;
                if (at < part && item.el_type === 'key') {
                    piece.key = Object.assign({}, item, {
                        accidentals: (item.accidentals || []).filter(function (sign) {
                            return sign.acc !== 'natural';
                        })
                    });
                }
                if (at < part && item.el_type === 'clef') piece.clef = item;
                if (at < part && item.el_type === 'stem') stem = item;
                return at === part;
            });
            return stem ? [{ el_type: 'stem', direction: stem.direction }].concat(items) : items;
        });
        return piece;
    });
    return copy;
}

// Has abcjs put the verses under each other at a distance in numbers.
//
// It says `1.2em`, and WebKit divides that by the zoom of the page, which is
// every screen with more than 96 dots per inch. abcjs then measured the verses
// lower than they are: they stood too close, and in a picture of the staff,
// which knows no zoom, the last of them was cut off.
function withFixedLines(render) {
    var text = window.SVGTextElement.prototype;
    var fixed = function (child) {
        var size = parseFloat(this.getAttribute('font-size'));
        if (size > 0 && child.querySelectorAll) {
            [child].concat(Array.from(child.querySelectorAll('tspan'))).forEach(function (span) {
                var dy = /^(-?[\d.]+)em$/.exec(span.getAttribute('dy') || '');
                if (!dy) return;
                // The small letters of a chord have an em of their own.
                var own = /^([\d.]+)em$/.exec(span.style.fontSize);
                span.setAttribute('dy', dy[1] * size * (own ? own[1] : 1));
            });
        }
        return Node.prototype.appendChild.call(this, child);
    };
    // Drawing does not wait for anything, so nobody else meets this.
    text.appendChild = fixed;
    try {
        return render();
    } finally {
        delete text.appendChild;
    }
}

// Loads abcjs from `url`, once per window. The promise is cached on `window` so
// that callers which ask at the same time share a single load.
async function loadAbcjs(url) {
    if (typeof window.ABCJS !== 'undefined') return;
    if (!window.__abcjsInitPromise) {
        window.__abcjsInitPromise = new Promise(function (resolve, reject) {
            var script = document.createElement('script');
            script.src = url;
            script.onload = function () { resolve(); };
            script.onerror = function () {
                // Let the next caller try again rather than caching the failure.
                window.__abcjsInitPromise = null;
                reject(new Error('could not load abcjs from ' + script.src));
            };
            document.head.appendChild(script);
        });
    }
    await window.__abcjsInitPromise;
    if (typeof window.ABCJS === 'undefined') {
        throw new Error('abcjs loaded but did not register itself');
    }
}
