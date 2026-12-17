// kritzl.org: theme switch, mobile menu, language choice, download page, guide contents, issue redirect.
(function () {
  "use strict";
  var root = document.documentElement;
  var store = {
    get: function (k) { try { return localStorage.getItem(k); } catch (e) { return null; } },
    set: function (k, v) { try { localStorage.setItem(k, v); } catch (e) {} }
  };

  // ----- Color scheme -----
  var themeBtn = document.querySelector(".theme-btn");
  if (themeBtn) {
    themeBtn.addEventListener("click", function () {
      var next = root.getAttribute("data-theme") === "dark" ? "light" : "dark";
      root.setAttribute("data-theme", next);
      store.set("kritzl-theme", next);
    });
  }
  if (window.matchMedia) {
    var mq = matchMedia("(prefers-color-scheme: dark)");
    var follow = function (e) { if (!store.get("kritzl-theme")) root.setAttribute("data-theme", e.matches ? "dark" : "light"); };
    if (mq.addEventListener) mq.addEventListener("change", follow);
  }

  // ----- Mobile menu -----
  var menuBtn = document.querySelector(".menu-btn");
  var nav = document.getElementById("nav");
  if (menuBtn && nav) {
    menuBtn.addEventListener("click", function () {
      var open = nav.classList.toggle("open");
      menuBtn.setAttribute("aria-expanded", open ? "true" : "false");
    });
    document.addEventListener("click", function (e) {
      if (nav.classList.contains("open") && !nav.contains(e.target) && !menuBtn.contains(e.target)) {
        nav.classList.remove("open");
        menuBtn.setAttribute("aria-expanded", "false");
      }
    });
  }

  // ----- Language: remember an explicit choice, so the start page no longer redirects -----
  document.querySelectorAll("a[data-lang]").forEach(function (a) {
    a.addEventListener("click", function () { store.set("kritzl-lang", a.getAttribute("data-lang")); });
  });

  // ----- Download page -----
  var dlMain = document.getElementById("dl-main");
  if (dlMain) setupDownloads(dlMain);

  function detectOS() {
    var ua = navigator.userAgent || "";
    var platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
    if (/Android/i.test(ua)) return "android";
    if (/iPhone|iPad|iPod/.test(ua) || (/Mac/.test(platform) && navigator.maxTouchPoints > 1)) return "apple";
    if (/Win/i.test(platform) || /Windows/.test(ua)) return "windows";
    if (/Mac/i.test(platform)) return "apple";
    if (/CrOS/.test(ua)) return "other";
    if (/Linux|X11/i.test(platform + " " + ua)) return "linux";
    return "other";
  }

  function megabytes(bytes) {
    var mb = bytes / 1048576;
    return (mb >= 10 ? Math.round(mb) : mb.toFixed(1)) + " MB";
  }

  function setupDownloads(btn) {
    var os = detectOS();
    var card = document.querySelector('.dl-card[data-os="' + os + '"]');
    var label = btn.querySelector(".label");
    var text = btn.getAttribute("data-" + os);
    if (label && text) label.textContent = text;

    var note = document.getElementById("dl-note-" + os);
    if (note) note.hidden = false;

    if (card) {
      card.classList.add("detected");
      // Show the matching platform first.
      card.parentNode.insertBefore(card, card.parentNode.firstElementChild);
      var main = card.querySelector(".dl-option.main");
      if (main) {
        btn.href = main.href;
        btn.setAttribute("data-asset", main.getAttribute("data-asset"));
      }
    } else {
      btn.href = "#all";
    }

    var api = document.body.getAttribute("data-api");
    var versionEl = document.getElementById("dl-version");
    if (!api || !window.fetch) return;
    fetch(api, { headers: { Accept: "application/vnd.github+json" } })
      .then(function (r) { if (!r.ok) throw new Error(r.status); return r.json(); })
      .then(function (rel) {
        var sizes = {};
        (rel.assets || []).forEach(function (a) { sizes[a.name] = a.size; });
        document.querySelectorAll("[data-asset]").forEach(function (a) {
          var name = a.getAttribute("data-asset");
          if (!(name in sizes)) {
            // Not part of this release: lead to the release page instead of a dead download link.
            a.href = rel.html_url;
            return;
          }
          var s = a.querySelector(".size");
          if (s) s.textContent = megabytes(sizes[name]);
        });
        if (versionEl && rel.tag_name) {
          var date = rel.published_at ? new Date(rel.published_at).toLocaleDateString(root.lang, { year: "numeric", month: "long", day: "numeric" }) : "";
          var tpl = versionEl.getAttribute("data-tpl") || "{v} · {d}";
          versionEl.innerHTML = "";
          var link = document.createElement("a");
          link.href = rel.html_url;
          link.textContent = tpl.replace("{v}", rel.tag_name).replace("{d}", date);
          versionEl.appendChild(link);
        }
      })
      .catch(function () { /* Offline or rate limited: the plain links still work. */ });
  }

  // ----- Guide: highlight the chapter being read -----
  var toc = document.querySelector(".toc");
  if (toc && "IntersectionObserver" in window) {
    var links = {};
    toc.querySelectorAll('a[href^="#"]').forEach(function (a) { links[a.getAttribute("href").slice(1)] = a; });
    var current = null;
    var io = new IntersectionObserver(function (entries) {
      entries.forEach(function (e) {
        if (e.isIntersecting && links[e.target.id]) {
          if (current) current.classList.remove("active");
          current = links[e.target.id];
          current.classList.add("active");
        }
      });
    }, { rootMargin: "-80px 0px -70% 0px" });
    document.querySelectorAll(".doc > section[id]").forEach(function (s) { io.observe(s); });
  }
  document.querySelectorAll(".toc-mobile a").forEach(function (a) {
    a.addEventListener("click", function () { a.closest("details").open = false; });
  });

  // ----- Report a problem: open GitHub after a short moment, unless the visitor stays -----
  var redirect = document.querySelector('meta[name="kritzl-redirect"]');
  var countdown = document.getElementById("countdown");
  if (redirect && countdown) {
    var url = redirect.content;
    var seconds = 6;
    var bar = document.querySelector(".progress");
    var stay = document.getElementById("stay");
    var tpl = countdown.getAttribute("data-tpl");
    var tick = function () { countdown.textContent = tpl.replace("{s}", seconds); };
    tick();
    if (bar) { bar.style.setProperty("--wait", seconds + "s"); bar.classList.add("run"); }
    var timer = setInterval(function () {
      seconds -= 1;
      if (seconds <= 0) { clearInterval(timer); location.href = url; return; }
      tick();
    }, 1000);
    if (stay) {
      stay.hidden = false;
      stay.addEventListener("click", function () {
        clearInterval(timer);
        countdown.textContent = countdown.getAttribute("data-stopped");
        if (bar) bar.classList.remove("run");
        stay.hidden = true;
      });
    }
  }
})();
