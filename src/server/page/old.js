// Only read where the page can't be shown, as it has modules: says what to do
// about it.

document.addEventListener("DOMContentLoaded", function () {
  var what = "Android System WebView (or Chrome) in the Play Store";
  document.getElementById("app").textContent = "Aniko can't show its page here. Update " + what + ".";
});
