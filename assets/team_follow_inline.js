// Shows in the team view where the presentation is: draws a frame around the
// words of the verse under the notes, and brings the marked verse into view.
//
// The rest of the marking is in the markup (`data-current`). The words under
// the notes are drawn by abcjs, some time after this was called and again
// whenever the size changes, so this stays and looks after them.
//
// The Rust side substitutes the __PLACEHOLDER__ tokens before evaluating this.
(function () {
    if (window.__teamFollow) window.__teamFollow.stop();

    // Which lines of words belong to the verse: {system, from, to} each.
    var lines = __LINES__;
    var follow = __FOLLOW__;
    var stage = document.querySelector('.team-stage');
    if (!stage) return;

    // How long the page may still be growing after it was asked to follow.
    // Later than that, a drawing is no reason to take the page from somebody
    // who has scrolled.
    var until = Date.now() + 3000;
    var moved = false;

    function mark() {
        // What is changed here is no reason to look again.
        observer.disconnect();
        stage.querySelectorAll('.team-sung').forEach(function (word) {
            word.classList.remove('team-sung');
        });
        stage.querySelectorAll('.team-sung-frame').forEach(function (old) { old.remove(); });
        lines.forEach(function (line) {
            var sung = [];
            stage.querySelectorAll('.abcjs-lyric.abcjs-l' + line.system).forEach(function (words) {
                for (var row = line.from; row < line.to; row += 1) {
                    if (words.children[row]) sung.push(words.children[row]);
                }
            });
            // Larger notes may take a line on to the next system. One frame
            // around both would hold the other verses as well.
            var systems = new Map();
            sung.forEach(function (word) {
                word.classList.add('team-sung');
                var system = word.closest('.abcjs-staff-wrapper');
                systems.set(system, (systems.get(system) || []).concat([word]));
            });
            systems.forEach(frame);
        });
        observer.observe(stage, { childList: true, subtree: true });
    }

    // In parts of the drawing's own box, so that it stays right when the
    // drawing grows or shrinks with the page. From where the letters are in
    // the drawing: asked for the place of one line on the page, WebKit answers
    // with that of all verses.
    function frame(words) {
        var svg = words.length && words[0].ownerSVGElement;
        var sheet = svg && svg.closest('.abc-system, .abc-notation-container');
        var view = svg && svg.viewBox.baseVal;
        if (!sheet || !view || !view.width || !view.height) return;
        var left = Infinity, top = Infinity, right = -Infinity, bottom = -Infinity;
        words.forEach(function (word) {
            var letters = word.getNumberOfChars();
            if (!letters || !word.textContent.trim()) return;
            // See `engraveAbc`, which stretches a system a little.
            var system = word.closest('.abcjs-staff-wrapper');
            var stretch = /scale\(([\d.]+)/.exec(system && system.getAttribute('transform') || '');
            stretch = stretch ? parseFloat(stretch[1]) : 1;
            [word.getExtentOfChar(0), word.getExtentOfChar(letters - 1)].forEach(function (at) {
                left = Math.min(left, at.x * stretch);
                right = Math.max(right, (at.x + at.width) * stretch);
                top = Math.min(top, at.y);
                bottom = Math.max(bottom, at.y + at.height);
            });
        });
        if (right <= left) return;
        left = Math.max(left - 5, 0);
        right = Math.min(right + 5, view.width);
        bottom = Math.min(bottom, view.y + view.height);
        var box = document.createElement('div');
        box.className = 'team-sung-frame';
        box.style.left = left / view.width * 100 + '%';
        box.style.top = (top - view.y) / view.height * 100 + '%';
        box.style.width = (right - left) / view.width * 100 + '%';
        box.style.height = (bottom - top) / view.height * 100 + '%';
        sheet.appendChild(box);
    }

    function reveal() {
        if (!follow || moved || Date.now() > until) return;
        var target = stage.querySelector('[data-current="true"], .team-sung-frame');
        if (!target) return;
        var room = stage.getBoundingClientRect();
        var box = target.getBoundingClientRect();
        // Words have their staff above them, which has to be seen as well.
        var above = target.classList.contains('team-sung-frame') ? room.height / 3 : 16;
        // In the middle where it fits, from its beginning where it does not.
        above = Math.max(above, (room.height - box.height) / 3);
        var still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        stage.scrollTo({
            top: stage.scrollTop + box.top - room.top - above,
            behavior: still ? 'auto' : 'smooth',
        });
    }

    function byHand() { moved = true; }

    var observer = new MutationObserver(function () { mark(); reveal(); });
    stage.addEventListener('wheel', byHand, { passive: true });
    stage.addEventListener('touchmove', byHand, { passive: true });

    window.__teamFollow = {
        stop: function () {
            observer.disconnect();
            stage.removeEventListener('wheel', byHand);
            stage.removeEventListener('touchmove', byHand);
        },
    };

    mark();
    reveal();
})();
