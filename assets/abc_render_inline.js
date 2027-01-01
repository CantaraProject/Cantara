// Renders one ABC notation snippet into a container using abcjs.
//
// Cantara's song library hands out each notation row as a complete ABC tune
// (its own X:/M:/L:/K: header plus one `w:` lyrics line per system), so this
// script only has to load the library and draw it.
//
// The Rust side substitutes the __PLACEHOLDER__ tokens before evaluating this.
(async function () {
    /*CANTARA_ENGRAVE*/

    var containerId = __CONTAINER_ID__;

    function container() {
        return document.getElementById(containerId);
    }

    function fail(reason) {
        var element = container();
        if (!element) return;
        element.innerHTML = '';
        // The lyrics are shown in their own rows underneath, so an empty staff
        // is less disruptive on a projector than a wall of raw ABC source.
        element.setAttribute('data-abc-error', reason);
        console.error('abc_render_inline: ' + reason);
    }

    // Whoever moves a slider asks for many drawings a second. Only the last one
    // is made.
    var turn = {};
    if (container()) container().__abcTurn = turn;

    try {
        // 1. Load abcjs, once for all the notation rows of a slide.
        if (!isJianpu(__ABC_NOTATION__)) await loadAbcjs(__ABCJS_URL__);

        // 2. Wait two animation frames so the browser has laid the container
        //    out — abcjs sizes the staff to the width it finds.
        await new Promise(function (resolve) {
            requestAnimationFrame(function () { requestAnimationFrame(resolve); });
        });

        var element = container();
        if (!element) {
            // The slide moved on while we were loading; nothing to draw into.
            return;
        }
        if (element.__abcTurn && element.__abcTurn !== turn) return;
        element.__abcTurn = turn;

        if (element.__abcResize) element.__abcResize.disconnect();
        draw(element);

        // Where the systems are broken depends on the width of the page. Its
        // own changes by what is drawn, so the one around it is watched, and a
        // scroll bar that comes and goes is no reason to draw anew.
        if (__IS_PAGE__ && window.ResizeObserver && element.parentElement) {
            var around = element.parentElement;
            var drawnFor = around.clientWidth;
            var waiting = null;
            element.__abcResize = new ResizeObserver(function () {
                clearTimeout(waiting);
                waiting = setTimeout(function () {
                    // Something else was asked for since the page changed.
                    if (element.__abcTurn !== turn) return;
                    var now = around.clientWidth;
                    if (!element.isConnected || !now) return;
                    if (Math.abs(now - drawnFor) <= drawnFor * 0.05) return;
                    drawnFor = now;
                    try { draw(element); } catch (error) { fail(String(error)); }
                }, 150);
            });
            element.__abcResize.observe(around);
        }
    } catch (error) {
        fail(String(error && error.message ? error.message : error));
    }

    function draw(element) {
        element.removeAttribute('data-abc-error');
        element.innerHTML = '';
        // Measured without what the last drawing asked for.
        ['width', 'padding-bottom', 'overflow', 'display', 'position', 'vertical-align', '--column']
            .forEach(function (name) { element.style.removeProperty(name); });
        element.classList.remove('abcjs-container', 'abc-columns');
        if (__IS_PAGE__ && __COLUMN__ < 1) {
            drawColumns(element, __COLUMN__);
            return;
        }
        var room = element.clientWidth;

        engraveAbc(window.ABCJS, element, __ABC_NOTATION__, __VOCAL_FONT__, __SCALE__, __ZOOM__, __IS_PAGE__);

        // A bar that needs more than the page cannot be broken, and is drawn as
        // wide as the page, whatever the scale. Where the page can be moved
        // sideways the tune is as many times wider instead.
        if (__IS_PAGE__ && room > 0) {
            var drawn = element.querySelector('svg').viewBox.baseVal.width;
            var wider = __SCALE__ * Math.min(1, drawn / room);
            if (wider > 1.01) {
                element.style.width = wider * 100 + '%';
                // abcjs keeps the height in parts of the page's width, not of
                // the drawing's, and the end of the tune was cut off.
                var height = parseFloat(element.style.paddingBottom);
                if (height > 0) element.style.paddingBottom = height * wider + '%';
            }
        }
    }

    // The systems beside each other, each as wide as `column` of the page. The
    // stylesheet has the columns (`.abc-columns`), so the first thing put into
    // them says how much room there is for a system.
    function drawColumns(element, column) {
        element.classList.add('abc-columns');
        element.style.setProperty('--column', column);
        var sheet = document.createElement('div');
        element.appendChild(sheet);
        var room = sheet.clientWidth;
        engraveAbc(window.ABCJS, sheet, __ABC_NOTATION__, __VOCAL_FONT__, __SCALE__, __ZOOM__, true);

        // A bar that needs more than the column makes all of them wider, so that
        // the notes keep their size. What needs more than the page is as wide
        // as it is without columns, see above.
        var drawn = sheet.querySelector('svg').viewBox.baseVal.width;
        var page = element.clientWidth;
        var needed = __SCALE__ * drawn;
        if (needed > page) needed = Math.max(page, __SCALE__ * Math.min(page, drawn));
        if (room > 0 && needed > room * 1.01) {
            var gap = parseFloat(getComputedStyle(element).columnGap) || 0;
            column = (needed + gap) / (page + gap);
            if (needed > page * 1.01) element.style.width = needed / page * 100 + '%';
            column = Math.min(column, 1);
            element.style.setProperty('--column', column);
        }
        var systems = separateSystems(sheet.querySelector('svg'), Math.floor(1 / column + 0.001));
        element.replaceChildren.apply(element, systems);
    }
})();
