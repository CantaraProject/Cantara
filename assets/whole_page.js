// Not yet. Until this has run, the page does not even say so.
window.cantaraIsWhole = false;
(function check() {
  setTimeout(function () {
    if (window.cantaraIsWhole) return;
    fetch(location.href, { cache: "no-store" })
      .then(function (answer) { return answer.text(); })
      .then(function () {
        setTimeout(function () { window.cantaraIsWhole || location.reload(); }, 1000);
      })
      .catch(check);
  }, 3000);
})();
