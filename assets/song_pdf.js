// Draws one song onto pages and hands the pages back as pictures, which
// `src/logic/song_export.rs` puts into a PDF.
//
// The pages are drawn rather than set in PDF text because the fonts are the
// browser's: it has one for every script a song may be written in, and the
// PDF would have to carry each of them. At 300 dots per inch it prints the
// same.
//
// Dioxus runs this inside an async function, so the object returned at the end
// is the result of `document::eval(..).await`.
//
// The Rust side substitutes the __PLACEHOLDER__ tokens before evaluating this.
/*CANTARA_ENGRAVE*/

var sheet = __SHEET__;

// The paper in CSS pixels, and how many dots one of them gets on it: 300 to
// an inch, or on more than A4 as many as an A4 page has, which is as large as
// a picture may get on a phone.
var PAGE = { width: sheet.page[0], height: sheet.page[1] };
PAGE.margin = Math.min(57, Math.min(PAGE.width, PAGE.height) * 0.072);
var DOTS = Math.min(300 / 96, Math.sqrt(2480 * 3508 / (PAGE.width * PAGE.height)));
var CONTENT = PAGE.width - 2 * PAGE.margin;
var BOTTOM = PAGE.height - PAGE.margin;
var FAMILY = 'Helvetica, Arial, "Noto Sans", sans-serif';

var pages = [];
var canvas = null;
var context = null;
var y = 0;

function finishPage() {
    if (canvas) {
        pages.push(canvas.toDataURL('image/jpeg', 0.92).split(',')[1]);
    }
}

function newPage() {
    finishPage();
    canvas = document.createElement('canvas');
    canvas.width = Math.round(PAGE.width * DOTS);
    canvas.height = Math.round(PAGE.height * DOTS);
    context = canvas.getContext('2d');
    context.fillStyle = '#fff';
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.scale(DOTS, DOTS);
    context.fillStyle = '#000';
    context.textBaseline = 'alphabetic';
    y = PAGE.margin;
}

// Starts a new page unless there is room for `height` on this one.
function makeRoom(height) {
    if (y + height > BOTTOM && y > PAGE.margin) newPage();
}

// Sets the font and breaks `text` into lines that fit the page.
function wrapped(text, font) {
    context.font = font;
    var lines = [];
    var line = '';
    text.split(/\s+/).filter(Boolean).forEach(function (word) {
        var longer = line ? line + ' ' + word : word;
        if (line && context.measureText(longer).width > CONTENT) {
            lines.push(line);
            line = word;
        } else {
            line = longer;
        }
    });
    if (line) lines.push(line);
    return lines;
}

function write(text, style, size) {
    var font = style + ' ' + size + 'px ' + FAMILY;
    wrapped(text, font).forEach(function (line) {
        makeRoom(size * 1.4);
        // Set again: a new page is a new canvas with a font of its own.
        context.font = font;
        y += size * 1.4;
        context.fillText(line, PAGE.margin, y - size * 0.35);
    });
}

function loadPicture(source) {
    return new Promise(function (resolve, reject) {
        var picture = new Image();
        picture.onload = function () { resolve(picture); };
        picture.onerror = function () { reject(new Error('a staff could not be drawn')); };
        picture.src = source;
    });
}

// Engraves the tune, one drawing for each system, so that a page never ends in
// the middle of one.
async function drawTune(abc) {
    if (!isJianpu(abc)) await loadAbcjs(__ABCJS_URL__);

    // On the page, because abcjs measures the words, but out of sight.
    var desk = document.createElement('div');
    desk.style.cssText = 'position:fixed;left:-10000px;top:0;color:#000;width:' + CONTENT + 'px';
    document.body.appendChild(desk);
    try {
        if (isJianpu(abc)) {
            drawJianpu(desk, abc, {
                width: CONTENT, words: 11 * 4 / 3, family: FAMILY, size: 17,
                zoom: sheet.zoom, apart: true
            });
        } else {
            renderZoomed(window.ABCJS, desk, abc, CONTENT, sheet.zoom, {
                oneSvgPerLine: true,
                expandToWidest: true,
                minPadding: 3,
                lineThickness: 0.25,
                paddingtop: 0,
                paddingbottom: 0,
                paddingleft: 0,
                paddingright: 0,
                format: { vocalfont: 'Helvetica 11', gchordfont: 'Helvetica 11', stretchlast: 1 }
            });
        }

        var systems = Array.from(desk.querySelectorAll('svg')).map(function (svg) {
            var box = svg.getBoundingClientRect();
            return { svg: svg, width: box.width, height: box.height };
        }).filter(function (system) { return system.width > 0 && system.height > 0; });
        if (systems.length === 0) throw new Error('abcjs drew no staff');

        var widest = Math.max.apply(null, systems.map(function (system) { return system.width; }));
        for (var system of systems) {
            var scale = Math.min(
                CONTENT / widest,
                (PAGE.height - 2 * PAGE.margin) / system.height
            );
            var width = system.width * scale;
            var height = system.height * scale;

            // Drawn at the size it is printed at, or it would be enlarged from
            // the dots of the screen.
            var copy = system.svg.cloneNode(true);
            if (!copy.getAttribute('viewBox')) {
                copy.setAttribute('viewBox', '0 0 ' + system.width + ' ' + system.height);
            }
            copy.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
            copy.setAttribute('width', Math.ceil(width * DOTS));
            copy.setAttribute('height', Math.ceil(height * DOTS));
            copy.removeAttribute('style');
            copy.setAttribute('color', '#000');
            var picture = await loadPicture(
                'data:image/svg+xml;charset=utf-8,' +
                encodeURIComponent(new XMLSerializer().serializeToString(copy))
            );
            makeRoom(height);
            context.drawImage(picture, PAGE.margin, y, width, height);
            y += height;
        }
    } finally {
        desk.remove();
    }
}

try {
    newPage();
    write(sheet.title, 'bold', 24);
    sheet.credits.forEach(function (credit) { write(credit, 'italic', 13); });
    y += 18;

    if (sheet.tune) await drawTune(sheet.tune);

    sheet.blocks.forEach(function (block) {
        // A verse stays together where a page can hold it.
        var height = 15 * 1.4 * (block.lines.length + 1);
        if (height < BOTTOM - PAGE.margin) makeRoom(height);
        write(block.label, 'bold', 13);
        block.lines.forEach(function (line) { write(line, 'normal', 15); });
        y += 14;
    });

    if (sheet.footer.length > 0) {
        y += 6;
        sheet.footer.forEach(function (line) { write(line, 'normal', 10); });
    }
    finishPage();
    return { ok: true, pages: pages, width: canvas.width, height: canvas.height };
} catch (error) {
    return { ok: false, error: String(error && error.message ? error.message : error) };
}
