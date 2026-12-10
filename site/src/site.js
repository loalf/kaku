// The kaku website: theme switch, copy buttons, the film, menus, install tabs,
// gallery filters, "On this page" highlighting and search (⌘K).
(() => {
  const html = document.documentElement;
  const root = html.dataset.root || "";
  const $ = (s, el = document) => el.querySelector(s);
  const $$ = (s, el = document) => [...el.querySelectorAll(s)];

  // ---- Theme: the system's, until the switch is used; then remembered.
  const isDark = () => (html.dataset.theme ? html.dataset.theme === "dark"
    : matchMedia("(prefers-color-scheme: dark)").matches);
  $$(".theme-toggle").forEach((b) => b.addEventListener("click", () => {
    const next = isDark() ? "light" : "dark";
    html.dataset.theme = next;
    try { localStorage.setItem("kaku-theme", next); } catch (e) { /* private mode */ }
  }));

  // ---- Copy: code windows, and buttons with data-copy.
  document.addEventListener("click", async (e) => {
    const b = e.target.closest("[data-copy], .window .copy");
    if (!b) return;
    const text = b.dataset.copy ?? b.closest(".window").querySelector("code").innerText.replace(/\n$/, "");
    try { await navigator.clipboard.writeText(text); } catch (err) { return; }
    b.classList.add("done");
    if (b.classList.contains("copy")) b.textContent = "Copied";
    clearTimeout(b._t);
    b._t = setTimeout(() => {
      b.classList.remove("done");
      if (b.classList.contains("copy")) b.textContent = "Copy";
    }, 1600);
  });

  // ---- The film: its poster is the play button, then the browser's controls.
  const film = $(".film-frame video");
  if (film) {
    const play = $(".film-play");
    film.controls = false;
    play.hidden = false;
    const started = () => { play.hidden = true; film.controls = true; };
    play.addEventListener("click", () => { started(); film.focus(); film.play().catch(() => {}); });
    film.addEventListener("play", started);
  }

  // ---- The nav's menu (small screens).
  const menuBtn = $(".menu-btn");
  const menu = $("#menu");
  if (menuBtn && menu) {
    menuBtn.addEventListener("click", () => {
      const open = menu.hidden;
      menu.hidden = !open;
      menuBtn.setAttribute("aria-expanded", String(open));
    });
  }

  // ---- The docs sidebar as a drawer (small screens).
  const sideBtn = $(".docs-menu");
  const setSide = (open) => {
    document.body.classList.toggle("sidebar-open", open);
    if (sideBtn) sideBtn.setAttribute("aria-expanded", String(open));
    const scrim = $(".scrim");
    if (scrim) scrim.hidden = !open;
    if (open) $(".sidebar a[aria-current]")?.scrollIntoView({ block: "center" });
  };
  sideBtn?.addEventListener("click", () => setSide(!document.body.classList.contains("sidebar-open")));
  $(".scrim")?.addEventListener("click", () => setSide(false));
  document.addEventListener("keydown", (e) => { if (e.key === "Escape") setSide(false); });

  // ---- Install tabs.
  $$("[data-tabs]").forEach((box) => {
    const tabs = $$("[role=tab]", box);
    const pick = (tab) => {
      tabs.forEach((t) => {
        const on = t === tab;
        t.setAttribute("aria-selected", String(on));
        t.tabIndex = on ? 0 : -1;
        document.getElementById(t.getAttribute("aria-controls")).hidden = !on;
      });
    };
    tabs.forEach((t, i) => {
      t.addEventListener("click", () => pick(t));
      t.addEventListener("keydown", (e) => {
        const d = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
        if (!d) return;
        const next = tabs[(i + d + tabs.length) % tabs.length];
        pick(next);
        next.focus();
      });
    });
  });

  // ---- Gallery filters.
  const gallery = $("[data-gallery]");
  if (gallery) {
    const chips = $$(".chip");
    chips.forEach((c) => c.addEventListener("click", () => {
      chips.forEach((x) => x.setAttribute("aria-pressed", String(x === c)));
      $$(".example", gallery).forEach((card) => {
        card.hidden = !!c.dataset.filter && card.dataset.tag !== c.dataset.filter;
      });
    }));
  }

  // ---- "On this page": the section being read.
  const tocLinks = $$(".toc li a");
  if (tocLinks.length) {
    const heads = tocLinks.map((a) => document.getElementById(decodeURIComponent(a.hash.slice(1)))).filter(Boolean);
    let ticking = false;
    const update = () => {
      ticking = false;
      const line = 120;
      let current = heads[0];
      for (const h of heads) {
        if (h.getBoundingClientRect().top <= line) current = h;
        else break;
      }
      if (window.innerHeight + window.scrollY >= document.body.scrollHeight - 4) current = heads[heads.length - 1];
      tocLinks.forEach((a) => a.classList.toggle("on", a.hash === "#" + current.id));
    };
    addEventListener("scroll", () => { if (!ticking) { ticking = true; requestAnimationFrame(update); } }, { passive: true });
    update();
  }

  // ---- Search: a small index of the docs' sections, fetched on first use.
  const dlg = $("#search");
  if (!dlg) return;
  const input = $("input", dlg);
  const list = $(".search-results", dlg);
  let index = null;
  let results = [];
  let sel = 0;

  const escHtml = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
  const escRe = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const mark = (text, words) => {
    let out = escHtml(text);
    for (const w of words) out = out.replace(new RegExp(`(${escRe(escHtml(w))})`, "gi"), "<mark>$1</mark>");
    return out;
  };
  const snippet = (text, words) => {
    const low = text.toLowerCase();
    const at = Math.min(...words.map((w) => { const i = low.indexOf(w); return i < 0 ? Infinity : i; }));
    if (!isFinite(at) || at < 60) return text.slice(0, 180);
    const start = text.lastIndexOf(" ", at - 50);
    return "… " + text.slice(start + 1, start + 181);
  };

  const search = (q) => {
    const words = q.toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length || !index) return [];
    const scored = [];
    for (const e of index) {
      const s = e.s.toLowerCase(), p = e.p.toLowerCase(), x = e.x.toLowerCase();
      let score = 0, ok = true;
      for (const w of words) {
        const hit = (s.includes(w) ? 10 : 0) + (p.includes(w) ? 4 : 0) + (x.includes(w) ? 1 : 0);
        if (!hit) { ok = false; break; }
        score += hit;
        if (s.startsWith(w) || p.startsWith(w)) score += 3;
      }
      if (ok) scored.push([score, e]);
    }
    scored.sort((a, b) => b[0] - a[0]);
    return scored.slice(0, 12).map(([, e]) => e);
  };

  const render = () => {
    const words = input.value.toLowerCase().split(/\s+/).filter(Boolean);
    results = search(input.value);
    sel = 0;
    if (!input.value.trim()) { list.innerHTML = ""; return; }
    if (!results.length) { list.innerHTML = `<li class="none">Nothing found for “${escHtml(input.value)}”.</li>`; return; }
    list.innerHTML = results.map((e, i) => `<li><a href="${root}${e.u}" role="option" aria-selected="${i === 0}">
      <div class="where">${escHtml(e.p)}${e.s ? " ›" : ""}</div>
      <div class="what">${mark(e.s || e.p, words)}</div>
      <div class="snip">${mark(snippet(e.x, words), words)}</div></a></li>`).join("");
  };

  const select = (i) => {
    const links = $$("a", list);
    if (!links.length) return;
    sel = (i + links.length) % links.length;
    links.forEach((a, j) => a.setAttribute("aria-selected", String(j === sel)));
    links[sel].scrollIntoView({ block: "nearest" });
  };

  const open = async () => {
    if (menu && !menu.hidden) { menu.hidden = true; menuBtn.setAttribute("aria-expanded", "false"); }
    if (!dlg.open) dlg.showModal();
    input.select();
    if (!index) {
      try { index = await (await fetch(root + "search.json")).json(); } catch (e) { index = []; }
      render();
    }
  };

  $$("[data-search]").forEach((b) => b.addEventListener("click", open));
  document.addEventListener("keydown", (e) => {
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement?.tagName) || document.activeElement?.isContentEditable;
    if ((e.key === "k" && (e.metaKey || e.ctrlKey)) || (e.key === "/" && !typing)) {
      e.preventDefault();
      open();
    }
  });
  input.addEventListener("input", render);
  input.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") { e.preventDefault(); select(sel + 1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); select(sel - 1); }
    else if (e.key === "Enter") {
      const a = $$("a", list)[sel];
      if (a) { e.preventDefault(); dlg.close(); location.href = a.href; }
    }
  });
  list.addEventListener("click", (e) => { if (e.target.closest("a")) dlg.close(); });
  dlg.addEventListener("click", (e) => { if (e.target === dlg) dlg.close(); });
  $(".search-box kbd", dlg)?.addEventListener("click", () => dlg.close());
})();
