// Ember frontend: renders state-changed / config-changed events from Rust.
// All motion lives in CSS (style.css); this file only sets #root[data-state|data-variant], the pill and --size.
(() => {
  const T = window.__TAURI__;
  const root = document.getElementById("root");
  const pill = document.getElementById("pill");
  const pillText = document.getElementById("pill-text");
  const pillSub = document.getElementById("pill-sub");

  const STATES = ["idle", "thinking", "reading", "searching", "coding", "running", "testing", "browsing",
    "planning", "delegating", "toolcall", "attention", "review", "error"];
  const IDLE_VARIANTS = ["bed", "phone", "coffee", "stretch", "stargaze"];
  window.IDLE_VARIANTS = IDLE_VARIANTS;

  const CORNER = { bottom_right: "br", bottom_left: "bl", top_right: "tr", top_left: "tl" };
  const LABEL = {
    idle: "Idle", thinking: "Thinking", reading: "Reading", searching: "Searching", coding: "Coding", running: "Running",
    testing: "Testing", browsing: "Browsing", planning: "Planning", delegating: "Delegating",
    toolcall: "Using a tool", attention: "Needs you", review: "Ready for review", error: "Hit a snag",
  };
  const SIZE_MIN = 40, SIZE_MAX = 400;
  const clamp = (n, a, b) => Math.min(b, Math.max(a, n));

  let cfg = { paused: false, status_text: "auto", locked: false, size: 120, corner: "bottom_right" };
  let cur = { source: "none", state: "idle", detail: null, agents: 0, working: 0, review: 0 };
  let hover = false;           // mouse is over the character
  let flashing = false;        // "auto" mode: card is up because something just happened
  let variant = null;          // current idle variant
  let variantForced = false;   // payload carried a variant: don't reroll
  let hideTimer = 0, rerollTimer = 0;

  const pickVariant = () => {
    const pool = IDLE_VARIANTS.filter((v) => v !== variant);
    return pool[Math.floor(Math.random() * pool.length)];
  };

  let onceTimer = 0;
  function setVariant(v, pop) {
    variant = v;
    // "stretch" (with the yawn) plays once, then hands over to another activity.
    clearTimeout(onceTimer);
    if (v === "stretch") {
      onceTimer = setTimeout(() => {
        if (cur.state === "idle" && variant === "stretch" && !variantForced) {
          setVariant(pickVariant(), true);
          scheduleReroll();
        }
      }, 4900);
    }
    root.dataset.variant = v || "";
    if (pop) {
      root.classList.remove("pop");
      void root.offsetWidth;
      root.classList.add("pop");
      setTimeout(() => root.classList.remove("pop"), 540);
    }
  }

  function scheduleReroll() {
    clearTimeout(rerollTimer);
    if (cur.state !== "idle" || variantForced) return;
    rerollTimer = setTimeout(() => {
      if (cur.state !== "idle" || variantForced) return;
      setVariant(pickVariant(), true);
      scheduleReroll();
    }, 40000 + Math.random() * 30000);
  }

  function renderConfig() {
    cfg.size = clamp(Math.round(+cfg.size || 120), SIZE_MIN, SIZE_MAX);
    root.style.setProperty("--size", cfg.size + "px");
    root.dataset.skin = cfg.color === "white" ? "white" : "orange";
    root.classList.remove("br", "bl", "tr", "tl");
    root.classList.add(CORNER[cfg.corner] || "br");
    root.dataset.state = cfg.paused ? "paused" : cur.state;
    renderCard();
  }

  // ---- status card ------------------------------------------------------------------
  // Modes (cfg.status_text): "auto" = short card whenever something happens + on hover,
  // "hover" = only while the mouse is over the pet, "off" = no text at all.
  const plural = (n, one, many) => `${n} ${n === 1 ? one : many}`;
  function cardLines() {
    const name = LABEL[cur.state] || cur.state;
    const main = cur.detail ? `${name} · ${cur.detail}` : name;
    const sub = [];
    if (cur.agents > 0) sub.push(plural(cur.agents, "agent", "agents"));
    if (cur.working > 1) sub.push(`${cur.working} chats`);
    if (cur.review > 0 && (cur.state !== "review" || cur.review > 1)) sub.push(`${cur.review} to review`);
    return { main, sub: sub.join(" · ") };
  }

  function renderCard() {
    const mode = cfg.status_text || "auto";
    const visible = mode !== "off" && !cfg.paused && (hover || (mode === "auto" && flashing && cur.state !== "idle"));
    if (visible) {
      const { main, sub } = cardLines();
      pillText.textContent = main;
      pillSub.textContent = sub;
      pill.classList.toggle("two", !!sub);
    }
    pill.classList.toggle("show", visible);
  }

  // Called on every event: in "auto" mode the card stays up for a few seconds (review stays until it changes).
  function flashCard() {
    clearTimeout(hideTimer);
    flashing = cfg.status_text === "auto" && cur.state !== "idle";
    if (flashing && cur.state !== "review") hideTimer = setTimeout(() => { flashing = false; renderCard(); }, 4000);
    renderCard();
  }

  function onState(p, announce = true) {
    const prev = cur.state;
    let state = p.state === "sleeping" ? "idle" : p.state;
    if (!STATES.includes(state)) state = "idle";
    let forced = typeof p.variant === "string" && p.variant ? p.variant : null;
    if (p.state === "sleeping") forced = "bed";
    cur = {
      source: p.source || "none", state, detail: p.detail || null,
      agents: p.agents | 0, working: p.working | 0, review: p.review | 0,
    };

    if (state === "idle") {
      if (forced) {
        variantForced = true;
        if (forced !== variant) setVariant(forced, prev === "idle");
      } else if (prev !== "idle" || !variant || variantForced) {
        variantForced = false;
        setVariant(pickVariant(), prev === "idle");
      }
      scheduleReroll();
    } else {
      clearTimeout(rerollTimer);
      variantForced = false;
    }
    root.dataset.state = cfg.paused ? "paused" : state;
    if (state !== "idle") root.dataset.variant = "";
    renderCrew(cfg.paused ? 0 : cur.agents);
    if (announce) flashCard(); else { clearTimeout(hideTimer); flashing = false; renderCard(); }
  }

  function onConfig(c) {
    cfg = { ...cfg, ...c };
    renderConfig();
    renderCrew(cfg.paused ? 0 : cur.agents);
  }

  window.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    T?.core.invoke("show_context_menu");
  });


  // ---- click reactions + manual drag -------------------------------------------------
  // data-tauri-drag-region starts a native drag on mouse-down and swallows the click,
  // so dragging is done by hand: moving > 4px with the button down starts it.
  const stage = document.getElementById("stage");
  const fx = document.getElementById("fx");
  const REACT = ["jump", "boop", "giggle", "love", "shimmy", "peekaboo"];
  const DUR = { jump: 1050, shimmy: 1250, peekaboo: 1500, boop: 900, giggle: 1100, love: 1400, startle: 900, dizzy: 2200, cheer: 900 };
  const BURST = {
    jump: [["★", "#ffc83d", 5], ["✦", "#ffe27a", 3]], shimmy: [["♪", "#7c9cff", 4], ["♫", "#ff8fb0", 3]],
    peekaboo: [["✦", "#ffe27a", 7], ["★", "#ffc83d", 3]],
    boop: [["!", "#ff6b5b", 2], ["✦", "#ffe27a", 3]], giggle: [["♥", "#ff6b8b", 5], ["♪", "#7c9cff", 2]],
    love: [["♥", "#ff4f7b", 9]], startle: [["!", "#ff6b5b", 3]], dizzy: [["★", "#ffc83d", 5], ["✦", "#7c9cff", 3]],
    cheer: [["★", "#ffc83d", 6], ["♥", "#ff6b8b", 3]],
  };
  let lastReact = "", rxTimer = 0, clicks = [];

  function burst(kind) {
    for (const [ch, color, n] of BURST[kind] || []) {
      for (let i = 0; i < n; i++) {
        const el = document.createElement("span");
        el.className = "fxp";
        el.textContent = ch;
        const sx = (Math.random() - .5) * 2; // -1..1
        el.style.cssText = `--x:${35 + Math.random() * 30}%;--y:${22 + Math.random() * 22}%;--c:${color};` +
          `--dx:${sx * (cfg.size * .22 + 6)}px;--dy:${-(cfg.size * (.18 + Math.random() * .22))}px;` +
          `--r:${(Math.random() - .5) * 60}deg;--d:${(.85 + Math.random() * .6).toFixed(2)}s;animation-delay:${(Math.random() * .25).toFixed(2)}s`;
        el.addEventListener("animationend", () => el.remove());
        fx.appendChild(el);
      }
    }
  }

  function react(kind) {
    clearTimeout(rxTimer);
    for (const c of [...stage.classList]) if (c.startsWith("rx-")) stage.classList.remove(c);
    for (const c of [...root.classList]) if (c.startsWith("rx-")) root.classList.remove(c);
    void stage.offsetWidth; // restart the animation
    stage.classList.add("rx-" + kind);
    root.classList.add("rx-" + kind);
    burst(kind);
    rxTimer = setTimeout(() => {
      stage.classList.remove("rx-" + kind);
      root.classList.remove("rx-" + kind);
    }, DUR[kind] || 1000);
  }

  function onPetClick() {
    if (cfg.paused) return;
    const now = performance.now();
    clicks = clicks.filter((t) => now - t < 3000);
    clicks.push(now);
    let kind;
    if (clicks.length >= 6) { kind = "dizzy"; clicks = []; }
    else if (cur.state === "review" || cur.state === "error") {
      kind = "cheer";
      if (T) T.core.invoke("ack_pet").catch(() => {}); // "seen it": back to idle
    } else if (cur.state === "idle" && variant === "bed") {
      kind = "startle";
      setVariant(pickVariant(), false); // woken up
    } else {
      const pool = REACT.filter((k) => k !== lastReact);
      kind = pool[Math.floor(Math.random() * pool.length)];
    }
    lastReact = kind;
    react(kind);
    if (!T) return;
  }
  window.__petReact = react; // handy for previews: __petReact('love')

  let down = null;
  window.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    down = { x: e.screenX, y: e.screenY, onPet: stage.contains(e.target), dragged: false };
  });
  window.addEventListener("mousemove", (e) => {
    if (!down || down.dragged || !(e.buttons & 1)) return;
    if (Math.hypot(e.screenX - down.x, e.screenY - down.y) < 4) return;
    down.dragged = true;
    if (T && !cfg.locked) {
      try { T.window.getCurrentWindow().startDragging(); } catch (_) {}
    }
  });
  window.addEventListener("mouseup", (e) => {
    if (down && !down.dragged && down.onPet && e.button === 0) onPetClick();
    down = null;
  });

  // Ctrl / Cmd / Alt + wheel (or trackpad pinch) resizes the pet, ~8px per mouse-wheel notch.
  let sizeAcc = 0;
  window.addEventListener("wheel", (e) => {
    if (!(e.ctrlKey || e.metaKey || e.altKey)) return;
    e.preventDefault();
    if (!T) return;
    sizeAcc += -e.deltaY * (e.deltaMode === 1 ? 33 : 1) * 0.08;
    const step = Math.trunc(sizeAcc);
    if (!step) return;
    sizeAcc -= step;
    const next = clamp(cfg.size + step, SIZE_MIN, SIZE_MAX);
    if (next === cfg.size) return;
    cfg.size = next;
    root.style.setProperty("--size", next + "px");
    Promise.resolve(T.core.invoke("set_size", { size: next })).catch(() => {});
  }, { passive: false });

  // ---- the crew: one mini Ember per running sub-agent ---------------------------------
  const CREW_MAX = 4;
  const crewHost = document.getElementById("crew");
  const SVGNS = "http://www.w3.org/2000/svg";
  const slots = [];            // [{ g, gone }]
  let more = null;             // the "+N" chip

  function miniSVG() {
    return `<g class="cm in"><g class="cm-in">
      <ellipse cx="0" cy="1" rx="13" ry="2.4" fill="#1a0f0a" fill-opacity=".2"/>
      <ellipse class="mf1" cx="-7" cy="-2" rx="5.4" ry="3.4" fill="url(#gHand)" stroke="#a84e30" stroke-width="1"/>
      <ellipse class="mf2" cx="7" cy="-2" rx="5.4" ry="3.4" fill="url(#gHand)" stroke="#a84e30" stroke-width="1"/>
      <path d="M-13 -26C-18 -33 -14 -38 -9 -34C-7 -32 -7 -29 -7 -28Z" fill="url(#gEar)" stroke="#a84e30" stroke-width="1" stroke-linejoin="round"/>
      <path d="M13 -26C18 -33 14 -38 9 -34C7 -32 7 -29 7 -28Z" fill="url(#gEar)" stroke="#a84e30" stroke-width="1" stroke-linejoin="round"/>
      <path d="M0 -31C13 -31 19 -23 19 -14C19 -5 13 -2 0 -2C-13 -2 -19 -5 -19 -14C-19 -23 -13 -31 0 -31Z" fill="url(#gBody)" stroke="#b5522f" stroke-width="1.5" stroke-linejoin="round"/>
      <ellipse cx="-11" cy="-9" rx="3.6" ry="2.2" fill="url(#gBlush)"/><ellipse cx="11" cy="-9" rx="3.6" ry="2.2" fill="url(#gBlush)"/>
      <g class="ey"><ellipse cx="-6.6" cy="-16" rx="2.6" ry="3.4" fill="#2a1812"/><circle cx="-7.5" cy="-17.4" r="1.1" fill="#fff"/>
      <ellipse cx="6.6" cy="-16" rx="2.6" ry="3.4" fill="#2a1812"/><circle cx="5.7" cy="-17.4" r="1.1" fill="#fff"/></g>
      <path d="M-3.4 -9.4Q0 -6 3.4 -9.4" stroke="#3a2218" stroke-width="1.7" fill="none" stroke-linecap="round"/>
    </g></g>`;
  }

  function slotPos(i, visible, chip) {
    // Spread across the bottom edge; shift left to leave room for the "+N" chip.
    const gap = chip ? 36 : 40, mid = chip ? 92 : 100;
    return { x: mid + (i - (visible - 1) / 2) * gap, y: 199 };
  }

  function placeSlot(el, pos) {
    el.style.transform = `translate(${pos.x}px, ${pos.y}px) scale(.82)`;
  }

  function renderCrew(n) {
    const visible = Math.min(n, CREW_MAX), extra = Math.max(0, n - CREW_MAX);
    while (slots.length < visible) {
      const g = document.createElementNS(SVGNS, "g");
      g.setAttribute("class", "cslot");
      g.innerHTML = miniSVG();
      const inner = g.querySelector(".cm-in");
      inner.style.setProperty("--dl", `${-(slots.length * 0.19).toFixed(2)}s`);
      g.querySelector(".ey").style.setProperty("--dl", `${-(slots.length * 1.1).toFixed(2)}s`);
      crewHost.appendChild(g);
      placeSlot(g, slotPos(slots.length, visible, extra > 0));
      slots.push(g);
    }
    while (slots.length > visible) {
      const g = slots.pop();
      g.firstElementChild.classList.remove("in");
      g.firstElementChild.classList.add("out");
      setTimeout(() => g.remove(), 280);
    }
    slots.forEach((g, i) => placeSlot(g, slotPos(i, visible, extra > 0)));
    if (extra > 0) {
      if (!more) {
        more = document.createElementNS(SVGNS, "g");
        more.setAttribute("class", "crew-more");
        more.innerHTML = '<rect x="-15" y="-11" width="30" height="19" rx="9.5" fill="#2a211b"/><text text-anchor="middle" y="3.5"></text>';
        more.setAttribute("transform", "translate(183 189)");
        crewHost.appendChild(more);
      }
      more.querySelector("text").textContent = "+" + extra;
    } else if (more) {
      more.remove();
      more = null;
    }
  }

  if (T) {
    T.event.listen("state-changed", (e) => onState(e.payload));
    T.event.listen("config-changed", (e) => onConfig(e.payload));
    T.event.listen("hover-changed", (e) => { hover = !!e.payload; renderCard(); });
    T.core.invoke("get_snapshot").then((s) => {
      cfg = { ...cfg, ...s.config };
      onState(s.state || cur, false);
      renderConfig();
    });
  } else {
    // Plain-browser preview (serve src/ and open index.html). Without ?state it cycles every state and idle variant.
    //   ?state=review   pin a state            &variant=phone  pin an idle variant
    //   &size=240       pet size (40..400)     &corner=tl|tr|bl|br
    //   &paused         paused look            &detail=text    card text      &cycle=3000  demo step in ms
    //   &skin=white     white Ember
    //   &agents=3 &working=2 &review=1  counts   &status=auto|hover|off   &hover  force the hover card
    const q = new URLSearchParams(location.search);
    if (q.has("paused")) cfg.paused = true;
    if (q.get("status")) cfg.status_text = q.get("status");
    if (q.get("skin")) cfg.color = q.get("skin");
    // The webview has no native hover here, so use real mouse events in the browser preview.
    if (q.has("hover")) hover = true;
    stage.addEventListener("mouseenter", () => { hover = true; renderCard(); });
    stage.addEventListener("mouseleave", () => { hover = q.has("hover"); renderCard(); });
    if (q.get("size")) cfg.size = +q.get("size");
    if (q.get("corner")) cfg.corner = { br: "bottom_right", bl: "bottom_left", tr: "top_right", tl: "top_left" }[q.get("corner")] || cfg.corner;
    renderConfig();
    if (q.get("state")) {
      onState({
        source: "preview", state: q.get("state"), detail: q.get("detail"), variant: q.get("variant") || undefined,
        agents: +q.get("agents") || 0, working: +q.get("working") || 0, review: +q.get("review") || 0,
      });
      renderConfig();
    } else {
      const seq = [...IDLE_VARIANTS.map((v) => ["idle", v]), ...STATES.filter((s) => s !== "idle").map((s) => [s]), ["paused"]];
      const step = +q.get("cycle") || 5000;
      let i = 0;
      const next = () => {
        const [state, v] = seq[i++ % seq.length];
        cfg.paused = state === "paused";
        renderConfig();
        if (state === "paused") return;
        onState({ source: "preview", state, variant: v, detail: null });
      };
      next();
      setInterval(next, step);
    }
  }
  renderConfig();
})();
