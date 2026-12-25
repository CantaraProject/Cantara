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
            sung.forEach(function (word) { word.classList.add('team-sung'); });
            frame(sung);
        });
        observer.observe(stage, { childList: true, subtree: true });
    }

    // In parts of the drawing's own box, so that it stays right when the
    // drawing grows or shrinks with the page.
    function frame(words) {
        var sheet = words.length && words[0].closest('.abc-notation-container');
        if (!sheet) return;
        var around = sheet.getBoundingClientRect();
        var boxes = words.map(function (word) { return word.getBoundingClientRect(); })
            .filter(function (box) { return box.width > 0; });
        if (!boxes.length || !around.width || !around.height) return;
        function outermost(which, side) {
            return which.apply(null, boxes.map(function (box) { return box[side]; }));
        }
        var left = Math.max(outermost(Math.min, 'left') - 6, around.left);
        var right = Math.min(outermost(Math.max, 'right') + 6, around.right);
        var top = outermost(Math.min, 'top');
        var bottom = Math.min(outermost(Math.max, 'bottom'), around.bottom);
        var box = document.createElement('div');
        box.className = 'team-sung-frame';
        box.style.left = (left - around.left) / around.width * 100 + '%';
        box.style.top = (top - around.top) / around.height * 100 + '%';
        box.style.width = (right - left) / around.width * 100 + '%';
        box.style.height = (bottom - top) / around.height * 100 + '%';
        sheet.appendChild(box);
    }

    function reveal() {
        if (!follow || moved || Date.now() > until) return;
        var target = stage.querySelector('[data-current="true"], .team-sung');
        if (!target) return;
        var room = stage.getBoundingClientRect();
        var box = target.getBoundingClientRect();
        // Words have their staff above them, which has to be seen as well.
        var above = target.classList.contains('team-sung') ? room.height / 3 : 16;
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
