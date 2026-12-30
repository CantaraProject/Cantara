// Fits a slide to the screen it is on, in two steps.
//
// On a small screen, such as a phone, its type and its margins are made
// smaller; see `scale` below.
//
// Then, on a slide that is still taller than its screen, the spoiler is given
// up: first down to a single line ending in "…", then altogether.
//
// What does not fit after that scrolls — `.slide-container` in
// `presentation.css`. The spoiler goes first because it is a courtesy: the
// words being sung now matter more than the ones that come next.
//
// Measured rather than written as a media query. Whether a slide fits depends
// on its words, the design's type size and the box it is in, not on the width
// of the device. CSS cannot ask the question, so it is only told the answer,
// in `data-spoiler` on the slide's container.
//
// It watches the page instead of being called by the renderer, because the
// page served to the network has markup and no renderer behind it. Every
// surface that draws a slide loads this one file.
(function () {
    if (window.__cantaraSlideFitInstalled) return;
    window.__cantaraSlideFitInstalled = true;

    var CONTAINER = '.slide-container';
    // How the spoiler is shown, from the most to the least room it takes.
    var STEPS = ['full', 'line', 'none'];

    // Up to which size a screen is a small one, by its shorter side in CSS
    // pixels. Phones have 320 to 480. Up to NOT_SMALL the effect fades out, so
    // that nothing jumps while a window is being resized. A projector with 800
    // by 600 is beyond that and keeps the sizes of the design, and so does
    // a wide and low screen, such as a strip of LEDs.
    var SMALL = 480;
    var NOT_SMALL = 600;
    var WIDEST = 1024;

    // On a small screen, a line has room for about 32 letters, which are half
    // as wide as high on average, and a phone on its side for about 8 lines.
    var WIDTH_IN_TYPE = 16;
    var HEIGHT_IN_TYPE = 11;
    // The words are not made smaller than this for it.
    var SMALLEST_WORDS = 18;
    // How much of a small screen a margin may take on either side.
    var WIDEST_MARGIN = 0.05;

    // How much the type and the margins of a stage are scaled.
    //
    // One factor for all the type, worked out from the size of the words. So a
    // title, a spoiler and the meta line stay as much larger or smaller than
    // the words as the design has them, and no slide has another size than the
    // one before it. The margins have their own, one for each direction.
    //
    // The size is that of the stage and not of the window: the console on a
    // phone shows a projection as it is on the wall, laid out at full size.
    function scale(stage) {
        var width = stage.clientWidth;
        var height = stage.clientHeight;
        if (!width || !height) return;

        var small = width > WIDEST ? 0 : Math.min(1, Math.max(0,
            (NOT_SMALL - Math.min(width, height)) / (NOT_SMALL - SMALL)));

        function set(name, size, most) {
            var factor = size > most ? 1 - small * (1 - most / size) : 1;
            var now = parseFloat(stage.style.getPropertyValue(name)) || 1;
            // Every write is a change that is observed and leads back here.
            if (Math.abs(factor - now) > 0.004) {
                stage.style.setProperty(name, factor.toFixed(3));
            }
        }

        var words = parseFloat(stage.style.getPropertyValue('--slide-type-size')) || 0;
        set('--slide-type-scale', words, Math.max(SMALLEST_WORDS,
            Math.min(width / WIDTH_IN_TYPE, height / HEIGHT_IN_TYPE)));

        // The margins as designed: as they are, without the factor in them.
        var style = getComputedStyle(stage);
        function margin(name, one, other) {
            var now = parseFloat(stage.style.getPropertyValue(name)) || 1;
            return Math.max(parseFloat(style[one]), parseFloat(style[other])) / now;
        }
        set('--slide-margin-x', margin('--slide-margin-x', 'paddingLeft', 'paddingRight'),
            width * WIDEST_MARGIN);
        set('--slide-margin-y', margin('--slide-margin-y', 'paddingTop', 'paddingBottom'),
            height * WIDEST_MARGIN);
    }

    // The container stops growing at the height of the stage, so a slide
    // taller than its container is a slide taller than the stage.
    //
    // Not `scrollHeight`: that counts the descenders of the last line, which
    // reach past the line box when a design sets its lines close together, and
    // would call a slide with plenty of room too tall.
    function fits(container) {
        var slide = container.firstElementChild;
        return !slide || slide.offsetHeight <= container.clientHeight + 1;
    }

    // Verses of the Bible were divided by an estimate of the room they take.
    // Where that was too bold, they are set smaller until they fit. Not where
    // the type is scaled for a small screen: there a slide scrolls rather than
    // become unreadable.
    function tighten(container, stage) {
        delete container.dataset.tight;
        if (!container.querySelector('.bible-slide') || !container.clientHeight) return;
        if (stage && (parseFloat(stage.style.getPropertyValue('--slide-type-scale')) || 1) < 1) return;
        for (var size = 90; size >= 50 && !fits(container); size -= 10) {
            container.dataset.tight = size;
        }
    }

    function fit(container) {
        watch(container);
        var stage = container.closest('.presentation');
        if (stage) scale(stage);
        tighten(container, stage);
        if (!container.querySelector('.slide-spoiler')) {
            delete container.dataset.spoiler;
            return;
        }
        // Not laid out. The size observer reports when it is.
        if (!container.clientHeight) return;

        for (var i = 0; i < STEPS.length; i++) {
            container.dataset.spoiler = STEPS[i];
            if (fits(container)) return;
        }
    }

    // Observing an element again reports its size again, so an element already
    // watched is left alone — otherwise each fit would ask for the next.
    var watched = new WeakSet();
    function watch(container) {
        [container.closest('.presentation'), container, container.firstElementChild]
            .forEach(function (element) {
                if (!element || watched.has(element)) return;
                watched.add(element);
                sizes.observe(element);
            });
    }

    // Slides whose size changed, fitted together on the next frame: changing
    // an observed size from inside the observer is reported as an error.
    var waiting = new Set();
    function fitSoon(container) {
        if (!waiting.size) {
            requestAnimationFrame(function () {
                var due = Array.from(waiting);
                waiting.clear();
                due.forEach(function (each) {
                    if (each.isConnected) fit(each);
                });
            });
        }
        waiting.add(container);
    }

    // A window resized, a phone turned on its side, a font or a staff arriving.
    var sizes = new ResizeObserver(function (entries) {
        entries.forEach(function (entry) {
            var own = entry.target.closest(CONTAINER);
            if (own) {
                fitSoon(own);
            } else {
                entry.target.querySelectorAll(CONTAINER).forEach(fitSoon);
            }
        });
    });

    // A new slide, or a design edited under one. Fitted at once: this runs
    // before the browser paints, so the full spoiler does not flash up first.
    var changes = new MutationObserver(function (records) {
        var changed = new Set();
        records.forEach(function (record) {
            var target = record.target;
            var element = target.nodeType === 1 ? target : target.parentElement;
            var own = element && element.closest(CONTAINER);
            if (own) {
                changed.add(own);
            } else if (record.type === 'attributes' && element.matches('.presentation')) {
                // Drawing the stage again with another design replaces its
                // style, and the factors in it.
                element.querySelectorAll(CONTAINER).forEach(function (each) {
                    changed.add(each);
                });
            }
            record.addedNodes.forEach(function (node) {
                if (node.nodeType !== 1) return;
                if (node.matches(CONTAINER)) changed.add(node);
                node.querySelectorAll(CONTAINER).forEach(function (each) {
                    changed.add(each);
                });
            });
        });
        changed.forEach(function (container) {
            if (container.isConnected) fit(container);
        });
    });

    // The document rather than its body: a script in the head runs before
    // there is a body.
    changes.observe(document.documentElement, {
        childList: true,
        subtree: true,
        characterData: true,
        attributes: true,
        attributeFilter: ['style']
    });

    // The first slide may already be there when this runs.
    document.querySelectorAll(CONTAINER).forEach(fit);
})();
