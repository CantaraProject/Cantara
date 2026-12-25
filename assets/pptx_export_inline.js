// Builds a .pptx from the deck description produced by `src/logic/pptx.rs`.
//
// This file deliberately knows nothing about songs, slides or fonts: it walks
// the JSON and calls PptxGenJS. Every decision about what a slide should look
// like is made on the Rust side, where it can be tested without a browser.
//
// The bytes come back to Rust as base64, which puts them wherever the
// platform puts files (`logic::outgoing_files`). PptxGenJS's own download is
// not used: the desktop WebView silently drops the `<a download>` click that
// `writeFile` uses, so it looks like it worked and produces nothing.
//
// Dioxus runs this inside an async function, so the object returned at the end
// arrives back in Rust as the result of `document::eval(..).await`.
//
// The Rust side substitutes the __PLACEHOLDER__ tokens before evaluating this.
var deck = __DECK__;

try {
    // 1. Load PptxGenJS once; the promise is cached so a second export
    //    does not fetch it again.
    if (typeof window.PptxGenJS === 'undefined') {
        if (!window.__pptxgenInitPromise) {
            window.__pptxgenInitPromise = new Promise(function (resolve, reject) {
                var script = document.createElement('script');
                script.src = __PPTXGEN_URL__;
                script.onload = function () { resolve(); };
                script.onerror = function () {
                    // Let the next attempt try again rather than caching the failure.
                    window.__pptxgenInitPromise = null;
                    reject(new Error('could not load PptxGenJS from ' + script.src));
                };
                document.head.appendChild(script);
            });
        }
        await window.__pptxgenInitPromise;
    }

    if (typeof window.PptxGenJS === 'undefined') {
        return { ok: false, error: 'PptxGenJS loaded but did not register itself' };
    }

    // 2. Build the deck.
    var pptx = new window.PptxGenJS();

    // PptxGenJS only knows a handful of named layouts, so the size is
    // defined explicitly to match what the Rust side computed.
    pptx.defineLayout({ name: 'CANTARA', width: deck.width, height: deck.height });
    pptx.layout = 'CANTARA';

    // The size of a picture, which PptxGenJS does not look up itself.
    var load = async function (data) {
        var picture = new Image();
        picture.src = data;
        await picture.decode();
        return picture;
    };

    // The pictures behind the slides. Each becomes the background of a slide
    // master, so that the file carries it once.
    for (var number = 0; number < deck.backdrops.length; number++) {
        var backdrop = deck.backdrops[number];
        var canvas = document.createElement('canvas');
        canvas.width = 1920;
        canvas.height = Math.round(1920 * deck.height / deck.width);
        var context = canvas.getContext('2d');
        context.fillStyle = '#' + backdrop.color;
        context.fillRect(0, 0, canvas.width, canvas.height);
        try {
            var photo = await load(backdrop.data);
            // As `background-size: cover` does it.
            var zoom = Math.max(canvas.width / photo.naturalWidth, canvas.height / photo.naturalHeight);
            var across = photo.naturalWidth * zoom;
            var down = photo.naturalHeight * zoom;
            context.globalAlpha = backdrop.opacity;
            context.drawImage(photo, (canvas.width - across) / 2, (canvas.height - down) / 2, across, down);
        } catch (error) {
            // The colour of the design is there without it.
            console.error('pptx_export_inline: a background picture could not be read');
        }
        pptx.defineSlideMaster({
            title: 'CANTARA_' + number,
            background: { data: canvas.toDataURL('image/jpeg', 0.92) }
        });
    }

    // One text shape: every line is a paragraph, so that the distance to the
    // text above can go in front of the first line of each.
    var linesOf = function (shape) {
        var lines = [];
        shape.paragraphs.forEach(function (paragraph) {
            paragraph.text.split('\n').forEach(function (line, place) {
                var options = {
                    fontSize: paragraph.font_size,
                    fontFace: paragraph.font_face,
                    color: paragraph.color,
                    bold: paragraph.bold,
                    italic: paragraph.italic,
                    align: paragraph.align,
                    // CSS counts from the size of the font, PowerPoint from
                    // the height the font asks for, which is about 1.2 of it.
                    lineSpacingMultiple: Math.round(paragraph.line_height / 1.2 * 100) / 100,
                    breakLine: true
                };
                if (place === 0 && paragraph.space_before > 0) {
                    options.paraSpaceBefore = paragraph.space_before;
                }
                if (paragraph.outline) {
                    options.outline = { color: paragraph.outline.color, size: paragraph.outline.width };
                }
                // A paragraph without a letter would not be written.
                lines.push({ text: line === '' ? ' ' : line, options: options });
            });
        });
        return lines;
    };

    for (var slideSpec of deck.slides) {
        var slide;
        if (slideSpec.backdrop === null) {
            slide = pptx.addSlide();
            slide.background = { color: slideSpec.background };
        } else {
            slide = pptx.addSlide({ masterName: 'CANTARA_' + slideSpec.backdrop });
        }

        for (var shape of slideSpec.shapes) {
            var place = { x: shape.x, y: shape.y, w: shape.w, h: shape.h };
            if (shape.kind === 'box') {
                slide.addShape('roundRect', Object.assign(place, {
                    fill: { color: shape.color, transparency: shape.transparency },
                    rectRadius: shape.corner_radius
                }));
            } else if (shape.kind === 'text') {
                var options = Object.assign(place, {
                    margin: 0,
                    valign: shape.valign,
                    // Keeps a long verse inside its box instead of letting
                    // it run off the slide.
                    fit: 'shrink'
                });
                // A shadow belongs to the whole shape in PowerPoint.
                var shadow = shape.paragraphs[0] && shape.paragraphs[0].shadow;
                if (shadow) {
                    options.shadow = {
                        type: 'outer',
                        color: shadow.color,
                        opacity: shadow.opacity,
                        blur: Math.min(100, shadow.blur),
                        offset: Math.min(200, Math.hypot(shadow.offset_x, shadow.offset_y)),
                        angle: Math.round((Math.atan2(shadow.offset_y, shadow.offset_x) * 180 / Math.PI + 360) % 360)
                    };
                }
                slide.addText(linesOf(shape), options);
            } else if (shape.kind === 'image') {
                if (shape.contain) {
                    try {
                        var size = await load(shape.data);
                        var fit = Math.min(shape.w / size.naturalWidth, shape.h / size.naturalHeight);
                        place.w = size.naturalWidth * fit;
                        place.h = size.naturalHeight * fit;
                        place.x += (shape.w - place.w) / 2;
                        place.y += (shape.h - place.h) / 2;
                    } catch (error) {
                        // PowerPoint may read what this browser does not.
                        console.error('pptx_export_inline: a picture could not be measured');
                    }
                }
                slide.addImage(Object.assign(place, { data: shape.data }));
            } else if (shape.kind === 'media') {
                // PowerPoint plays this itself, from bytes carried inside the
                // .pptx — so the deck still works on a machine that has never
                // seen the original file. Which formats it can play is decided
                // on the Rust side; see `powerpoint_can_play`.
                slide.addMedia(Object.assign(place, { type: 'video', data: shape.data }));
            }
        }
    }

    // 3. Hand over the result.
    var data = await pptx.write({ outputType: 'base64' });
    if (!data) {
        return { ok: false, error: 'PptxGenJS produced no data' };
    }
    return { ok: true, slides: deck.slides.length, data: data };
} catch (error) {
    return { ok: false, error: String(error && error.message ? error.message : error) };
}
