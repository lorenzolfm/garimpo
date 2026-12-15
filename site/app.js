(() => {
  "use strict";

  document.documentElement.classList.remove("no-js");

  const PHASE_COUNT = 4;
  const DERIVATION_COUNT = 8;
  const VETO_COUNT = 3;
  const PARTICLES_COMPACT_COUNT = 28;
  const PARTICLES_WIDE_COUNT = 54;
  const PARTICLES_COUNT_MAX = 64;
  const VEIN_COUNT = 4;
  const VEIN_STEPS = 8;
  const RAIL_ITEMS_MAX = 16;
  const REVEAL_ROWS_MAX = 32;
  const FRAME_BASE_MS = 16.6667;
  const FRAME_DELTA_MAX_MS = 50;
  const RESIZE_DEBOUNCE_DELAY_MS = 120;
  const COPY_FEEDBACK_RESET_DELAY_MS = 1800;
  const GARIMPO_MEDIAN_MINUTES = 7.3;
  const GARIMPO_MEDIAN_SECONDS = 438;
  const GITHUB_MEDIAN_MINUTES = 56.0;
  const EVAL_MEMORY_LIMIT_GIB = 2.0;
  const THEATER_SCRUB_END_RATIO = 0.88;
  const RACE_SCRUB_END_RATIO = 0.86;
  const SHORT_VIEWPORT_MEDIA = "(max-height: 680px)";

  const NODE_STATE = Object.freeze({
    IDLE: "idle",
    LIT: "lit",
    DONE: "done",
  });

  const DRV_STATE = Object.freeze({
    WAIT: "wait",
    EVAL: "eval",
    HIT: "hit",
    OK: "ok",
  });

  const GATE_STATE = Object.freeze({
    OPEN: "open",
    VETOED: "vetoed",
  });

  const COPY_STATE = Object.freeze({
    IDLE: "idle",
    COPIED: "copied",
    FAILED: "failed",
  });

  const COPY_LABELS = Object.freeze({
    [COPY_STATE.IDLE]: "Copy",
    [COPY_STATE.COPIED]: "Copied",
    [COPY_STATE.FAILED]: "Failed",
  });

  const THEATER_PHASES = Object.freeze([
    Object.freeze({ status: "INGESTING", targetRatio: 0.1 }),
    Object.freeze({ status: "LEASING + EVAL", targetRatio: 0.34 }),
    Object.freeze({ status: "WARM STORE BUILD", targetRatio: 0.58 }),
    Object.freeze({ status: "CHECK RUN GREEN", targetRatio: 0.92 }),
  ]);

  const DERIVATION_SPECS = Object.freeze([
    Object.freeze({ doneRatio: 0.44, isCached: true }),
    Object.freeze({ doneRatio: 0.48, isCached: true }),
    Object.freeze({ doneRatio: 0.51, isCached: true }),
    Object.freeze({ doneRatio: 0.55, isCached: true }),
    Object.freeze({ doneRatio: 0.59, isCached: false }),
    Object.freeze({ doneRatio: 0.63, isCached: false }),
    Object.freeze({ doneRatio: 0.67, isCached: true }),
    Object.freeze({ doneRatio: 0.71, isCached: true }),
  ]);

  const WORKBENCH_KEYS = Object.freeze({
    local: "local",
    citoml: "citoml",
    onboard: "onboard",
    module: "module",
  });

  const FLEET_MACHINES = Object.freeze({
    "homelab-2": Object.freeze({
      module: "garimpo-worker OCI · Kubernetes",
      title: "homelab-2 — Primary 24/7 CI & Attic Host",
      desc: "Runs directly beside the LAN Attic NVMe cache (100 GiB PVC) over a persistent /nix/store. Serves PR checks around the clock at normal scheduling priority without disturbing your workstation.",
      specs: Object.freeze({
        containment: "Non-root OCI (uid 65532)",
        store: "Shared persistent /nix/store",
        priority: "Always-on normal scheduling",
        role: "PR checks + LAN Attic push",
      }),
      initialVetoes: Object.freeze([false, false, false]),
      vetoes: Object.freeze([
        Object.freeze({
          title: "Inhibitor file present",
          sub: "/run/garimpo-worker/inhibit",
          reason: "INHIBITOR_PRESENT · operator hold file detected",
        }),
        Object.freeze({
          title: "Eval ceiling exceeded",
          sub: "workers × max_memory > 2048 MiB",
          reason: "MEMORY_BUDGET_GUARD · refusing unbounded nix-eval-jobs",
        }),
        Object.freeze({
          title: "Maintenance drain active",
          sub: "worker paused via garimpo-web",
          reason: "WORKER_DRAINING · finishing active lease, halting new claims",
        }),
      ]),
      openReadout: "gate_eval() -> ALLOW · polling LeaseJob every 1.0s (adaptive backoff)",
    }),
    nixos: Object.freeze({
      module: "nixosModules.garimpo-worker · cgroup v2",
      title: "nixos — Ryzen 9 9950X Off-Hours Overflow",
      desc: "16 cores / 32 threads and 60 GiB RAM stay completely untouched during work and gaming. Joins overnight libFuzzer and cargo-mutants sweeps only when every fail-closed Linux gate clears.",
      specs: Object.freeze({
        containment: "Dedicated user + cgroup v2 bounds",
        store: "Host nix-daemon + NVMe",
        priority: "Idle CPU/IO weight + off-hours only",
        role: "Overnight fuzzing & mutants",
      }),
      initialVetoes: Object.freeze([true, false, false]),
      vetoes: Object.freeze([
        Object.freeze({
          title: "Outside off-hours window",
          sub: "availabilityGate.timeWindow",
          reason: "OUTSIDE_WINDOW · workstation reserved for interactive use",
        }),
        Object.freeze({
          title: "GPU or vetoed process active",
          sub: "availabilityGate.nvidia / vetoProcesses",
          reason: "GPU_VETO · interactive graphics client detected on host",
        }),
        Object.freeze({
          title: "Systemd conflict unit running",
          sub: "availabilityGate.conflictUnits",
          reason: "CONFLICT_UNIT · systemd unit veto tripped fail-closed",
        }),
      ]),
      openReadout: "gate_eval() -> ALLOW · off-hours cgroup v2 idle worker leasing batch jobs",
    }),
    macbook: Object.freeze({
      module: "darwinModules.garimpo-worker · launchd QoS",
      title: "macbook — Apple Silicon Multi-Arch Builder",
      desc: "Handles native aarch64-darwin and linux-builder aarch64-linux checks strictly in Background QoS when plugged into AC power and idle. Unplug the charger or tap a key and leasing stops immediately.",
      specs: Object.freeze({
        containment: "launchd Background QoS user agent",
        store: "Local APFS /nix/store + linux-builder",
        priority: "Background I/O & CPU throttling",
        role: "aarch64-darwin & cross builds",
      }),
      initialVetoes: Object.freeze([false, false, false]),
      vetoes: Object.freeze([
        Object.freeze({
          title: "Running on battery (off AC)",
          sub: "pmset -g batt != AC Power",
          reason: "BATTERY_POWER · refusing CI builds off AC adapter",
        }),
        Object.freeze({
          title: "User active (HID idle < 15m)",
          sub: "IOHIDSystem HIDIdleTime",
          reason: "HID_ACTIVE · keyboard/trackpad activity protects foreground feel",
        }),
        Object.freeze({
          title: "Inhibitor file present",
          sub: "/var/run/garimpo-worker/inhibit",
          reason: "INHIBITOR_PRESENT · manual workstation hold active",
        }),
      ]),
      openReadout: "gate_eval() -> ALLOW · AC power + HID idle verified, ready for darwin leases",
    }),
  });

  function assert(condition, message) {
    if (!condition) {
      throw new Error(`site/app.js invariant violated: ${message}`);
    }
  }

  assert(THEATER_PHASES.length === PHASE_COUNT, "THEATER_PHASES length must equal PHASE_COUNT");
  assert(
    DERIVATION_SPECS.length === DERIVATION_COUNT,
    "DERIVATION_SPECS length must equal DERIVATION_COUNT"
  );
  assert(
    PARTICLES_WIDE_COUNT <= PARTICLES_COUNT_MAX,
    "PARTICLES_WIDE_COUNT must stay within PARTICLES_COUNT_MAX"
  );

  function clamp(value, min, max) {
    assert(Number.isFinite(value), "clamp value must be finite");
    assert(Number.isFinite(min) && Number.isFinite(max), "clamp bounds must be finite");
    assert(min <= max, "clamp min must not exceed max");
    return Math.min(max, Math.max(min, value));
  }

  function rangeProgress(value, start, end) {
    assert(Number.isFinite(value), "rangeProgress value must be finite");
    assert(Number.isFinite(start) && Number.isFinite(end), "rangeProgress bounds must be finite");
    assert(end > start, "rangeProgress end must exceed start");
    return clamp((value - start) / (end - start), 0, 1);
  }

  function formatClockSeconds(totalSeconds) {
    assert(Number.isFinite(totalSeconds), "clock seconds must be finite");
    assert(totalSeconds >= 0, "clock seconds must be non-negative");
    const clampedSeconds = Math.round(totalSeconds);
    const minutes = Math.floor(clampedSeconds / 60);
    const seconds = clampedSeconds % 60;
    return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
  }

  function parseBoundedIndexAttribute(element, attributeName, exclusiveMax) {
    assert(element instanceof Element, `${attributeName} owner must be an Element`);
    assert(Number.isInteger(exclusiveMax) && exclusiveMax > 0, "exclusiveMax must be positive");
    const raw = element.getAttribute(attributeName);
    assert(raw !== null && /^\d+$/.test(raw), `${attributeName} must be a non-negative integer`);
    const parsed = Number.parseInt(raw, 10);
    assert(parsed >= 0 && parsed < exclusiveMax, `${attributeName} out of range: ${parsed}`);
    return parsed;
  }

  function parseClosedKeyAttribute(element, attributeName, closedSet) {
    assert(element instanceof Element, `${attributeName} owner must be an Element`);
    assert(closedSet !== null && typeof closedSet === "object", "closedSet must be an object");
    const raw = element.getAttribute(attributeName);
    assert(
      raw !== null && Object.prototype.hasOwnProperty.call(closedSet, raw),
      `unknown ${attributeName} key: ${String(raw)}`
    );
    return raw;
  }

  function bindTabList(tabs, onSelect) {
    assert(Array.isArray(tabs), "tabs must be an array");
    assert(typeof onSelect === "function", "onSelect must be a function");
    for (let index = 0; index < tabs.length; index += 1) {
      const tab = tabs[index];
      tab.addEventListener("click", () => {
        onSelect(index);
      });
      tab.addEventListener("keydown", (event) => {
        let nextIndex = null;
        if (event.key === "ArrowRight") {
          nextIndex = (index + 1) % tabs.length;
        } else if (event.key === "ArrowLeft") {
          nextIndex = (index - 1 + tabs.length) % tabs.length;
        } else if (event.key === "Home") {
          nextIndex = 0;
        } else if (event.key === "End") {
          nextIndex = tabs.length - 1;
        }
        if (nextIndex !== null) {
          event.preventDefault();
          tabs[nextIndex].focus();
          onSelect(nextIndex);
        }
      });
    }
  }

  const reducedMotionQuery = window.matchMedia("(prefers-reduced-motion: reduce)");
  const shortViewportQuery = window.matchMedia(SHORT_VIEWPORT_MEDIA);
  let isReducedMotion = reducedMotionQuery.matches;
  let isShortViewport = shortViewportQuery.matches;

  function isStaticScrollMode() {
    assert(typeof isReducedMotion === "boolean", "isReducedMotion must be boolean");
    assert(typeof isShortViewport === "boolean", "isShortViewport must be boolean");
    return isReducedMotion || isShortViewport;
  }

  const els = {
    globalProgress: document.getElementById("global-progress"),
    hero: document.getElementById("hero"),
    heroStage: document.getElementById("hero-stage"),
    mineralCanvas: document.getElementById("mineral-canvas"),
    theater: document.getElementById("lifecycle"),
    theaterProgress: document.getElementById("theater-progress"),
    theaterClock: document.getElementById("theater-clock"),
    theaterStatus: document.getElementById("theater-status"),
    phasePills: Array.from(document.querySelectorAll("[data-phase-jump]")),
    beats: Array.from(document.querySelectorAll("[data-beat]")),
    traces: Array.from(document.querySelectorAll("[data-trace]")),
    drvItems: Array.from(document.querySelectorAll("[data-drv]")).map((chip) => ({
      chip,
      stateEl: chip.querySelector(".drv-state"),
    })),
    cacheHitLabel: document.getElementById("cache-hit-label"),
    svgMemReadout: document.getElementById("svg-mem-readout"),
    svgMemBar: document.getElementById("svg-mem-bar"),
    svgCheckTitle: document.getElementById("svg-check-title"),
    svgCheckSub: document.getElementById("svg-check-sub"),
    svgCacheSub: document.getElementById("svg-cache-sub"),
    nodes: {
      webhook: document.getElementById("node-webhook"),
      server: document.getElementById("node-server"),
      worker: document.getElementById("node-worker"),
      attic: document.getElementById("node-attic"),
      checkrun: document.getElementById("node-checkrun"),
    },
    wires: {
      webhook: document.getElementById("path-webhook"),
      lease: document.getElementById("path-lease"),
      attic: document.getElementById("path-attic"),
      check: document.getElementById("path-check"),
    },
    pulses: {
      webhook: document.getElementById("pulse-webhook"),
      lease: document.getElementById("pulse-lease"),
      attic: document.getElementById("pulse-attic"),
      check: document.getElementById("pulse-check"),
    },
    race: document.getElementById("benchmark"),
    raceClock: document.getElementById("race-clock"),
    laneGarimpo: document.getElementById("lane-garimpo"),
    barGarimpo: document.getElementById("bar-garimpo"),
    garimpoTimer: document.getElementById("garimpo-timer"),
    barGithub: document.getElementById("bar-github"),
    githubTimer: document.getElementById("github-timer"),
    githubPhaseLive: document.getElementById("github-phase-live"),
    raceVerdict: document.getElementById("race-verdict"),
    railItems: Array.from(document.querySelectorAll("[data-rail]")),
    revealRows: Array.from(document.querySelectorAll(".reveal-row")),
  };

  assert(
    els.phasePills.length === 0 || els.phasePills.length === PHASE_COUNT,
    `expected ${PHASE_COUNT} phase pills, found ${els.phasePills.length}`
  );
  assert(
    els.beats.length === 0 || els.beats.length === PHASE_COUNT,
    `expected ${PHASE_COUNT} beats, found ${els.beats.length}`
  );
  assert(
    els.traces.length === 0 || els.traces.length === PHASE_COUNT,
    `expected ${PHASE_COUNT} trace lines, found ${els.traces.length}`
  );
  assert(
    els.drvItems.length === 0 || els.drvItems.length === DERIVATION_COUNT,
    `expected ${DERIVATION_COUNT} derivation chips, found ${els.drvItems.length}`
  );
  assert(
    els.railItems.length <= RAIL_ITEMS_MAX,
    `expected at most ${RAIL_ITEMS_MAX} chapter rail items, found ${els.railItems.length}`
  );
  assert(
    els.revealRows.length <= REVEAL_ROWS_MAX,
    `expected at most ${REVEAL_ROWS_MAX} reveal rows, found ${els.revealRows.length}`
  );

  const phasePillIndices = els.phasePills.map((pill) =>
    parseBoundedIndexAttribute(pill, "data-phase-jump", PHASE_COUNT)
  );

  const mineralState = {
    ctx: null,
    width: 0,
    height: 0,
    dpr: 1,
    particles: [],
    rafId: null,
    lastFrameTimeMs: null,
    heroVisible: true,
    scrollOffset: 0,
  };

  function seedParticles(width, height) {
    assert(Number.isFinite(width) && width >= 1, "particle field width must be >= 1");
    assert(Number.isFinite(height) && height >= 1, "particle field height must be >= 1");
    const count = width < 640 ? PARTICLES_COMPACT_COUNT : PARTICLES_WIDE_COUNT;
    assert(count > 0 && count <= PARTICLES_COUNT_MAX, "particle count must stay within bound");

    const particles = [];
    for (let index = 0; index < count; index += 1) {
      const seed = (index + 1) * 9301 + 49297;
      const randA = ((seed * 37) % 1000) / 1000;
      const randB = ((seed * 73) % 1000) / 1000;
      const randC = ((seed * 19) % 1000) / 1000;
      particles.push({
        x: randA * width,
        y: randB * height,
        size: 1.5 + randC * 3.6,
        speedX: 0.08 + randC * 0.22,
        speedY: -0.04 + (randA - 0.5) * 0.12,
        depth: 0.25 + randB * 0.75,
        isGold: index % 3 === 0,
        phase: randA * Math.PI * 2,
      });
    }
    mineralState.particles = particles;
  }

  function drawMineralFrame(timeMs, deltaMs, isStatic) {
    assert(Number.isFinite(timeMs) && timeMs >= 0, "timeMs must be finite and non-negative");
    assert(
      Number.isFinite(deltaMs) && deltaMs >= 0 && deltaMs <= FRAME_DELTA_MAX_MS,
      "deltaMs must be within 0..=FRAME_DELTA_MAX_MS"
    );
    const ctx = mineralState.ctx;
    if (!ctx) {
      return;
    }

    const { width, height, dpr, particles, scrollOffset } = mineralState;
    assert(particles.length <= PARTICLES_COUNT_MAX, "particle array exceeded upper bound");

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);

    ctx.lineWidth = 1;
    for (let veinIndex = 0; veinIndex < VEIN_COUNT; veinIndex += 1) {
      const baseY = height * (0.2 + veinIndex * 0.18) - scrollOffset * (0.04 + veinIndex * 0.015);
      ctx.beginPath();
      ctx.strokeStyle =
        veinIndex === 1 ? "rgba(235, 178, 68, 0.09)" : "rgba(242, 237, 227, 0.035)";
      for (let stepIndex = 0; stepIndex <= VEIN_STEPS; stepIndex += 1) {
        const px = (width / VEIN_STEPS) * stepIndex;
        const wave =
          Math.sin(stepIndex * 0.9 + veinIndex * 1.4 + (isStatic ? 0 : timeMs * 0.00025)) * 18;
        if (stepIndex === 0) {
          ctx.moveTo(px, baseY + wave);
        } else {
          ctx.lineTo(px, baseY + wave);
        }
      }
      ctx.stroke();
    }

    const stepScale = isStatic ? 0 : deltaMs / FRAME_BASE_MS;
    for (let index = 0; index < particles.length; index += 1) {
      const particle = particles[index];
      if (!isStatic) {
        particle.x += particle.speedX * stepScale;
        particle.y += particle.speedY * stepScale;
        if (particle.x > width + 16) particle.x = -16;
        if (particle.y < -16) particle.y = height + 16;
        if (particle.y > height + 16) particle.y = -16;
      }

      const drawY = particle.y - scrollOffset * 0.16 * particle.depth;
      const shimmer = isStatic ? 0.65 : 0.45 + 0.55 * Math.sin(timeMs * 0.0014 + particle.phase);

      ctx.save();
      ctx.translate(particle.x, drawY);
      ctx.rotate(Math.PI / 4);
      if (particle.isGold) {
        ctx.fillStyle = `rgba(235, 178, 68, ${(0.12 + shimmer * 0.24).toFixed(3)})`;
      } else {
        ctx.fillStyle = `rgba(242, 237, 227, ${(0.05 + shimmer * 0.1).toFixed(3)})`;
      }
      ctx.fillRect(-particle.size * 0.5, -particle.size * 0.5, particle.size, particle.size);
      ctx.restore();
    }
  }

  function resizeMineralCanvas() {
    const canvas = els.mineralCanvas;
    if (!canvas || !els.hero) {
      return;
    }
    const rect = els.hero.getBoundingClientRect();
    const nextDpr = Math.min(window.devicePixelRatio || 1, 2);
    const nextWidth = Math.max(1, Math.floor(rect.width));
    const nextHeight = Math.max(1, Math.floor(rect.height));
    assert(nextDpr >= 1 && nextDpr <= 2, "canvas dpr must be within 1..=2");
    assert(nextWidth >= 1 && nextHeight >= 1, "canvas dimensions must stay positive");

    const widthChanged = Math.abs(nextWidth - mineralState.width) > 24;
    const targetCount = nextWidth < 640 ? PARTICLES_COMPACT_COUNT : PARTICLES_WIDE_COUNT;
    const needsReseed =
      mineralState.particles.length !== targetCount || widthChanged || mineralState.width === 0;

    if (
      nextWidth === mineralState.width &&
      nextHeight === mineralState.height &&
      nextDpr === mineralState.dpr &&
      mineralState.ctx !== null
    ) {
      return;
    }

    mineralState.dpr = nextDpr;
    mineralState.width = nextWidth;
    mineralState.height = nextHeight;
    canvas.width = Math.floor(nextWidth * nextDpr);
    canvas.height = Math.floor(nextHeight * nextDpr);
    mineralState.ctx = canvas.getContext("2d");

    if (needsReseed) {
      seedParticles(nextWidth, nextHeight);
    }
    drawMineralFrame(0, 0, true);
  }

  function canRunMineralLoop() {
    assert(typeof isReducedMotion === "boolean", "isReducedMotion must be boolean");
    assert(typeof mineralState.heroVisible === "boolean", "heroVisible must be boolean");
    return (
      !isReducedMotion &&
      mineralState.heroVisible &&
      !document.hidden &&
      mineralState.ctx !== null
    );
  }

  function startMineralLoop() {
    if (!canRunMineralLoop() || mineralState.rafId !== null) {
      return;
    }
    assert(mineralState.rafId === null, "mineral rAF loop must not start twice");
    assert(canRunMineralLoop(), "mineral rAF loop requires active visible canvas");
    mineralState.lastFrameTimeMs = null;

    const tick = (nowMs) => {
      if (!canRunMineralLoop()) {
        mineralState.rafId = null;
        mineralState.lastFrameTimeMs = null;
        return;
      }
      const deltaMs =
        mineralState.lastFrameTimeMs === null
          ? FRAME_BASE_MS
          : clamp(nowMs - mineralState.lastFrameTimeMs, 0, FRAME_DELTA_MAX_MS);
      mineralState.lastFrameTimeMs = nowMs;
      drawMineralFrame(nowMs, deltaMs, false);
      mineralState.rafId = window.requestAnimationFrame(tick);
    };
    mineralState.rafId = window.requestAnimationFrame(tick);
  }

  function stopMineralLoop() {
    if (mineralState.rafId !== null) {
      window.cancelAnimationFrame(mineralState.rafId);
      mineralState.rafId = null;
    }
    mineralState.lastFrameTimeMs = null;
    assert(mineralState.rafId === null, "mineral rAF id must be cleared after stop");
    assert(mineralState.lastFrameTimeMs === null, "mineral frame timestamp must reset on stop");
  }

  const theaterView = {
    lastRawProgress: null,
    lastPhase: null,
    lastClockText: "",
    lastMemText: "",
    lastHitText: "",
    lastCheckTitle: "",
    lastCheckSub: "",
    lastCacheSub: "",
  };

  function setWire(element, progress) {
    assert(Number.isFinite(progress) && progress >= 0 && progress <= 1, "wire progress in 0..=1");
    if (!element) {
      return;
    }
    assert(element instanceof SVGElement, "wire element must be an SVGElement");
    element.style.strokeDashoffset = String((1 - progress) * 100);
  }

  function setPulse(element, progress, dx, dy) {
    assert(Number.isFinite(progress) && progress >= 0 && progress <= 1, "pulse progress in 0..=1");
    assert(Number.isFinite(dx) && Number.isFinite(dy), "pulse displacement must be finite");
    if (!element) {
      return;
    }
    if (isReducedMotion || progress <= 0.02 || progress >= 0.98) {
      element.style.opacity = "0";
      return;
    }
    const edgeFade = Math.min(progress / 0.15, (1 - progress) / 0.15, 1);
    element.style.opacity = edgeFade.toFixed(3);
    element.style.transform = `translate3d(${(dx * progress).toFixed(1)}px, ${(dy * progress).toFixed(1)}px, 0)`;
  }

  function computeNodeState(progress, litStart, doneStart) {
    assert(Number.isFinite(progress) && progress >= 0 && progress <= 1, "node progress in 0..=1");
    assert(litStart >= 0 && litStart < doneStart && doneStart <= 1, "node thresholds ordered");
    if (progress >= doneStart) {
      return NODE_STATE.DONE;
    }
    if (progress >= litStart) {
      return NODE_STATE.LIT;
    }
    return NODE_STATE.IDLE;
  }

  function applyNodeState(nodeElement, state) {
    assert(
      state === NODE_STATE.IDLE || state === NODE_STATE.LIT || state === NODE_STATE.DONE,
      `unknown SVG node state: ${String(state)}`
    );
    if (!nodeElement) {
      return;
    }
    assert(nodeElement instanceof SVGElement, "nodeElement must be an SVGElement");
    nodeElement.classList.toggle("is-lit", state === NODE_STATE.LIT);
    nodeElement.classList.toggle("is-done", state === NODE_STATE.DONE);
  }

  function renderTheaterProgress(rawProgress, forceRender) {
    assert(Number.isFinite(rawProgress), "theater rawProgress must be finite");
    const boundedRaw = clamp(rawProgress, 0, 1);
    if (!forceRender && theaterView.lastRawProgress === boundedRaw) {
      return;
    }
    theaterView.lastRawProgress = boundedRaw;

    const progress = clamp(boundedRaw / THEATER_SCRUB_END_RATIO, 0, 1);
    const phase = progress < 0.25 ? 0 : progress < 0.5 ? 1 : progress < 0.75 ? 2 : 3;
    assert(phase >= 0 && phase < PHASE_COUNT, "computed theater phase out of bounds");

    if (els.theaterProgress) {
      els.theaterProgress.style.transform = `scaleY(${Math.max(0.06, progress).toFixed(4)})`;
    }

    if (phase !== theaterView.lastPhase) {
      theaterView.lastPhase = phase;
      if (els.theater) {
        els.theater.setAttribute("data-phase", String(phase));
      }
      if (els.theaterStatus) {
        els.theaterStatus.textContent = THEATER_PHASES[phase].status;
      }
      for (let index = 0; index < els.beats.length; index += 1) {
        const beat = els.beats[index];
        const isActive = index === phase;
        beat.classList.toggle("is-active", isActive);
        beat.classList.toggle("is-past", index < phase);
        beat.setAttribute("aria-hidden", isActive ? "false" : "true");
      }
      for (let index = 0; index < els.phasePills.length; index += 1) {
        const pill = els.phasePills[index];
        const isActive = phasePillIndices[index] === phase;
        pill.classList.toggle("is-active", isActive);
        pill.setAttribute("aria-selected", isActive ? "true" : "false");
        pill.setAttribute("tabindex", isActive ? "0" : "-1");
      }
      for (let index = 0; index < els.traces.length; index += 1) {
        const line = els.traces[index];
        line.classList.toggle("is-active", index === phase);
        line.classList.toggle("is-done", index < phase);
      }
    }

    const wWebhook = rangeProgress(progress, 0.04, 0.24);
    const wLease = rangeProgress(progress, 0.24, 0.46);
    const wAttic = rangeProgress(progress, 0.46, 0.68);
    const wCheck = rangeProgress(progress, 0.72, 0.92);

    setWire(els.wires.webhook, wWebhook);
    setWire(els.wires.lease, wLease);
    setWire(els.wires.attic, wAttic);
    setWire(els.wires.check, wCheck);

    setPulse(els.pulses.webhook, wWebhook, 64, 0);
    setPulse(els.pulses.lease, wLease, 64, 0);
    setPulse(els.pulses.attic, wAttic, 0, 42);
    setPulse(els.pulses.check, wCheck, -64, 0);

    const { nodes } = els;
    applyNodeState(nodes.webhook, computeNodeState(progress, 0, 0.78));
    applyNodeState(nodes.server, computeNodeState(progress, 0.14, 0.82));
    applyNodeState(nodes.worker, computeNodeState(progress, 0.3, 0.84));
    applyNodeState(nodes.attic, computeNodeState(progress, 0.48, 0.86));
    applyNodeState(nodes.checkrun, computeNodeState(progress, 0.68, 0.84));

    let checkTitle = "Queued run";
    let checkSub = "checks.x86_64-linux";
    if (progress >= 0.84) {
      checkTitle = "15/15 checks green";
      checkSub = "conclusion: success · 7.3 min";
    } else if (progress >= 0.5) {
      checkTitle = "Building checks…";
      checkSub = "streaming logs over gRPC";
    } else if (progress >= 0.25) {
      checkTitle = "Evaluating flake…";
      checkSub = "ReportEvalJobs · 15 attrs";
    }
    if (checkTitle !== theaterView.lastCheckTitle && els.svgCheckTitle) {
      theaterView.lastCheckTitle = checkTitle;
      els.svgCheckTitle.textContent = checkTitle;
    }
    if (checkSub !== theaterView.lastCheckSub && els.svgCheckSub) {
      theaterView.lastCheckSub = checkSub;
      els.svgCheckSub.textContent = checkSub;
    }

    let memGiB = 0.18;
    if (progress < 0.25) {
      memGiB = 0.18 + rangeProgress(progress, 0, 0.25) * 0.24;
    } else if (progress < 0.5) {
      memGiB = 0.42 + rangeProgress(progress, 0.25, 0.5) * 1.16;
    } else if (progress < 0.78) {
      memGiB = 1.58 - rangeProgress(progress, 0.5, 0.78) * 0.34;
    } else {
      memGiB = 1.24 - rangeProgress(progress, 0.78, 1) * 0.92;
    }
    const memText = `${memGiB.toFixed(2)} / ${EVAL_MEMORY_LIMIT_GIB.toFixed(2)} GiB`;
    if (memText !== theaterView.lastMemText && els.svgMemReadout) {
      theaterView.lastMemText = memText;
      els.svgMemReadout.textContent = memText;
    }
    if (els.svgMemBar) {
      const memRatio = clamp(memGiB / EVAL_MEMORY_LIMIT_GIB, 0.05, 1);
      els.svgMemBar.style.transform = `scaleX(${memRatio.toFixed(3)})`;
    }

    const hitPct = Math.round(rangeProgress(progress, 0.42, 0.76) * 94);
    const hitText = `STORE HIT: ${hitPct}%`;
    if (hitText !== theaterView.lastHitText && els.cacheHitLabel) {
      theaterView.lastHitText = hitText;
      els.cacheHitLabel.textContent = hitText;
    }
    const cacheSub =
      progress >= 0.82 ? "main push · 0600 token" : `0.4 ms RTT · ${hitPct}% warm hit`;
    if (cacheSub !== theaterView.lastCacheSub && els.svgCacheSub) {
      theaterView.lastCacheSub = cacheSub;
      els.svgCacheSub.textContent = cacheSub;
    }

    const elapsedSeconds = Math.round(progress * GARIMPO_MEDIAN_SECONDS);
    const clockText = formatClockSeconds(elapsedSeconds);
    if (clockText !== theaterView.lastClockText && els.theaterClock) {
      theaterView.lastClockText = clockText;
      els.theaterClock.textContent = clockText;
    }

    for (let index = 0; index < els.drvItems.length; index += 1) {
      const { chip, stateEl } = els.drvItems[index];
      const spec = DERIVATION_SPECS[index];
      const evalAt = 0.26 + index * 0.022;
      let state = DRV_STATE.WAIT;
      if (progress >= spec.doneRatio) {
        state = spec.isCached ? DRV_STATE.HIT : DRV_STATE.OK;
      } else if (progress >= evalAt) {
        state = DRV_STATE.EVAL;
      }
      if (chip.getAttribute("data-state") !== state) {
        chip.setAttribute("data-state", state);
        if (stateEl) {
          stateEl.textContent = state;
        }
      }
    }
  }

  const raceView = {
    lastRawProgress: null,
    lastClockText: "",
    lastGarimpoText: "",
    lastGithubText: "",
    lastGithubPhase: "",
  };

  function renderRaceProgress(rawProgress, forceRender) {
    assert(Number.isFinite(rawProgress), "race rawProgress must be finite");
    const boundedRaw = clamp(rawProgress, 0, 1);
    if (!forceRender && raceView.lastRawProgress === boundedRaw) {
      return;
    }
    raceView.lastRawProgress = boundedRaw;

    const progress = clamp(boundedRaw / RACE_SCRUB_END_RATIO, 0, 1);
    const elapsedMinutes = progress * GITHUB_MEDIAN_MINUTES;
    const garimpoMinutes = Math.min(elapsedMinutes, GARIMPO_MEDIAN_MINUTES);
    assert(elapsedMinutes >= 0 && elapsedMinutes <= GITHUB_MEDIAN_MINUTES, "elapsedMinutes bound");

    const raceClockText = formatClockSeconds(elapsedMinutes * 60);
    if (raceClockText !== raceView.lastClockText && els.raceClock) {
      raceView.lastClockText = raceClockText;
      els.raceClock.textContent = raceClockText;
    }

    const garimpoScale = clamp(elapsedMinutes / GARIMPO_MEDIAN_MINUTES, 0.015, 1);
    const githubScale = clamp(elapsedMinutes / GITHUB_MEDIAN_MINUTES, 0.005, 1);
    if (els.barGarimpo) {
      els.barGarimpo.style.transform = `scaleX(${garimpoScale.toFixed(4)})`;
    }
    if (els.barGithub) {
      els.barGithub.style.transform = `scaleX(${githubScale.toFixed(4)})`;
    }

    const isGarimpoDone = elapsedMinutes >= GARIMPO_MEDIAN_MINUTES;
    if (els.laneGarimpo) {
      els.laneGarimpo.classList.toggle("is-finished", isGarimpoDone);
    }

    const garimpoText = `${garimpoMinutes.toFixed(1)} min`;
    if (garimpoText !== raceView.lastGarimpoText && els.garimpoTimer) {
      raceView.lastGarimpoText = garimpoText;
      els.garimpoTimer.textContent = garimpoText;
    }

    const githubText = `${elapsedMinutes.toFixed(1)} min`;
    if (githubText !== raceView.lastGithubText && els.githubTimer) {
      raceView.lastGithubText = githubText;
      els.githubTimer.textContent = githubText;
    }

    let githubPhase = "Provisioning cold VM…";
    if (elapsedMinutes >= 48.5) {
      githubPhase = "WAN NAR upload & teardown";
    } else if (elapsedMinutes >= 7.8) {
      githubPhase = "Cold Cargo & Nix derivation rebuilds";
    } else if (elapsedMinutes >= 2.2) {
      githubPhase = "WAN cache miss & fallback restore";
    }
    if (githubPhase !== raceView.lastGithubPhase && els.githubPhaseLive) {
      raceView.lastGithubPhase = githubPhase;
      els.githubPhaseLive.textContent = githubPhase;
    }

    if (els.raceVerdict) {
      els.raceVerdict.classList.toggle("is-dim", progress < 0.5);
    }
  }

  const layout = {
    viewportHeight: window.innerHeight || 800,
    docMaxScroll: 1,
    heroHeight: 800,
    theaterTop: 0,
    theaterSpan: 1,
    raceTop: 0,
    raceSpan: 1,
    sectionTops: [],
  };

  function documentTop(element, scrollY) {
    assert(element instanceof Element, "documentTop requires an Element");
    assert(Number.isFinite(scrollY), "documentTop scrollY must be finite");
    return element.getBoundingClientRect().top + scrollY;
  }

  function measureLayout() {
    const scrollY = window.scrollY || window.pageYOffset || 0;
    layout.viewportHeight = Math.max(1, window.innerHeight || 800);
    const docHeight = document.documentElement.scrollHeight;
    layout.docMaxScroll = Math.max(1, docHeight - layout.viewportHeight);
    assert(layout.viewportHeight >= 1, "viewportHeight must stay positive");
    assert(layout.docMaxScroll >= 1, "docMaxScroll must stay positive");

    if (els.hero) {
      layout.heroHeight = Math.max(1, els.hero.offsetHeight);
    }
    if (els.theater) {
      layout.theaterTop = documentTop(els.theater, scrollY);
      layout.theaterSpan = Math.max(1, els.theater.offsetHeight - layout.viewportHeight);
    }
    if (els.race) {
      layout.raceTop = documentTop(els.race, scrollY);
      layout.raceSpan = Math.max(1, els.race.offsetHeight - layout.viewportHeight);
    }

    layout.sectionTops = els.railItems
      .map((item) => {
        const id = item.getAttribute("data-rail");
        const target = id ? document.getElementById(id) : null;
        return { item, top: target ? documentTop(target, scrollY) : 0 };
      })
      .sort((a, b) => a.top - b.top);
  }

  let scrollTickScheduled = false;

  function applyScrollFrame() {
    scrollTickScheduled = false;
    const scrollY = Math.max(0, window.scrollY || window.pageYOffset || 0);
    assert(Number.isFinite(scrollY), "scrollY must be finite");
    assert(layout.docMaxScroll >= 1, "docMaxScroll must be initialized");
    mineralState.scrollOffset = scrollY;

    if (els.globalProgress) {
      const globalProgress = clamp(scrollY / layout.docMaxScroll, 0, 1);
      els.globalProgress.style.transform = `scaleX(${globalProgress.toFixed(4)})`;
    }

    let activeRailItem = layout.sectionTops.length > 0 ? layout.sectionTops[0].item : null;
    const probe = scrollY + layout.viewportHeight * 0.35;
    for (let index = 0; index < layout.sectionTops.length; index += 1) {
      if (probe >= layout.sectionTops[index].top) {
        activeRailItem = layout.sectionTops[index].item;
      }
    }
    for (let index = 0; index < els.railItems.length; index += 1) {
      const item = els.railItems[index];
      const isActive = item === activeRailItem;
      item.classList.toggle("is-active", isActive);
      if (isActive) {
        item.setAttribute("aria-current", "location");
      } else {
        item.removeAttribute("aria-current");
      }
    }

    if (els.heroStage) {
      if (isReducedMotion) {
        els.heroStage.style.transform = "";
        els.heroStage.style.opacity = "";
      } else {
        const heroProgress = clamp(scrollY / (layout.heroHeight * 0.85), 0, 1);
        const scale = 1 - heroProgress * 0.045;
        const translateY = -heroProgress * 38;
        const opacity = 1 - heroProgress * 0.82;
        els.heroStage.style.transform = `translate3d(0, ${translateY.toFixed(1)}px, 0) scale(${scale.toFixed(4)})`;
        els.heroStage.style.opacity = opacity.toFixed(3);
      }
    }

    if (isStaticScrollMode()) {
      return;
    }

    const theaterProgress = clamp((scrollY - layout.theaterTop) / layout.theaterSpan, 0, 1);
    renderTheaterProgress(theaterProgress, false);

    const raceProgress = clamp((scrollY - layout.raceTop) / layout.raceSpan, 0, 1);
    renderRaceProgress(raceProgress, false);
  }

  function scheduleScrollFrame() {
    assert(typeof scrollTickScheduled === "boolean", "scrollTickScheduled must be boolean");
    if (!scrollTickScheduled) {
      scrollTickScheduled = true;
      window.requestAnimationFrame(applyScrollFrame);
    }
    assert(scrollTickScheduled === true, "scroll frame must be marked scheduled");
  }

  function activatePhaseTab(pillArrayIndex) {
    assert(
      Number.isInteger(pillArrayIndex) &&
        pillArrayIndex >= 0 &&
        pillArrayIndex < phasePillIndices.length,
      `phase tab index out of range: ${String(pillArrayIndex)}`
    );
    const phaseIndex = phasePillIndices[pillArrayIndex];
    assert(phaseIndex >= 0 && phaseIndex < PHASE_COUNT, "phaseIndex out of bounds");

    const targetRatio = THEATER_PHASES[phaseIndex].targetRatio;
    if (isStaticScrollMode()) {
      renderTheaterProgress(targetRatio, true);
      return;
    }
    const targetY = layout.theaterTop + targetRatio * layout.theaterSpan;
    window.scrollTo({ top: targetY, behavior: "smooth" });
  }

  bindTabList(els.phasePills, activatePhaseTab);

  const fleetMachineKeys = Object.keys(FLEET_MACHINES);
  const fleetVetoesByMachine = {};
  for (let index = 0; index < fleetMachineKeys.length; index += 1) {
    const machineKey = fleetMachineKeys[index];
    const machine = FLEET_MACHINES[machineKey];
    assert(
      machine.vetoes.length === VETO_COUNT && machine.initialVetoes.length === VETO_COUNT,
      `fleet machine ${machineKey} must define exactly ${VETO_COUNT} vetoes`
    );
    fleetVetoesByMachine[machineKey] = Array.from(machine.initialVetoes);
  }

  const fleetState = {
    activeMachine: "homelab-2",
    vetoes: fleetVetoesByMachine,
  };

  const fleetTabs = Array.from(document.querySelectorAll("[data-machine]"));
  const fleetTabKeys = fleetTabs.map((tab) =>
    parseClosedKeyAttribute(tab, "data-machine", FLEET_MACHINES)
  );
  const simSwitches = Array.from(document.querySelectorAll("[data-veto]"));
  assert(
    simSwitches.length === 0 || simSwitches.length === VETO_COUNT,
    `expected ${VETO_COUNT} gate simulator switches, found ${simSwitches.length}`
  );
  const simSwitchBindings = simSwitches.map((button) => ({
    button,
    vetoIndex: parseBoundedIndexAttribute(button, "data-veto", VETO_COUNT),
    titleEl: button.querySelector(".switch-title"),
    subEl: button.querySelector(".switch-sub"),
  }));

  const fleetEls = {
    stage: document.getElementById("fleet-stage"),
    pill: document.getElementById("fleet-gate-pill"),
    pillLabel: document.getElementById("fleet-gate-label"),
    moduleName: document.getElementById("fleet-module-name"),
    title: document.getElementById("fleet-node-title"),
    desc: document.getElementById("fleet-node-desc"),
    containment: document.getElementById("spec-containment"),
    store: document.getElementById("spec-store"),
    priority: document.getElementById("spec-priority"),
    role: document.getElementById("spec-role"),
    readout: document.getElementById("sim-readout"),
  };

  function applyGateState(gateState, readoutText) {
    assert(
      gateState === GATE_STATE.OPEN || gateState === GATE_STATE.VETOED,
      `unknown gate state: ${String(gateState)}`
    );
    assert(typeof readoutText === "string" && readoutText.length > 0, "readoutText non-empty");
    const isVetoed = gateState === GATE_STATE.VETOED;
    if (fleetEls.pill) {
      fleetEls.pill.classList.toggle("is-open", !isVetoed);
      fleetEls.pill.classList.toggle("is-vetoed", isVetoed);
    }
    if (fleetEls.pillLabel) {
      fleetEls.pillLabel.textContent = isVetoed
        ? "FAIL-CLOSED · WORKSTATION PROTECTED"
        : "LEASING JOBS · GATE OPEN";
    }
    if (fleetEls.readout) {
      fleetEls.readout.classList.toggle("is-vetoed", isVetoed);
      fleetEls.readout.textContent = readoutText;
    }
  }

  function renderFleet() {
    const key = fleetState.activeMachine;
    assert(
      Object.prototype.hasOwnProperty.call(FLEET_MACHINES, key),
      `unknown active fleet machine: ${String(key)}`
    );
    const data = FLEET_MACHINES[key];
    const activeVetoes = fleetState.vetoes[key];
    assert(activeVetoes.length === VETO_COUNT, "activeVetoes length must match VETO_COUNT");

    for (let index = 0; index < fleetTabs.length; index += 1) {
      const tab = fleetTabs[index];
      const isActive = fleetTabKeys[index] === key;
      tab.classList.toggle("is-active", isActive);
      tab.setAttribute("aria-selected", isActive ? "true" : "false");
      tab.setAttribute("tabindex", isActive ? "0" : "-1");
      if (isActive && fleetEls.stage) {
        fleetEls.stage.setAttribute("aria-labelledby", tab.id);
      }
    }

    if (fleetEls.moduleName) fleetEls.moduleName.textContent = data.module;
    if (fleetEls.title) fleetEls.title.textContent = data.title;
    if (fleetEls.desc) fleetEls.desc.textContent = data.desc;
    if (fleetEls.containment) fleetEls.containment.textContent = data.specs.containment;
    if (fleetEls.store) fleetEls.store.textContent = data.specs.store;
    if (fleetEls.priority) fleetEls.priority.textContent = data.specs.priority;
    if (fleetEls.role) fleetEls.role.textContent = data.specs.role;

    const trippedReasons = [];
    for (let index = 0; index < simSwitchBindings.length; index += 1) {
      const binding = simSwitchBindings[index];
      const spec = data.vetoes[binding.vetoIndex];
      const isTripped = activeVetoes[binding.vetoIndex] === true;
      binding.button.setAttribute("aria-pressed", isTripped ? "true" : "false");
      if (binding.titleEl) binding.titleEl.textContent = spec.title;
      if (binding.subEl) binding.subEl.textContent = spec.sub;
      if (isTripped) {
        trippedReasons.push(spec.reason);
      }
    }

    if (trippedReasons.length > 0) {
      applyGateState(GATE_STATE.VETOED, `gate_eval() -> DENY · ${trippedReasons[0]}`);
    } else {
      applyGateState(GATE_STATE.OPEN, data.openReadout);
    }
  }

  bindTabList(fleetTabs, (tabIndex) => {
    fleetState.activeMachine = fleetTabKeys[tabIndex];
    renderFleet();
  });

  for (let index = 0; index < simSwitchBindings.length; index += 1) {
    const { button, vetoIndex } = simSwitchBindings[index];
    button.addEventListener("click", () => {
      const key = fleetState.activeMachine;
      fleetState.vetoes[key][vetoIndex] = !fleetState.vetoes[key][vetoIndex];
      renderFleet();
    });
  }

  const wbTabs = Array.from(document.querySelectorAll("[data-wb]"));
  const wbTabKeys = wbTabs.map((tab) => parseClosedKeyAttribute(tab, "data-wb", WORKBENCH_KEYS));
  const wbPanels = Array.from(document.querySelectorAll("[data-wb-panel]"));
  const wbPanelKeys = wbPanels.map((panel) =>
    parseClosedKeyAttribute(panel, "data-wb-panel", WORKBENCH_KEYS)
  );
  const copySourcesByKey = new Map();
  const copySourceEls = Array.from(document.querySelectorAll("[data-copy-source]"));
  for (let index = 0; index < copySourceEls.length; index += 1) {
    const sourceEl = copySourceEls[index];
    const sourceKey = parseClosedKeyAttribute(sourceEl, "data-copy-source", WORKBENCH_KEYS);
    assert(!copySourcesByKey.has(sourceKey), `duplicate copy source key: ${sourceKey}`);
    copySourcesByKey.set(sourceKey, sourceEl);
  }

  const wbCopyBtn = document.getElementById("wb-copy-btn");
  const copyStatusEl = document.getElementById("copy-status");
  let activeWorkbench = WORKBENCH_KEYS.local;
  let statusAnnounceTimerId = null;

  const copyController = {
    state: COPY_STATE.IDLE,
    timerId: null,
    attemptSequence: 0,
  };

  function announceCopyStatus(message) {
    assert(typeof message === "string", "status message must be a string");
    assert(message.length > 0, "status message must not be empty");
    if (!copyStatusEl) {
      return;
    }
    if (statusAnnounceTimerId !== null) {
      window.clearTimeout(statusAnnounceTimerId);
      statusAnnounceTimerId = null;
    }
    copyStatusEl.textContent = "";
    statusAnnounceTimerId = window.setTimeout(() => {
      statusAnnounceTimerId = null;
      copyStatusEl.textContent = message;
    }, 0);
  }

  function transitionCopyState(nextState) {
    assert(
      Object.prototype.hasOwnProperty.call(COPY_LABELS, nextState),
      `unknown copy state: ${String(nextState)}`
    );
    if (copyController.timerId !== null) {
      window.clearTimeout(copyController.timerId);
      copyController.timerId = null;
    }
    copyController.state = nextState;
    if (wbCopyBtn) {
      wbCopyBtn.textContent = COPY_LABELS[nextState];
      if (nextState === COPY_STATE.COPIED) {
        wbCopyBtn.setAttribute("data-state", COPY_STATE.COPIED);
      } else {
        wbCopyBtn.removeAttribute("data-state");
      }
    }
    if (nextState !== COPY_STATE.IDLE) {
      assert(copyController.timerId === null, "copy timer must be cleared before scheduling");
      copyController.timerId = window.setTimeout(() => {
        copyController.timerId = null;
        transitionCopyState(COPY_STATE.IDLE);
      }, COPY_FEEDBACK_RESET_DELAY_MS);
    }
  }

  function selectWorkbench(key) {
    assert(
      Object.prototype.hasOwnProperty.call(WORKBENCH_KEYS, key),
      `unknown workbench key: ${String(key)}`
    );
    activeWorkbench = key;
    copyController.attemptSequence += 1;
    transitionCopyState(COPY_STATE.IDLE);

    for (let index = 0; index < wbTabs.length; index += 1) {
      const tab = wbTabs[index];
      const isActive = wbTabKeys[index] === key;
      tab.classList.toggle("is-active", isActive);
      tab.setAttribute("aria-selected", isActive ? "true" : "false");
      tab.setAttribute("tabindex", isActive ? "0" : "-1");
    }
    for (let index = 0; index < wbPanels.length; index += 1) {
      const panel = wbPanels[index];
      const isActive = wbPanelKeys[index] === key;
      panel.classList.toggle("is-active", isActive);
      panel.hidden = !isActive;
    }
  }

  bindTabList(wbTabs, (tabIndex) => {
    selectWorkbench(wbTabKeys[tabIndex]);
  });

  if (wbCopyBtn && navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
    wbCopyBtn.hidden = false;
    transitionCopyState(COPY_STATE.IDLE);

    wbCopyBtn.addEventListener("click", async () => {
      copyController.attemptSequence += 1;
      const attemptId = copyController.attemptSequence;
      assert(attemptId > 0, "copy attempt sequence must remain positive");

      const source = copySourcesByKey.get(activeWorkbench);
      const cleaned = source
        ? (source.textContent || "")
            .split("\n")
            .map((line) => line.replace(/^\$\s+/, ""))
            .join("\n")
            .trim()
        : "";

      if (cleaned.length === 0) {
        transitionCopyState(COPY_STATE.FAILED);
        announceCopyStatus("Unable to copy empty snippet.");
        return;
      }

      try {
        await navigator.clipboard.writeText(cleaned);
        if (attemptId !== copyController.attemptSequence) {
          return;
        }
        transitionCopyState(COPY_STATE.COPIED);
        announceCopyStatus("Copied command snippet to clipboard.");
      } catch (_error) {
        if (attemptId !== copyController.attemptSequence) {
          return;
        }
        transitionCopyState(COPY_STATE.FAILED);
        announceCopyStatus("Unable to copy snippet automatically.");
      }
    });
  }

  function syncPresentationMode() {
    isReducedMotion = reducedMotionQuery.matches;
    isShortViewport = shortViewportQuery.matches;
    assert(typeof isReducedMotion === "boolean", "isReducedMotion must remain boolean");
    assert(typeof isShortViewport === "boolean", "isShortViewport must remain boolean");

    measureLayout();

    if (isReducedMotion) {
      stopMineralLoop();
      drawMineralFrame(0, 0, true);
      for (let index = 0; index < els.revealRows.length; index += 1) {
        els.revealRows[index].classList.add("is-visible");
      }
    } else if (canRunMineralLoop()) {
      startMineralLoop();
    }

    if (isStaticScrollMode()) {
      const targetPhase = theaterView.lastPhase !== null ? theaterView.lastPhase : PHASE_COUNT - 1;
      renderTheaterProgress(THEATER_PHASES[targetPhase].targetRatio, true);
      renderRaceProgress(1, true);
      applyScrollFrame();
    } else {
      theaterView.lastRawProgress = null;
      raceView.lastRawProgress = null;
      applyScrollFrame();
    }
  }

  if (typeof IntersectionObserver === "function") {
    if (els.hero) {
      const heroObserver = new IntersectionObserver(
        (entries) => {
          mineralState.heroVisible = Boolean(entries[0] && entries[0].isIntersecting);
          if (canRunMineralLoop()) {
            startMineralLoop();
          } else {
            stopMineralLoop();
          }
        },
        { threshold: 0.01 }
      );
      heroObserver.observe(els.hero);
    }

    const rowObserver = new IntersectionObserver(
      (entries, observer) => {
        for (let index = 0; index < entries.length; index += 1) {
          if (entries[index].isIntersecting) {
            entries[index].target.classList.add("is-visible");
            observer.unobserve(entries[index].target);
          }
        }
      },
      { rootMargin: "0px 0px -8% 0px", threshold: 0.08 }
    );
    for (let index = 0; index < els.revealRows.length; index += 1) {
      rowObserver.observe(els.revealRows[index]);
    }
  } else {
    for (let index = 0; index < els.revealRows.length; index += 1) {
      els.revealRows[index].classList.add("is-visible");
    }
  }

  let resizeTimerId = null;
  window.addEventListener(
    "resize",
    () => {
      if (resizeTimerId !== null) {
        window.clearTimeout(resizeTimerId);
      }
      resizeTimerId = window.setTimeout(() => {
        resizeTimerId = null;
        resizeMineralCanvas();
        measureLayout();
        scheduleScrollFrame();
      }, RESIZE_DEBOUNCE_DELAY_MS);
    },
    { passive: true }
  );

  document.addEventListener("visibilitychange", () => {
    if (canRunMineralLoop()) {
      startMineralLoop();
    } else {
      stopMineralLoop();
    }
  });

  window.addEventListener("scroll", scheduleScrollFrame, { passive: true });
  window.addEventListener(
    "load",
    () => {
      measureLayout();
      scheduleScrollFrame();
    },
    { once: true }
  );

  if (document.fonts && document.fonts.ready && typeof document.fonts.ready.then === "function") {
    document.fonts.ready.then(() => {
      measureLayout();
      scheduleScrollFrame();
    });
  }

  if (typeof reducedMotionQuery.addEventListener === "function") {
    reducedMotionQuery.addEventListener("change", syncPresentationMode);
  }
  if (typeof shortViewportQuery.addEventListener === "function") {
    shortViewportQuery.addEventListener("change", syncPresentationMode);
  }

  renderFleet();
  resizeMineralCanvas();
  syncPresentationMode();
})();
