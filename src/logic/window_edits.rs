//! Keeping one window from holding up all the others.
//!
//! Every window is part of one `VirtualDom` (see
//! [`crate::components::window_host`]), and Dioxus renders nothing for any of
//! them until each has confirmed what it was last sent. The page confirms in
//! `requestAnimationFrame` — which a web view does not call while its window
//! cannot be seen. So a main window that is minimised, or that a window
//! manager hides behind the fullscreen projection, stopped the presentation,
//! the console and itself, until somebody brought it back.
//!
//! [`HEAD`] gives the page a second way to confirm. Every window Cantara opens
//! has to be given it.

/// For `with_custom_head`.
///
/// Dioxus makes its interpreter in a module, which runs before
/// `DOMContentLoaded`, and connects to the program on `load`, after it. In
/// between is where the method can be replaced.
///
/// A window that is seen still draws with the next frame; the timer is for one
/// that is not. Timers of a hidden page are held back to one a second, a
/// message to itself is not.
pub const HEAD: &str = r#"<script>
document.addEventListener("DOMContentLoaded", function () {
    var interpreter = window.interpreter;
    if (!interpreter || typeof interpreter.rafEdits !== "function"
        || typeof interpreter.enqueueBytes !== "function") return;
    var original = interpreter.rafEdits;
    interpreter.rafEdits = function (bytes) {
        if (this.headless) return original.call(this, bytes);
        this.enqueueBytes(bytes);
        var self = this, finished = false, frame = 0, timer = 0;
        function finish() {
            if (finished) return;
            finished = true;
            cancelAnimationFrame(frame);
            clearTimeout(timer);
            document.removeEventListener("visibilitychange", hidden);
            self.flushQueuedBytes();
            self.markEditsFinished();
        }
        function hidden() {
            if (!document.hidden) return;
            var channel = new MessageChannel();
            channel.port1.onmessage = function () { channel.port1.close(); finish(); };
            channel.port2.postMessage(0);
        }
        frame = requestAnimationFrame(finish);
        timer = setTimeout(finish, 100);
        document.addEventListener("visibilitychange", hidden);
        hidden();
    };
});
</script>"#;

/// Asks the page of this window something, and asks again until it answers.
///
/// The first thing a window is asked can come before its page can take it, and
/// is then lost without an error: whoever waits for the answer waits for ever.
/// It happened to one new window in about twenty on a busy machine. As `script`
/// may run more than once, it should only look and not change anything.
pub async fn ask(script: &str) -> serde_json::Value {
    loop {
        let answer = tokio::time::timeout(ANSWERED_BY, dioxus::document::eval(script)).await;
        if let Ok(Ok(answer)) = answer {
            return answer;
        }
        // An error comes at once, and would be asked for without a pause.
        crate::logic::timer::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Much longer than a page takes, even one that is still loading.
const ANSWERED_BY: std::time::Duration = std::time::Duration::from_secs(2);
