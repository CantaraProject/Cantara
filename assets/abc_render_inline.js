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

        element.removeAttribute('data-abc-error');
        element.innerHTML = '';
        // Measured without what the last drawing asked for.
        element.style.width = '';
        var room = element.clientWidth;

        engraveAbc(window.ABCJS, element, __ABC_NOTATION__, __VOCAL_FONT__, __SCALE__, __ZOOM__);

        // Words that need more than the page are drawn as wide as the page,
        // whatever the scale, so on a phone it would change nothing. Where the
        // page can be moved sideways the tune is as many times wider instead.
        if (__MAY_OVERFLOW__ && room > 0) {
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
    } catch (error) {
        fail(String(error && error.message ? error.message : error));
    }
})();
