// Only read by browsers too old for the page, which has modules: says what to
// do about it.

document.addEventListener("DOMContentLoaded", function () {
  var isApp = Boolean(window.SabikoApp);
  var what = isApp ? "Android System WebView (or Chrome) in the Play Store" : "it, or use another one";
  document.getElementById("app").textContent = "This browser is too old for Aniko. Update " + what + ".";
});
