// Makes room on a slide that is taller than its screen, by giving up the
// spoiler: first down to a single line ending in "…", then altogether.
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

    function fit(container) {
        watch(container);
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
            if (own) changed.add(own);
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
