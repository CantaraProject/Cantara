// Opens the presenter console or the team view in the browser again when its
// connection ends. `{path}` is where it is.
//
// The page is drawn over a socket, and without one its buttons do nothing.
// The socket ends when a phone sleeps or loses the wi-fi, when the page is
// switched off, and when its password changes. Loading the page again is right
// for all of them: it shows the page, or asks for the password.

function cantaraReopen() {
  const notice = document.getElementById("console-lost");
  if (notice) notice.hidden = false;
  const attempt = async () => {
    try {
      const answer = await fetch("{path}", { cache: "no-store" });
      // Not found is a console that is switched off, and its page is worth
      // showing in place of one that no longer does anything.
      if (answer.ok || (notice && answer.status === 404)) {
        window.location.reload();
        return;
      }
    } catch (error) {
      // Not reachable yet.
    }
    setTimeout(attempt, 2000);
  };
  setTimeout(attempt, 500);
}

// The socket is made by the glue of dioxus-liveview, which keeps it to itself
// and does nothing when it closes.
window.WebSocket = class extends window.WebSocket {
  constructor(...of) {
    super(...of);
    // Not when the page itself is being left.
    let leaving = false;
    window.addEventListener("pagehide", () => (leaving = true));
    this.addEventListener("close", () => {
      if (!leaving) cantaraReopen();
    });
  }
};
