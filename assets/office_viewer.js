// Draws the slides of PowerPoint and OpenDocument presentations.
//
// Loaded once per window, like `pdf_viewer.js`, and built the same way: what
// has been read and drawn is kept here, and Rust says what it wants. The
// drawing itself is done by the library in `node_modules/cantara-office`.
//
// What is drawn are *layers*. Rust takes every slide apart into the pictures
// it is stacked from (see `src/logic/office/mod.rs`) and hands over a
// presentation with one slide for each. The first of a page has the background
// on it; the others are transparent where they are empty. What moves on a page
// is moved by CSS, so a layer is drawn once however much happens on it.
//
//   acquire(key, url, lib)      — open a presentation from an address; says
//                                 `wanted` when its bytes have to be handed
//                                 over instead
//   give(key, bytes)            — put bytes down for `open`, without base64
//   open(key, base64, lib)      — hand it over
//   abandon(key)                — the bytes `acquire` asked for cannot be had
//   draw(id, ahead)             — draw the layers of a page that is on screen,
//                                 and then those of the pages `ahead`
//   still(id, key, layers)      — a page onto one canvas, for a thumbnail
//   picture(key, layers, width) — layers put together, as a `data:` URL, with
//                                 nothing on screen

(function () {
    if (window.cantaraOffice) return;

    /** Presentations that have been read, by key (the file's path). */
    var decks = {};
    var opening = {};
    /** The address each was read from. A file that was changed has another. */
    var addresses = {};
    /** Who has been asked for the bytes, by key; the others wait. */
    var claims = {};
    var given = {};
    var CLAIM_PATIENCE = 120000;
    var libLoading = null;

    /** Layers already drawn: `key#index@width` to a canvas. */
    var drawings = new Map();
    /** Those being drawn just now, by the same name. */
    var drawing = {};
    /** How many pixels the kept ones may have between them. About 256 MB. */
    var PIXEL_BUDGET = 64 * 1024 * 1024;
    /** And how wide a layer is drawn at most. Sharper than any projector. */
    var MAX_WIDTH = 3840;

    function loadLib(url) {
        if (!libLoading) {
            libLoading = import(url).then(async function (lib) {
                return {
                    Presentation: lib.PptxPresentation,
                    helpers: {
                        odp: await readerForOdp(lib, url),
                        chartEx: lib.chartEx, threeD: lib.threeD, tiff: lib.tiff,
                    },
                };
            });
            // A failure is not kept: the next slide tries again.
            libLoading.catch(function () { libLoading = null; });
        }
        return libLoading;
    }

    /** The reader for OpenDocument only takes addresses of a kind it knows,
     *  and in a window of the desktop program the files of the program have one
     *  of their own (`dioxus://`). It is given copies there. */
    async function readerForOdp(lib, url) {
        var base = new URL(url, location.href);
        if (/^https?:$/.test(base.protocol)) return lib.odp;
        async function copyOf(name, type) {
            var answer = await fetch(new URL(name, base));
            if (!answer.ok) throw new Error(name + ' was not found');
            return URL.createObjectURL(new Blob([await answer.arrayBuffer()], { type: type }));
        }
        return lib.createOdp({
            wasmUrl: await copyOf('opendocument_odp_bg.wasm', 'application/wasm'),
            moduleUrl: await copyOf('odp-source-module.mjs', 'text/javascript'),
        });
    }

    function bytesOf(base64) {
        var raw = atob(base64);
        var bytes = new Uint8Array(raw.length);
        for (var i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
        return bytes;
    }

    function adopt(key, deck, address) {
        var replaced = decks[key];
        decks[key] = deck;
        addresses[key] = address;
        if (!replaced) return;
        Array.from(drawings.keys()).forEach(function (name) {
            if (name.indexOf(key + '#') === 0) drawings.delete(name);
        });
        // A layer of it may still be being drawn.
        setTimeout(function () {
            if (replaced.destroy) replaced.destroy();
        }, 10000);
    }

    /** Reads a presentation, once however many ask for it at a time. */
    function openOnce(key, address, libUrl, source) {
        if (!opening[key]) {
            opening[key] = (async function () {
                var lib = await loadLib(libUrl);
                var bytes = await source();
                adopt(key, await lib.Presentation.load(bytes, lib.helpers), address);
            })().finally(function () { delete opening[key]; });
        }
        return opening[key];
    }

    function settleClaim(key) {
        var claim = claims[key];
        if (!claim) return;
        delete claims[key];
        clearTimeout(claim.timer);
        claim.settle();
    }

    function remember(name, canvas) {
        drawings.delete(name);
        drawings.set(name, canvas);
        var total = 0;
        drawings.forEach(function (kept) { total += kept.width * kept.height; });
        while (drawings.size > 1 && total > PIXEL_BUDGET) {
            var oldest = drawings.keys().next().value;
            var gone = drawings.get(oldest);
            total -= gone.width * gone.height;
            drawings.delete(oldest);
        }
    }

    /** One layer, `width` pixels wide, on a canvas of its own. */
    function drawLayer(key, index, bottom, width) {
        width = Math.max(1, Math.min(MAX_WIDTH, Math.round(width)));
        var name = key + '#' + index + '@' + width;
        var kept = drawings.get(name);
        if (kept) {
            remember(name, kept);
            return Promise.resolve(kept);
        }
        if (!drawing[name]) {
            drawing[name] = (async function () {
                var deck = decks[key];
                if (!deck) throw new Error('the presentation is not open');
                var canvas = document.createElement('canvas');
                if (!bottom) leaveOutPaper(canvas);
                await deck.renderSlide(canvas, index, { width: width, dpr: 1 });
                // Unless it was replaced by a newer one in the meantime.
                if (decks[key] === deck) remember(name, canvas);
                return canvas;
            })().finally(function () { delete drawing[name]; });
        }
        return drawing[name];
    }

    /** The library begins every slide with a sheet of white, whatever the
     *  slide says about its background. A layer has to be seen through. */
    function leaveOutPaper(canvas) {
        var context = canvas.getContext('2d');
        var fillRect = context.fillRect;
        context.fillRect = function (x, y, width, height) {
            context.fillRect = fillRect;
            if (x === 0 && y === 0) return;
            fillRect.call(context, x, y, width, height);
        };
    }

    function screenDensity() {
        var ratio = window.devicePixelRatio || 1;
        if (!isFinite(ratio) || ratio <= 0) ratio = 1;
        return Math.min(4, Math.max(1, Math.round(ratio * 4) / 4));
    }

    /** How wide the layers of a page are drawn: as sharp as the screen, unless
     *  there are so many that they would not fit into memory together. */
    function widthFor(page, count) {
        var width = page.clientWidth * screenDensity();
        var ratio = page.clientHeight / Math.max(1, page.clientWidth);
        var most = Math.sqrt(PIXEL_BUDGET / Math.max(1, count) / Math.max(0.1, ratio));
        return Math.round(Math.min(width, most, MAX_WIDTH));
    }

    /** Draws a page again when it changes size. The overview is laid out, and
     *  its thumbnails are resized, after the first drawing was asked for. */
    function redrawWhenResized(page, again) {
        if (page.__cantaraWatched || typeof ResizeObserver === 'undefined') return;
        page.__cantaraWatched = true;
        var pending = null;
        var observer = new ResizeObserver(function () {
            if (!page.isConnected) {
                observer.disconnect();
                page.__cantaraWatched = false;
                clearTimeout(pending);
                return;
            }
            var was = page.__cantaraWidth || 0;
            if (page.clientWidth === 0 || Math.abs(page.clientWidth - was) < 2) return;
            clearTimeout(pending);
            // Once the size has come to rest, but the first drawing at once.
            pending = setTimeout(function () {
                if (page.isConnected) again();
            }, was ? 120 : 0);
        });
        observer.observe(page);
    }

    /** Layers put together on one canvas. Each says which slide it is, whether
     *  it is the bottom one, and how it stands: moved, turned and scaled
     *  around a point, all as shares of the slide. */
    async function compose(key, layers, width) {
        var result = document.createElement('canvas');
        var context = result.getContext('2d');
        for (var i = 0; i < layers.length; i++) {
            var layer = layers[i];
            var drawn = await drawLayer(key, layer.index, layer.bottom, width);
            if (i === 0) {
                result.width = drawn.width;
                result.height = drawn.height;
            }
            var w = result.width;
            var h = result.height;
            context.save();
            context.globalAlpha = layer.opacity;
            context.translate(
                (layer.origin[0] + layer.offset[0]) * w,
                (layer.origin[1] + layer.offset[1]) * h
            );
            context.rotate(layer.rotation * Math.PI / 180);
            context.scale(layer.scale[0], layer.scale[1]);
            context.drawImage(drawn, -layer.origin[0] * w, -layer.origin[1] * h);
            context.restore();
        }
        return result;
    }

    /** A thumbnail is laid out as large as the slide and scaled down, so its
     *  own width says little about how sharp it has to be. The overview's can
     *  be made larger without being laid out again, hence the least there is. */
    var LEAST_STILL = 640;

    /** One after the other: the overview asks for every page of the service
     *  at once, and the page on the wall should not have to wait for them. */
    var stills = Promise.resolve();

    var ahead = 0;

    /** Draws the pages that come next while nobody is waiting for anything. */
    async function drawAhead(key, pages, width) {
        var mine = ++ahead;
        for (var page = 0; page < pages.length; page++) {
            for (var i = 0; i < pages[page].length; i++) {
                // Something newer is on screen.
                if (mine !== ahead) return;
                try {
                    await drawLayer(key, pages[page][i], i === 0, width);
                } catch (e) {
                    return;
                }
            }
        }
    }

    window.cantaraOffice = {
        acquire: async function (key, url, libUrl) {
            if (decks[key] && (!url || addresses[key] === url || !addresses[key])) {
                return { ok: true };
            }
            if (url) {
                try {
                    await openOnce(key, url, libUrl, async function () {
                        var answer = await fetch(url);
                        if (!answer.ok) throw new Error('status ' + answer.status);
                        return await answer.arrayBuffer();
                    });
                    return { ok: true };
                } catch (e) {
                    console.warn('cantaraOffice: ' + key + ' cannot be read from its address: ' + e);
                }
            }
            while (!decks[key]) {
                if (opening[key]) {
                    try { await opening[key]; } catch (e) { /* ask for it below */ }
                    continue;
                }
                if (!claims[key]) {
                    var claim = {};
                    claim.done = new Promise(function (resolve) { claim.settle = resolve; });
                    claim.timer = setTimeout(function () { settleClaim(key); }, CLAIM_PATIENCE);
                    claims[key] = claim;
                    return { wanted: true };
                }
                await claims[key].done;
                // Given up on. Whoever asks next starts anew.
                if (!decks[key] && !opening[key]) return { error: 'the file cannot be read' };
            }
            return { ok: true };
        },

        /** Where the presentation is read from; `null` if it was handed over. */
        addressOf: function (key) {
            return addresses[key] || null;
        },

        give: function (key, bytes) {
            given[key] = bytes;
        },

        abandon: function (key) {
            settleClaim(key);
        },

        open: async function (key, base64, libUrl) {
            try {
                if (!decks[key]) {
                    await openOnce(key, null, libUrl, async function () {
                        var bytes = base64 === null ? given[key] : bytesOf(base64);
                        return bytes.buffer.slice(
                            bytes.byteOffset, bytes.byteOffset + bytes.byteLength
                        );
                    });
                }
                return { ok: true };
            } catch (e) {
                console.error('cantaraOffice.open: ' + e);
                return { ok: false, error: String(e && e.message ? e.message : e) };
            } finally {
                delete given[key];
                settleClaim(key);
            }
        },

        /** Draws the page with this id. It is not to be seen, and what happens
         *  on it does not begin, until all of it is there: the attribute set
         *  at the end is what its stylesheet waits for. */
        draw: async function (id, next) {
            try {
                var page = document.getElementById(id);
                if (!page) return { drawn: false };
                redrawWhenResized(page, function () {
                    window.cantaraOffice.draw(page.id, []);
                });
                // Not laid out yet; the observer draws it when it is.
                if (page.clientWidth === 0) return { drawn: false };

                var key = page.getAttribute('data-office');
                if (!decks[key]) return { drawn: false, missing: true };
                page.__cantaraWidth = page.clientWidth;
                var canvases = Array.from(page.querySelectorAll('canvas[data-layer]'));
                var width = widthFor(page, canvases.length);
                // Anything being drawn ahead has to wait.
                ahead++;
                // One after the other, and with a look at the page in between:
                // it may have been turned past meanwhile. Whoever goes on
                // faster than a large page is drawn would otherwise wait for
                // every one of those, in front of an empty screen.
                var layers = [];
                for (var i = 0; i < canvases.length; i++) {
                    await new Promise(function (resolve) { setTimeout(resolve, 0); });
                    if (!page.isConnected) return { drawn: false };
                    layers.push(await drawLayer(
                        key, Number(canvases[i].getAttribute('data-index')), i === 0, width
                    ));
                }
                canvases.forEach(function (canvas, position) {
                    canvas.width = layers[position].width;
                    canvas.height = layers[position].height;
                    canvas.getContext('2d').drawImage(layers[position], 0, 0);
                });
                page.setAttribute('data-drawn', '');
                drawAhead(key, next, width);
                return { drawn: true };
            } catch (e) {
                console.error('cantaraOffice.draw: ' + e);
                return { drawn: false, error: String(e && e.message ? e.message : e) };
            }
        },

        /** Draws a page as it stands onto the canvas with this id. */
        still: function (id, key, layers) {
            var turn = stills.then(async function () {
                var canvas = document.getElementById(id);
                if (!canvas || !decks[key]) return { drawn: false };
                canvas.__cantaraStill = layers;
                redrawWhenResized(canvas, function () {
                    window.cantaraOffice.still(id, key, canvas.__cantaraStill);
                });
                if (canvas.clientWidth === 0) return { drawn: false };
                canvas.__cantaraWidth = canvas.clientWidth;
                var seen = Math.max(LEAST_STILL, canvas.getBoundingClientRect().width);
                var width = Math.min(seen, canvas.clientWidth) * screenDensity();
                var drawn = await compose(key, layers, width);
                // Another page was asked for on the same canvas meanwhile.
                if (canvas.__cantaraStill !== layers) return { drawn: false };
                canvas.width = drawn.width;
                canvas.height = drawn.height;
                canvas.getContext('2d').drawImage(drawn, 0, 0);
                canvas.setAttribute('data-drawn', '');
                // What is on screen may want to be drawn, too.
                await new Promise(function (resolve) { setTimeout(resolve, 0); });
                return { drawn: true };
            }).catch(function (e) {
                console.error('cantaraOffice.still: ' + e);
                return { drawn: false, error: String(e && e.message ? e.message : e) };
            });
            stills = turn;
            return turn;
        },

        /** Layers put together into one picture, with nothing on screen. */
        picture: async function (key, layers, width) {
            try {
                var result = await compose(key, layers, width);
                return { data: result.toDataURL('image/png') };
            } catch (e) {
                console.error('cantaraOffice.picture: ' + e);
                return { error: String(e && e.message ? e.message : e) };
            }
        },
    };
})();
