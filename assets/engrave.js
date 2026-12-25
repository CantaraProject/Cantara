// Draws one tune with abcjs, the way every page of Cantara shows notes.
//
// Put into the scripts that need it (`abc_render_inline.js`, `song_pdf.js`,
// `staff_export_inline.js` and `stream_viewer.html`) where they say CANTARA_ENGRAVE, so that a phone in the
// network shows the staff the projection shows.
function engraveAbc(ABCJS, element, abc, vocalFont, scale) {
    // The size of the words, in the units abcjs draws in.
    var words = (parseFloat(String(vocalFont).split(' ').pop()) || 14) * 4 / 3;

    var tune = ABCJS.renderAbc(element, abc, {
        responsive: 'resize',
        paddingtop: 0,
        paddingbottom: 0,
        paddingleft: 0,
        paddingright: 0,
        // Engraved for a narrower page and shown across the whole width: that
        // is what makes the notes larger rather than further apart.
        staffwidth: (element.clientWidth > 0 ? element.clientWidth : 700) / scale,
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
    })[0];

    // abcjs approaches the width it aims for and stops when it is close, which
    // leaves the right ends of the systems a few units apart. The rest is
    // stretched away: far too little to be seen in a note.
    var widths = tune.lines
        .filter(function (line) { return line.staffGroup; })
        .map(function (line) { return line.staffGroup.w; });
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
