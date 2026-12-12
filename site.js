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
});
