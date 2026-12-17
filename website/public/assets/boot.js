// Runs before the page paints: picks the color scheme (saved choice, else the system's) and sends
// first-time visitors whose browser prefers German from the English start page to the German one.
(function () {
  var root = document.documentElement;
  var saved = null;
  try { saved = localStorage.getItem("kritzl-theme"); } catch (e) {}
  var dark = saved ? saved === "dark" : window.matchMedia && matchMedia("(prefers-color-scheme: dark)").matches;
  root.setAttribute("data-theme", dark ? "dark" : "light");

  var target = document.querySelector('meta[name="kritzl-lang-redirect"]');
  if (target) {
    try {
      var chosen = localStorage.getItem("kritzl-lang");
      var first = (navigator.languages && navigator.languages[0]) || navigator.language || "";
      if (!chosen && /^de\b/i.test(first)) location.replace(target.content);
    } catch (e) {}
  }
})();
