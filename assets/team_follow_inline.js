// Shows in the team view where the presentation is: marks the words of the
// verse under the notes, and brings the marked verse into view.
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
        stage.querySelectorAll('.team-sung').forEach(function (word) {
            word.classList.remove('team-sung');
        });
        lines.forEach(function (line) {
            stage.querySelectorAll('.abcjs-lyric.abcjs-l' + line.system).forEach(function (words) {
                for (var row = line.from; row < line.to; row += 1) {
                    if (words.children[row]) words.children[row].classList.add('team-sung');
                }
            });
        });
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
    observer.observe(stage, { childList: true, subtree: true });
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
