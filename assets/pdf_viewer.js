// Everything Cantara does with a PDF, living in the page rather than being
// sent to it.
//
// This file is loaded **once per window**, like the presentation's stylesheet
// and its other scripts. What used to happen instead was that the Rust side
// shipped the whole rendering program as source text on every single draw:
// thirteen kilobytes per slide change, and two hundred and seventy across
// twenty-one separate calls to open the presenter console's overview. That is
// what made changing a slide slow and the overview slower. Now Rust says which
// page it wants — `cantaraPdf.show('canvas-id', 'file.pdf', 3)` — and the work
// happens here, where the document already is.
//
// Three things are kept between calls, and keeping them is the whole point:
//
//   __docs    the parsed documents, one per file
//   __pages   pages already drawn, keyed by document, page and width
//   __opening documents currently being fetched, so twenty thumbnails of one
//             file fetch it once between them
//
// The API is deliberately small:
//
//   isOpen(key)                  — is the document here?
//   acquire(key, url, chunk, …)  — open it from an address, fetching only the
//                                  pieces a page needs; says `wanted` when the
//                                  bytes have to be handed over instead
//   give(key, bytes)             — put bytes down for `open`, without base64
//   open(key, base64, urls)      — hand it over; safe to call concurrently
//   abandon(key)                 — the bytes `acquire` asked for cannot be had
//   pageCount(key)
//   show(canvasId, key, page)    — draw onto a canvas that is on screen
//   pageImage(key, page, width)  — draw a page and give back a `data:` URL,
//                                  with nothing on screen and nothing shown;
//                                  what the pptx export and, later, streaming
//                                  need
//   prefetch(key, pages, width)  — draw pages ahead, in the background
//   setupScroll(containerId, key)— the detail view's scrolling document
//   bitmapSize(width, height)    — canvas pixels for a viewport; rounded down
//                                  when rounding would pass the pixel cap

(function () {
    if (window.cantaraPdf) return;

    // ── Animation frames in a window that is not being drawn ─────────────────
    //
    // PDF.js draws a page in chunks and asks for the next chunk with
    // `requestAnimationFrame`. A window that is hidden, minimised or wholly
    // covered by another one is given no frames, so the drawing stops wherever
    // it got to and the canvas stays black. Both of Cantara's windows are
    // regularly in that state: the presentation covers the main window on a
    // single screen, and the console is behind it until the moderator brings it
    // forward. It is also the state a window is in while a deck is being
    // exported, where nothing is on screen at all.
    //
    // The timer only ever gets there first when a frame does not arrive, so a
    // window that is being drawn normally keeps its own pace.
    (function installFrameFallback() {
        var request = window.requestAnimationFrame.bind(window);
        var cancel = window.cancelAnimationFrame.bind(window);
        var timers = new Map();
        window.requestAnimationFrame = function (callback) {
            var handle;
            var fired = false;
            var run = function (time) {
                if (fired) return;
                fired = true;
                var timer = timers.get(handle);
                if (timer !== undefined) {
                    clearTimeout(timer);
                    timers.delete(handle);
                }
                callback(time);
            };
            handle = request(run);
            timers.set(handle, setTimeout(function () { run(performance.now()); }, 50));
            return handle;
        };
        window.cancelAnimationFrame = function (handle) {
            var timer = timers.get(handle);
            if (timer !== undefined) {
                clearTimeout(timer);
                timers.delete(handle);
            }
            cancel(handle);
        };
    })();

    // ── State ────────────────────────────────────────────────────────────────

    /** Parsed documents, by key (the file's path). */
    var docs = {};
    /** Documents being fetched, by key: a promise that settles when they are. */
    var opening = {};
    /** The address each document was opened from. A file that was changed has
     *  another address, and is opened again rather than shown as it was. */
    var addresses = {};
    /** Who has been asked for a document's bytes, by key. Everybody else who
     *  wants the document waits for them instead of sending the same
     *  megabytes again. */
    var claims = {};
    /** Bytes put down by `give`, until `open` takes them up. */
    var given = {};
    /** How long one caller is waited for. It may have been a slide that was
     *  taken down before it answered. */
    var CLAIM_PATIENCE = 120000;
    /** PDF.js itself, once it has been imported. */
    var lib = null;
    var libLoading = null;
    /** Pages already drawn: `key#page@widthxdensity` to a canvas holding the
     *  page. */
    var pages = new Map();

    /** How many drawn pages are kept. A page at presentation size is several
     *  megabytes, so this is the balance between never drawing a page twice
     *  and holding a whole document in pictures. */
    var PAGE_LIMIT = 16;
    /** And how many pixels they may have between them. Pages drawn for a
     *  phone's or a high-resolution monitor's screen have several times the
     *  pixels of one drawn for an ordinary monitor, so sixteen of them can be
     *  more memory than a phone gives a page. About 256 MB. */
    var PIXEL_BUDGET = 64 * 1024 * 1024;

    function pixelsOf(drawn) {
        return drawn.canvas.width * drawn.canvas.height;
    }

    function pageKey(key, page, width, density) {
        return key + '#' + page + '@' + Math.round(width) + 'x' + (density || 1);
    }

    /** The most pixels one drawn page may have. A phone's browser refuses a
     *  canvas much past this (iOS stops at about sixteen million), and a page
     *  this large is already sharper than any screen it is shown on. */
    var MAX_PAGE_PIXELS = 16 * 1024 * 1024;
    var MAX_PAGE_SIDE = 8192;

    /** Bitmap size for a viewport, never rounded past a limit it already met.
     *
     *  The cap above is applied before this, in fractional pixels. Rounding
     *  each side afterwards can step over it: a 4:3 page shown at 1920×1440
     *  with density 3 lands on 16,777,310 pixels, and a browser that enforces
     *  the limit then refuses the canvas and the page stays blank. When the
     *  rounded size no longer fits but the size before rounding did, round
     *  down. A page that was never capped — an export at the width asked for —
     *  keeps ordinary rounding, even if that is larger than the cap. */
    function fitsBudget(width, height) {
        return width <= MAX_PAGE_SIDE && height <= MAX_PAGE_SIDE
            && width * height <= MAX_PAGE_PIXELS;
    }

    function bitmapSize(width, height) {
        var roundedW = Math.max(1, Math.round(width));
        var roundedH = Math.max(1, Math.round(height));
        if (fitsBudget(roundedW, roundedH)) return { width: roundedW, height: roundedH };
        var flooredW = Math.max(1, Math.floor(width));
        var flooredH = Math.max(1, Math.floor(height));
        if (fitsBudget(flooredW, flooredH)) return { width: flooredW, height: flooredH };
        return { width: roundedW, height: roundedH };
    }

    /** How many device pixels a CSS pixel is on this screen.
     *
     *  A page drawn at one canvas pixel per CSS pixel is sharp on a desktop
     *  monitor, where the two are the same, and blurred on a phone, where a
     *  CSS pixel is two or three of the screen's: the browser stretches the
     *  small picture to fill the space, and the text on a page goes soft. So
     *  the page is drawn at the screen's own resolution and shown at its CSS
     *  size. Rounded to a quarter so a zoom level does not make a new cache
     *  entry for every fraction. */
    function screenDensity() {
        var ratio = window.devicePixelRatio || 1;
        if (!isFinite(ratio) || ratio <= 0) ratio = 1;
        return Math.min(4, Math.max(1, Math.round(ratio * 4) / 4));
    }

    function remember(cacheKey, drawn) {
        pages.delete(cacheKey);
        pages.set(cacheKey, drawn);
        var total = 0;
        pages.forEach(function (kept) { total += pixelsOf(kept); });
        // The page just drawn is the newest and stays, whatever its size.
        while (pages.size > 1 && (pages.size > PAGE_LIMIT || total > PIXEL_BUDGET)) {
            var oldest = pages.keys().next().value;
            total -= pixelsOf(pages.get(oldest));
            pages.delete(oldest);
        }
    }

    // ── Loading ──────────────────────────────────────────────────────────────

    async function loadLib(pdfjsUrl, workerUrl) {
        if (lib) return lib;
        if (!libLoading) {
            libLoading = import(pdfjsUrl).then(function (loaded) {
                loaded.GlobalWorkerOptions.workerSrc = workerUrl;
                lib = loaded;
                return lib;
            });
        }
        return await libLoading;
    }

    function bytesOf(base64) {
        var raw = atob(base64);
        var bytes = new Uint8Array(raw.length);
        for (var i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
        return bytes;
    }

    /** Puts a parsed document in place, and lets go of the one it replaces. */
    function adopt(key, doc, address) {
        var replaced = docs[key];
        docs[key] = doc;
        addresses[key] = address;
        if (!replaced) return;
        Array.from(pages.keys()).forEach(function (drawn) {
            if (drawn.indexOf(key + '#') === 0) pages.delete(drawn);
        });
        // A page of it may still be being drawn.
        setTimeout(function () { replaced.destroy(); }, 10000);
    }

    function settleClaim(key) {
        var claim = claims[key];
        if (!claim) return;
        delete claims[key];
        clearTimeout(claim.timer);
        claim.settle();
    }

    /** Opens a document, once however many ask for it at the same time.
     *
     *  @param source what `getDocument` is given; called only if needed. */
    async function openOnce(key, address, pdfjsUrl, workerUrl, source) {
        if (!opening[key]) {
            opening[key] = (async function () {
                var pdfjs = await loadLib(pdfjsUrl, workerUrl);
                adopt(key, await pdfjs.getDocument(source()).promise, address);
            })().finally(function () { delete opening[key]; });
        }
        await opening[key];
    }

    // ── Drawing ──────────────────────────────────────────────────────────────

    /** Draws a page into a canvas of its own, at `width`×`height` CSS pixels
     *  at most, with `density` canvas pixels to each of them (1 if not given:
     *  a picture for export is exactly as wide as asked).
     *
     *  `width` and `height` of the result are the size in CSS pixels; the
     *  canvas in it holds `density` times as many. */
    async function drawPage(key, page, width, height, density) {
        var doc = docs[key];
        if (!doc) return null;
        density = density || 1;

        var target = pageKey(key, page, width, density);
        var cached = pages.get(target);
        if (cached) {
            remember(target, cached);
            return cached;
        }

        var pdfPage = await doc.getPage(page);
        var unscaled = pdfPage.getViewport({ scale: 1 });
        var scale = height
            ? Math.min(width / unscaled.width, height / unscaled.height)
            : width / unscaled.width;
        var shown = pdfPage.getViewport({ scale: scale });

        // As sharp as the screen, but never larger than a browser will draw.
        var sharpness = density;
        var side = Math.max(shown.width, shown.height) * sharpness;
        if (side > MAX_PAGE_SIDE) sharpness *= MAX_PAGE_SIDE / side;
        var area = shown.width * shown.height * sharpness * sharpness;
        if (area > MAX_PAGE_PIXELS) sharpness *= Math.sqrt(MAX_PAGE_PIXELS / area);
        // Never coarser than one canvas pixel per CSS pixel, as it always was.
        sharpness = Math.max(sharpness, 1);
        var viewport = pdfPage.getViewport({ scale: scale * sharpness });

        var buffer = document.createElement('canvas');
        var bitmap = bitmapSize(viewport.width, viewport.height);
        buffer.width = bitmap.width;
        buffer.height = bitmap.height;
        await pdfPage.render({
            canvasContext: buffer.getContext('2d'),
            viewport: viewport,
        }).promise;

        var drawn = { canvas: buffer, width: shown.width, height: shown.height };
        remember(target, drawn);
        return drawn;
    }

    /** Puts a finished page onto a canvas that is on screen, in one go.
     *
     *  A canvas is cleared the moment its `width` is assigned, so drawing into
     *  the one being looked at means showing nothing until the page is
     *  finished — a blink of empty screen in front of an audience. The page is
     *  drawn beside it and copied across when it is complete, so what is on
     *  screen goes straight from the old page to the new one. */
    function present(canvas, drawn) {
        canvas.style.width = Math.round(drawn.width) + 'px';
        canvas.style.height = Math.round(drawn.height) + 'px';
        // Should the room turn out smaller than what the page was drawn for —
        // the canvas's own `max-width`/`max-height` stepping in — the page is
        // scaled down whole rather than squashed in one direction.
        canvas.style.objectFit = 'contain';
        canvas.width = drawn.canvas.width;
        canvas.height = drawn.canvas.height;
        canvas.getContext('2d').drawImage(drawn.canvas, 0, 0);
        canvas.style.visibility = 'visible';
    }

    /** The slide a canvas sits in, which is what decides how big its page is
     *  drawn. Only a real slide: falling back to the parent would mean
     *  measuring a box that is itself sized by the canvas. */
    function slideOf(canvas) {
        return canvas.closest('.presentation');
    }

    /** The space a canvas has, from the slide it sits in. */
    function spaceFor(canvas) {
        var box = slideOf(canvas) || canvas.parentElement;
        var width = box ? box.clientWidth : 0;
        var height = box ? box.clientHeight : 0;
        if (box && width > 0 && height > 0) {
            var style = getComputedStyle(box);
            width -= (parseFloat(style.paddingLeft) || 0) + (parseFloat(style.paddingRight) || 0);
            height -= (parseFloat(style.paddingTop) || 0) + (parseFloat(style.paddingBottom) || 0);
        }
        if (width <= 0) width = window.innerWidth || 800;
        if (height <= 0) height = window.innerHeight || 600;
        return { width: width, height: height };
    }

    /** Draws the page again when the slide it is in changes size.
     *
     *  A page is drawn for the room it has, and that room is not always known
     *  when the drawing is asked for: the presenter console's overview builds
     *  its thumbnails before the stylesheet that lays the grid out has
     *  arrived, so the slide is still a fraction of its final size and the
     *  page came out as a stamp in the middle of it. It stayed that way until
     *  something asked for the page again — paging on, or reopening the view.
     *
     *  Only the slide is watched, never the canvas's own parent: the canvas is
     *  sized from what is measured here, so measuring a box that the canvas
     *  sizes would be a loop. The size the last drawing was made for is kept,
     *  so the answer the observer gives on its very first call — the size that
     *  was just used — draws nothing a second time. */
    function redrawWhenResized(canvas, space, redraw) {
        canvas.__cantaraRedraw = redraw;
        canvas.__cantaraDrawnFor = space;

        if (canvas.__cantaraResizeWatched) return;

        var slide = slideOf(canvas);
        if (!slide || typeof ResizeObserver === 'undefined') return;
        canvas.__cantaraResizeWatched = true;

        var pending = null;
        var observer = new ResizeObserver(function () {
            if (!canvas.isConnected) {
                observer.disconnect();
                canvas.__cantaraResizeWatched = false;
                if (pending) clearTimeout(pending);
                return;
            }
            var now = spaceFor(canvas);
            var was = canvas.__cantaraDrawnFor || { width: 0, height: 0 };
            // A pixel either way is not worth redrawing a page for; a slide
            // that has just been laid out differs by far more than that.
            if (Math.abs(now.width - was.width) < 2 && Math.abs(now.height - was.height) < 2) {
                return;
            }
            // Drawn once the size has come to rest. The overview's thumbnail
            // slider changes it continuously, and a page drawn for every step
            // of it would be a dozen renderings nobody sees.
            if (pending) clearTimeout(pending);
            pending = setTimeout(function () {
                pending = null;
                if (!canvas.isConnected) return;
                canvas.__cantaraDrawnFor = spaceFor(canvas);
                if (canvas.__cantaraRedraw) canvas.__cantaraRedraw();
            }, 120);
        });
        observer.observe(slide);
    }

    // ── The API ──────────────────────────────────────────────────────────────

    window.cantaraPdf = {
        isOpen: function (key) {
            return !!docs[key];
        },

        bitmapSize: bitmapSize,

        pageCount: function (key) {
            return docs[key] ? docs[key].numPages : 0;
        },

        /** Makes sure the document is here, however many ask at once.
         *
         *  With a `url`, it is read from there in pieces of `chunk` bytes:
         *  what the page being drawn needs first, and the rest of the file
         *  piece by piece while nothing else is wanted. The first page is up
         *  long before a large file has arrived, and nothing is copied
         *  through a script as text.
         *
         *  Where there is no address, or nothing answers at it, exactly one
         *  caller is told `{ wanted: true }` and hands the bytes over with
         *  `open` — or says with `abandon` that it cannot. The others wait. */
        acquire: async function (key, url, chunk, pdfjsUrl, workerUrl) {
            if (docs[key] && (!url || addresses[key] === url || !addresses[key])) {
                return { ok: true };
            }
            if (url) {
                try {
                    await openOnce(key, url, pdfjsUrl, workerUrl, function () {
                        return {
                            url: url,
                            rangeChunkSize: chunk,
                            // One long answer from the start of the file would
                            // compete with the pieces the page is waiting for.
                            disableStream: true,
                        };
                    });
                    return { ok: true };
                } catch (e) {
                    console.warn('cantaraPdf: ' + key + ' cannot be read from its address: ' + e);
                }
            }
            while (!docs[key]) {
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
            }
            return { ok: true };
        },

        /** Where the document is read from; `null` if it was handed over. */
        addressOf: function (key) {
            return addresses[key] || null;
        },

        /** Bytes for the next `open` of this document, as they are. */
        give: function (key, bytes) {
            given[key] = bytes;
        },

        abandon: function (key) {
            settleClaim(key);
        },

        /** Hands a document over, as base64 or — with `null` — as the bytes
         *  put down with `give`. Safe to call while another call for the same
         *  document is still running — the second one waits for the first
         *  rather than parsing it again. */
        open: async function (key, base64, pdfjsUrl, workerUrl) {
            try {
                if (!docs[key]) {
                    await openOnce(key, null, pdfjsUrl, workerUrl, function () {
                        return { data: base64 === null ? given[key] : bytesOf(base64) };
                    });
                }
                return { ok: true, pages: docs[key].numPages };
            } catch (e) {
                console.error('cantaraPdf.open: ' + e);
                return { ok: false, error: String(e && e.message ? e.message : e) };
            } finally {
                delete given[key];
                settleClaim(key);
            }
        },

        /** Draws a page onto a canvas that is on screen.
         *
         *  Returns `{ missing: true }` when the document is not here, which is
         *  the caller's signal to hand it over and ask again. */
        show: async function (canvasId, key, page, transition) {
            try {
                if (!docs[key]) return { missing: true };

                var canvas = document.getElementById(canvasId);
                if (!canvas) return { drawn: false };

                var space = spaceFor(canvas);
                var density = screenDensity();
                var drawn = await drawPage(key, page, space.width, space.height, density);
                if (!drawn) return { missing: true };

                // The canvas may have gone while the page was being drawn.
                var target = document.getElementById(canvasId);
                if (!target) return { drawn: false };
                present(target, drawn);

                // What was just drawn fits the slide as it is *now*. Should
                // the slide turn out to be a different size a moment later —
                // the overview's grid settling, a window being resized, the
                // thumbnail slider being moved — the page is drawn again for
                // the size it then has. Without a transition: it is the same
                // page, only sharper, and replaying the effect would look like
                // a slide change that did not happen.
                redrawWhenResized(target, space, function () {
                    window.cantaraPdf.show(canvasId, key, page, '');
                });

                // The canvas is not rebuilt between the pages of one document
                // — that is what keeps the page that is up there until the next
                // one has been drawn, so there is never an empty screen in
                // front of an audience. But a CSS animation only runs when the
                // element carrying it is created, so the effect the user chose
                // is started by hand here, at the moment the new page appears.
                // No effect chosen means nothing happens at all.
                if (transition) {
                    target.classList.remove(transition);
                    // Reading the layout is what makes the browser treat the
                    // class as newly added rather than never removed.
                    void target.offsetWidth;
                    target.classList.add(transition);
                }

                // The pages either side, drawn while this one is being looked
                // at, so moving to the next slide costs one `drawImage`.
                window.cantaraPdf.prefetch(key, [page + 1, page - 1], space.width, space.height, density);
                return { drawn: true };
            } catch (e) {
                if (e && e.name === 'RenderingCancelledException') return { drawn: false };
                console.error('cantaraPdf.show: ' + e);
                return { drawn: false, error: String(e && e.message ? e.message : e) };
            }
        },

        /** A page as a `data:` URL, drawn with nothing on screen.
         *
         *  This is what makes a page usable away from the presentation: the
         *  pptx export needs every slide as a picture whether or not it is
         *  being shown, and streaming will want the same. Nothing here touches
         *  the document being displayed, so it can be called at any time —
         *  including while the window is in the background, which is what the
         *  frame fallback above is for. */
        pageImage: async function (key, page, width) {
            try {
                if (!docs[key]) return { missing: true };
                var drawn = await drawPage(key, page, width, 0);
                if (!drawn) return { missing: true };
                return { data: drawn.canvas.toDataURL('image/png') };
            } catch (e) {
                console.error('cantaraPdf.pageImage: ' + e);
                return { error: String(e && e.message ? e.message : e) };
            }
        },

        /** Draws pages ahead of time. Deliberately not awaited by its caller:
         *  the page on screen is finished, and this is what the time until the
         *  next slide change is for. */
        prefetch: function (key, wanted, width, height, density) {
            var doc = docs[key];
            if (!doc || window.__cantaraPdfPrefetching) return;

            var todo = wanted.filter(function (page) {
                return page >= 1 && page <= doc.numPages
                    && !pages.has(pageKey(key, page, width, density));
            });
            if (todo.length === 0) return;

            window.__cantaraPdfPrefetching = true;
            (async function () {
                try {
                    for (var i = 0; i < todo.length; i++) {
                        await drawPage(key, todo[i], width, height, density);
                    }
                } catch (e) {
                    // Nothing depends on this having worked.
                } finally {
                    window.__cantaraPdfPrefetching = false;
                }
            })();
        },

        /** Turns a container of empty canvases into a scrolling document.
         *
         *  What a reader expects a document to be: one page under the next in a
         *  column, the way PDF.js's own viewer shows it. Only the pages near
         *  the viewport are drawn — a scanned score runs to hundreds — and they
         *  are drawn again at the right size when the pane is resized.
         *
         *  Deliberately driven by scroll and resize rather than by an
         *  `IntersectionObserver`, whose callbacks are not delivered to a
         *  window that is not being drawn. */
        setupScroll: async function (containerId, key) {
            try {
                var doc = docs[key];
                if (!doc) return { missing: true };

                var container = document.getElementById(containerId);
                if (!container) return { ok: false, error: 'the container is gone' };

                if (!window.__cantaraPdfScrolls) window.__cantaraPdfScrolls = {};
                var previous = window.__cantaraPdfScrolls[containerId];
                if (previous) {
                    try { container.removeEventListener('scroll', previous.onScroll); } catch (_) { }
                    try { previous.resizeObserver.disconnect(); } catch (_) { }
                }
                var view = { onScroll: null, resizeObserver: null, drawing: new Set() };
                window.__cantaraPdfScrolls[containerId] = view;

                var canvases = Array.prototype.slice.call(
                    container.querySelectorAll('canvas[data-page]')
                );

                // A canvas remembers the width it was drawn at so it is not
                // drawn again for nothing. That mark belongs to the document it
                // came from: showing a different one means drawing every page
                // afresh, however wide the column is.
                if (container.dataset.doc !== key) {
                    container.dataset.doc = key;
                    canvases.forEach(function (canvas) { delete canvas.dataset.drawnAt; });
                }

                function columnWidth() {
                    var style = getComputedStyle(container);
                    return Math.max(1, Math.floor(
                        container.clientWidth
                        - (parseFloat(style.paddingLeft) || 0)
                        - (parseFloat(style.paddingRight) || 0)
                    ));
                }

                // Every page gets its place before anything is drawn, so the
                // column has its full height at once and the scrollbar does not
                // jump as the pages arrive. The first page's shape stands in for
                // all of them — a document's pages are almost always the same
                // size, and asking two hundred times would hold the view up for
                // a layout that each page corrects as it is drawn.
                var first = await doc.getPage(1);
                var shape = first.getViewport({ scale: 1 });
                canvases.forEach(function (canvas) {
                    canvas.style.width = '100%';
                    if (!canvas.dataset.drawnAt) {
                        canvas.style.aspectRatio = shape.width + ' / ' + shape.height;
                    }
                });

                /** Frees a page that has scrolled away.
                 *
                 *  Drawing at the screen's density multiplies every bitmap by
                 *  that density squared, and a canvas that stays in the document
                 *  keeps its bitmap forever — the page cache above cannot evict
                 *  it. A single pixel in its place releases the backing store.
                 *  `drawnAt` goes too, so the page is drawn again when it comes
                 *  back, from the cache when that still has it. The CSS size is
                 *  left as it is, so the column does not jump. */
                function releaseCanvas(canvas) {
                    delete canvas.dataset.drawnAt;
                    if (canvas.width <= 1 && canvas.height <= 1) return;
                    canvas.width = 1;
                    canvas.height = 1;
                }

                function nearViewport(canvas, box) {
                    var page = canvas.getBoundingClientRect();
                    var margin = box.height;
                    return page.bottom >= box.top - margin && page.top <= box.bottom + margin;
                }

                function paintScroll(canvas, drawn, width) {
                    canvas.width = drawn.canvas.width;
                    canvas.height = drawn.canvas.height;
                    canvas.style.width = '100%';
                    canvas.style.height = 'auto';
                    canvas.style.aspectRatio = drawn.width + ' / ' + drawn.height;
                    canvas.getContext('2d').drawImage(drawn.canvas, 0, 0);
                    canvas.dataset.drawnAt = String(width);
                }

                function drawInto(canvas) {
                    var page = parseInt(canvas.dataset.page, 10);
                    var width = columnWidth();
                    if (canvas.dataset.drawnAt === String(width)) return;
                    if (view.drawing.has(page)) return;

                    var density = screenDensity();
                    var target = pageKey(key, page, width, density);
                    // A page already drawn is copied across now, rather than
                    // after a turn of the event loop, so scrolling back onto it
                    // does not flash an empty canvas.
                    var cached = pages.get(target);
                    if (cached) {
                        remember(target, cached);
                        paintScroll(canvas, cached, width);
                        return;
                    }

                    view.drawing.add(page);
                    var skipped = false;
                    drawPage(key, page, width, 0, density).then(function (drawn) {
                        if (!drawn || !canvas.isConnected) return;
                        // Left the viewport, or the column changed width, while
                        // this page was being drawn. Don't keep a bitmap nobody
                        // is looking at, and don't mark a stale width as done.
                        if (columnWidth() !== width || !nearViewport(canvas, container.getBoundingClientRect())) {
                            releaseCanvas(canvas);
                            skipped = true;
                            return;
                        }
                        paintScroll(canvas, drawn, width);
                    }).catch(function (e) {
                        if (!e || e.name !== 'RenderingCancelledException') {
                            console.error('cantaraPdf.setupScroll: page ' + page + ': ' + e);
                        }
                    }).finally(function () {
                        view.drawing.delete(page);
                        // Only try again if the page is back in view. Retrying
                        // an offscreen page would draw it just to throw the
                        // bitmap away.
                        if (skipped && canvas.isConnected
                            && nearViewport(canvas, container.getBoundingClientRect())) {
                            drawInto(canvas);
                        }
                    });
                }

                function drawVisible() {
                    var box = container.getBoundingClientRect();
                    canvases.forEach(function (canvas) {
                        if (nearViewport(canvas, box)) {
                            drawInto(canvas);
                        } else if (!view.drawing.has(parseInt(canvas.dataset.page, 10))) {
                            releaseCanvas(canvas);
                        }
                    });
                }

                drawVisible();

                var scrollTimer = null;
                view.onScroll = function () {
                    if (scrollTimer) return;
                    scrollTimer = setTimeout(function () {
                        scrollTimer = null;
                        drawVisible();
                    }, 80);
                };
                container.addEventListener('scroll', view.onScroll, { passive: true });

                // Watched on the column itself rather than on the window: the
                // pane is one of three that share the width and can change
                // without the window doing so.
                var resizeTimer = null;
                view.resizeObserver = new ResizeObserver(function () {
                    if (resizeTimer) clearTimeout(resizeTimer);
                    resizeTimer = setTimeout(function () {
                        var width = String(columnWidth());
                        canvases.forEach(function (canvas) {
                            if (canvas.dataset.drawnAt !== width) delete canvas.dataset.drawnAt;
                        });
                        drawVisible();
                    }, 150);
                });
                view.resizeObserver.observe(container);

                return { ok: true, pages: doc.numPages };
            } catch (e) {
                console.error('cantaraPdf.setupScroll: ' + e);
                return { ok: false, error: String(e && e.message ? e.message : e) };
            }
        },
    };
})();
