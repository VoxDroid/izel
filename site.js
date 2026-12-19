/* Shared interactions: copy buttons, home syntax workbench tabs, example filtering */
document.addEventListener("DOMContentLoaded", () => {
  // 1. Copy buttons (code blocks + hero CLI command)
  document.querySelectorAll("[data-copy]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const explicit = btn.getAttribute("data-copy-text");
      let text = explicit;
      if (!text) {
        const block = btn.closest(".code-block");
        const code = block ? block.querySelector("pre code") : null;
        text = code ? code.textContent : "";
      }
      if (!text) return;
      navigator.clipboard.writeText(text).then(() => {
        const prev = btn.textContent;
        btn.textContent = "Copied";
        setTimeout(() => { btn.textContent = prev; }, 1400);
      });
    });
  });

  // 2. Home interactive code workbench tabs
  const wbTabs = document.querySelectorAll(".wb-tab");
  if (wbTabs.length) {
    const codeEl = document.getElementById("wb-code");
    const traceEl = document.getElementById("wb-trace");
    const noteEl = document.getElementById("wb-note");
    const openLink = document.getElementById("wb-open");
    const dataEl = document.getElementById("wb-data");
    const samples = dataEl ? JSON.parse(dataEl.textContent) : {};

    const activate = (key) => {
      const item = samples[key];
      if (!item) return;
      wbTabs.forEach((t) => t.classList.toggle("active", t.dataset.tab === key));
      codeEl.textContent = item.code;
      traceEl.textContent = item.trace;
      noteEl.textContent = item.note;
      openLink.href = `playground/?preset=${encodeURIComponent(item.preset)}`;
    };

    wbTabs.forEach((t) => t.addEventListener("click", () => activate(t.dataset.tab)));
    activate("witness");
  }

  // 3. Examples search & category filtering
  const searchInput = document.getElementById("ex-search");
  const chips = document.querySelectorAll(".chip");
  const rows = document.querySelectorAll(".example-row");
  const countEl = document.getElementById("ex-count");
  if (searchInput && rows.length) {
    let activeCat = "all";
    const applyFilter = () => {
      const q = searchInput.value.trim().toLowerCase();
      let shown = 0;
      rows.forEach((row) => {
        const cat = row.dataset.cat || "";
        const hay = row.dataset.search || "";
        const ok = (activeCat === "all" || cat === activeCat) && (!q || hay.includes(q));
        row.style.display = ok ? "" : "none";
        if (ok) shown += 1;
      });
      if (countEl) countEl.textContent = `${shown} of ${rows.length} programs`;
    };
    searchInput.addEventListener("input", applyFilter);
    chips.forEach((c) => {
      c.addEventListener("click", () => {
        activeCat = c.dataset.cat;
        chips.forEach((x) => x.classList.toggle("active", x === c));
        applyFilter();
      });
    });
  }

  // 4. Book & Spec TOC active-section scroll-spy highlighting
  const tocLinks = Array.from(document.querySelectorAll(".toc-list a[href^='#']"));
  if (tocLinks.length) {
    const sections = tocLinks
      .map((link) => {
        const id = link.getAttribute("href").slice(1);
        const el = document.getElementById(id);
        return el ? { id, link, el } : null;
      })
      .filter(Boolean);

    const setActive = (id) => {
      sections.forEach((item) => {
        const isCurrent = item.id === id;
        item.link.classList.toggle("active", isCurrent);
        if (isCurrent) {
          item.link.setAttribute("aria-current", "location");
        } else {
          item.link.removeAttribute("aria-current");
        }
      });
    };

    const updateFromScroll = () => {
      if (!sections.length) return;
      const offset = 130;
      let current = sections[0].id;
      for (const item of sections) {
        if (item.el.getBoundingClientRect().top <= offset) {
          current = item.id;
        } else {
          break;
        }
      }
      if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 24) {
        current = sections[sections.length - 1].id;
      }
      setActive(current);
    };

    tocLinks.forEach((link) => {
      link.addEventListener("click", () => {
        const id = link.getAttribute("href").slice(1);
        if (id) setActive(id);
      });
    });

    window.addEventListener("scroll", updateFromScroll, { passive: true });
    window.addEventListener("hashchange", () => {
      const hashId = window.location.hash.replace(/^#/, "");
      if (hashId && sections.some((s) => s.id === hashId)) {
        setActive(hashId);
      }
    });

    const initialHash = window.location.hash.replace(/^#/, "");
    if (initialHash && sections.some((s) => s.id === initialHash)) {
      setActive(initialHash);
    } else {
      updateFromScroll();
    }
  }

  // 4. Live dynamic release version & CI coverage hydration
  (() => {
    const applyVersion = (tag) => {
      if (!tag) return;
      document.querySelectorAll("[data-live-version]").forEach((el) => {
        el.textContent = tag;
      });
      document.querySelectorAll("[data-live-version-upper]").forEach((el) => {
        el.textContent = tag.toUpperCase();
      });
    };

    const applyCoverage = (data) => {
      if (!data || !data.percent) return;
      const pct = String(data.percent);
      const total = typeof data.total === "number" ? data.total.toLocaleString("en-US") : null;
      const covered = typeof data.covered === "number" ? data.covered.toLocaleString("en-US") : null;

      document.querySelectorAll("[data-live-coverage-pct]").forEach((el) => {
        el.textContent = pct;
      });
      if (total) {
        document.querySelectorAll("[data-live-coverage-total]").forEach((el) => {
          el.textContent = total;
        });
        document.querySelectorAll("[data-live-coverage-full]").forEach((el) => {
          el.textContent = `${pct} LCOV (${total} lines)`;
        });
      }
      if (covered && total) {
        document.querySelectorAll("[data-live-coverage-ratio]").forEach((el) => {
          el.textContent = `${covered} / ${total} (${pct})`;
        });
      }
    };

    const scriptEl = document.querySelector('script[src*="site.js"]');
    const baseUrl = scriptEl
      ? new URL("./", scriptEl.src).href
      : new URL("./", window.location.href).href;

    fetch(`${baseUrl}badges/coverage.json`, { cache: "no-cache" })
      .then((r) => (r.ok ? r.json() : null))
      .then((data) => applyCoverage(data))
      .catch(() => {});

    const CACHE_KEY = "izel_latest_release_v1";
    const CACHE_TTL_MS = 10 * 60 * 1000;
    try {
      const cached = JSON.parse(sessionStorage.getItem(CACHE_KEY) || "null");
      if (cached && cached.tag && Date.now() - cached.ts < CACHE_TTL_MS) {
        applyVersion(cached.tag);
        return;
      }
    } catch (_) {}

    fetch("https://api.github.com/repos/VoxDroid/izel/releases/latest", {
      headers: { Accept: "application/vnd.github+json" },
    })
      .then((r) => (r.ok ? r.json() : null))
      .then((rel) => {
        if (rel && rel.tag_name) {
          applyVersion(rel.tag_name);
          try {
            sessionStorage.setItem(
              CACHE_KEY,
              JSON.stringify({ tag: rel.tag_name, ts: Date.now() })
            );
          } catch (_) {}
        }
      })
      .catch(() => {});
  })();
});
