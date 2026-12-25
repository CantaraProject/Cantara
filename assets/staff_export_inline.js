// Draws one tune as a PNG, for a file that cannot hold a staff of its own.
//
// The staff is engraved beside whatever the window shows, exactly as on a
// slide, and then painted onto a canvas.
//
// Dioxus runs this inside an async function; the object returned at the end is
// what Rust gets. The Rust side substitutes the __PLACEHOLDER__ tokens before
// evaluating this.
/*CANTARA_ENGRAVE*/

var drawing = __DRAWING__;
var stage = document.createElement('div');

try {
    // The same promise as in `abc_render_inline.js`, so that the library is
    // loaded once whichever of the two needs it first.
    if (typeof window.ABCJS === 'undefined') {
        if (!window.__abcjsInitPromise) {
            window.__abcjsInitPromise = new Promise(function (resolve, reject) {
                var script = document.createElement('script');
                script.src = __ABCJS_URL__;
                script.onload = function () { resolve(); };
                script.onerror = function () {
                    window.__abcjsInitPromise = null;
                    reject(new Error('could not load abcjs from ' + script.src));
                };
                document.head.appendChild(script);
            });
        }
        await window.__abcjsInitPromise;
    }

    // In the page, because abcjs measures the words it sets, and out of sight.
    stage.style.cssText = 'position:fixed;left:-100000px;top:0;width:' + drawing.width + 'px';
    document.body.appendChild(stage);
    engraveAbc(window.ABCJS, stage, drawing.staff, drawing.vocal_font, drawing.scale);

    var svg = stage.querySelector('svg');
    var box = svg.viewBox.baseVal;
    var width = drawing.width;
    var height = Math.ceil(width * box.height / box.width);
    svg.removeAttribute('style');
    svg.removeAttribute('class');
    svg.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
    svg.setAttribute('width', width);
    svg.setAttribute('height', height);
    svg.setAttribute('color', '#' + drawing.color);

    var picture = new Image();
    picture.src = 'data:image/svg+xml;charset=utf-8,'
        + encodeURIComponent(new XMLSerializer().serializeToString(svg));
    await picture.decode();

    // Three times the presentation's own size, which is sharp on paper too.
    var sharpness = 3;
    var canvas = document.createElement('canvas');
    canvas.width = width * sharpness;
    canvas.height = height * sharpness;
    var context = canvas.getContext('2d');
    if (drawing.shadow) {
        context.shadowOffsetX = drawing.shadow[0] * sharpness;
        context.shadowOffsetY = drawing.shadow[1] * sharpness;
        context.shadowBlur = drawing.shadow[2] * sharpness;
        context.shadowColor = drawing.shadow[3];
    }
    context.drawImage(picture, 0, 0, canvas.width, canvas.height);
    return { ok: true, data: canvas.toDataURL('image/png') };
} catch (error) {
    return { ok: false, error: String(error && error.message ? error.message : error) };
} finally {
    stage.remove();
}
