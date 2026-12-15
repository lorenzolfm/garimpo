(() => {
  "use strict";

  document.documentElement.classList.remove("no-js");

  const clamp = (value, min, max) => Math.min(max, Math.max(min, value));
  const rangeProgress = (value, start, end) => clamp((value - start) / (end - start), 0, 1);

  const reducedMotionQuery = window.matchMedia("(prefers-reduced-motion: reduce)");
  let isReducedMotion = reducedMotionQuery.matches;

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
    drvChips: Array.from(document.querySelectorAll("[data-drv]")),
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

  function formatClockSeconds(totalSeconds) {
    const clamped = Math.max(0, Math.round(totalSeconds));
    const mins = Math.floor(clamped / 60);
    const secs = clamped % 60;
    return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  }

  /* ========================================================================
     HERO MINERAL-GRAIN CANVAS (SUBTLE FACETED GOLD VEIN FIELD)
     ======================================================================== */

  const mineralState = {
    ctx: null,
    width: 0,
    height: 0,
    dpr: 1,
    particles: [],
    rafId: null,
    heroVisible: true,
    scrollOffset: 0,
  };

  function seedParticles(width, height) {
    const count = width < 640 ? 28 : 54;
    const particles = [];
    for (let i = 0; i < count; i += 1) {
      const seed = (i + 1) * 9301 + 49297;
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
        isGold: i % 3 === 0,
        phase: randA * Math.PI * 2,
      });
    }
    mineralState.particles = particles;
  }

  function resizeMineralCanvas() {
    const canvas = els.mineralCanvas;
    if (!canvas || !els.hero) {
      return;
    }
    const rect = els.hero.getBoundingClientRect();
    mineralState.dpr = Math.min(window.devicePixelRatio || 1, 2);
    mineralState.width = Math.max(1, Math.floor(rect.width));
    mineralState.height = Math.max(1, Math.floor(rect.height));
    canvas.width = Math.floor(mineralState.width * mineralState.dpr);
    canvas.height = Math.floor(mineralState.height * mineralState.dpr);
    mineralState.ctx = canvas.getContext("2d");
    seedParticles(mineralState.width, mineralState.height);
    drawMineralFrame(0, true);
  }

  function drawMineralFrame(timeMs, isStatic) {
    const ctx = mineralState.ctx;
    if (!ctx) {
      return;
    }
    const { width, height, dpr, particles, scrollOffset } = mineralState;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);

    ctx.lineWidth = 1;
    for (let i = 0; i < 4; i += 1) {
      const baseY = height * (0.2 + i * 0.18) - scrollOffset * (0.04 + i * 0.015);
      ctx.beginPath();
      ctx.strokeStyle = i === 1 ? "rgba(235, 178, 68, 0.09)" : "rgba(242, 237, 227, 0.035)";
      const steps = 8;
      for (let s = 0; s <= steps; s += 1) {
        const px = (width / steps) * s;
        const wave = Math.sin(s * 0.9 + i * 1.4 + (isStatic ? 0 : timeMs * 0.00025)) * 18;
        if (s === 0) {
          ctx.moveTo(px, baseY + wave);
        } else {
          ctx.lineTo(px, baseY + wave);
        }
      }
      ctx.stroke();
    }

    for (let i = 0; i < particles.length; i += 1) {
      const p = particles[i];
      if (!isStatic) {
        p.x += p.speedX;
        p.y += p.speedY;
        if (p.x > width + 16) p.x = -16;
        if (p.y < -16) p.y = height + 16;
        if (p.y > height + 16) p.y = -16;
      }

      const drawY = p.y - scrollOffset * 0.16 * p.depth;
      const shimmer = isStatic ? 0.65 : 0.45 + 0.55 * Math.sin(timeMs * 0.0014 + p.phase);

      ctx.save();
      ctx.translate(p.x, drawY);
      ctx.rotate(Math.PI / 4);
      if (p.isGold) {
        ctx.fillStyle = `rgba(235, 178, 68, ${(0.12 + shimmer * 0.24).toFixed(3)})`;
      } else {
        ctx.fillStyle = `rgba(242, 237, 227, ${(0.05 + shimmer * 0.1).toFixed(3)})`;
      }
      ctx.fillRect(-p.size * 0.5, -p.size * 0.5, p.size, p.size);
      ctx.restore();
    }
  }

  function startMineralLoop() {
    if (isReducedMotion || !mineralState.heroVisible || mineralState.rafId !== null) {
      return;
    }
    const loop = (now) => {
      if (isReducedMotion || !mineralState.heroVisible) {
        mineralState.rafId = null;
        return;
      }
      drawMineralFrame(now, false);
      mineralState.rafId = window.requestAnimationFrame(loop);
    };
    mineralState.rafId = window.requestAnimationFrame(loop);
  }

  function stopMineralLoop() {
    if (mineralState.rafId !== null) {
      window.cancelAnimationFrame(mineralState.rafId);
      mineralState.rafId = null;
    }
  }

  /* ========================================================================
     ACT I: THEATER STATE RENDERER (SCRUBBED & DISCRETE PHASE SUPPORT)
     ======================================================================== */

  const PHASE_STATUS = ["INGESTING", "LEASING + EVAL", "WARM STORE BUILD", "CHECK RUN GREEN"];
  const DRV_THRESHOLDS = [0.44, 0.48, 0.51, 0.55, 0.59, 0.63, 0.67, 0.71];
  const DRV_IS_CACHED = [true, true, true, true, false, false, true, true];

  let lastTheaterPhase = -1;
  let lastClockStr = "";
  let lastMemStr = "";
  let lastHitStr = "";

  function setWire(el, progress) {
    if (!el) return;
    el.style.strokeDashoffset = String((1 - clamp(progress, 0, 1)) * 100);
  }

  function setPulse(el, progress, dx, dy) {
    if (!el) return;
    if (isReducedMotion || progress <= 0.02 || progress >= 0.98) {
      el.style.opacity = "0";
      return;
    }
    const edgeFade = Math.min(progress / 0.15, (1 - progress) / 0.15, 1);
    el.style.opacity = edgeFade.toFixed(3);
    el.style.transform = `translate3d(${(dx * progress).toFixed(1)}px, ${(dy * progress).toFixed(1)}px, 0)`;
  }

  function renderTheaterProgress(rawP) {
    const progress = clamp(rawP / 0.88, 0, 1);
    const phase = progress < 0.25 ? 0 : progress < 0.5 ? 1 : progress < 0.75 ? 2 : 3;

    if (els.theaterProgress) {
      els.theaterProgress.style.transform = `scaleY(${Math.max(0.06, progress).toFixed(4)})`;
    }

    if (phase !== lastTheaterPhase) {
      lastTheaterPhase = phase;
      if (els.theater) {
        els.theater.setAttribute("data-phase", String(phase));
      }
      if (els.theaterStatus) {
        els.theaterStatus.textContent = PHASE_STATUS[phase];
      }
      for (let i = 0; i < els.beats.length; i += 1) {
        const beat = els.beats[i];
        beat.classList.toggle("is-active", i === phase);
        beat.classList.toggle("is-past", i < phase);
      }
      for (let i = 0; i < els.phasePills.length; i += 1) {
        const pill = els.phasePills[i];
        const active = i === phase;
        pill.classList.toggle("is-active", active);
        pill.setAttribute("aria-selected", active ? "true" : "false");
      }
      for (let i = 0; i < els.traces.length; i += 1) {
        const line = els.traces[i];
        line.classList.toggle("is-active", i === phase);
        line.classList.toggle("is-done", i < phase);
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
    if (nodes.webhook) {
      nodes.webhook.classList.toggle("is-lit", progress < 0.78);
      nodes.webhook.classList.toggle("is-done", progress >= 0.78);
    }
    if (nodes.server) {
      nodes.server.classList.toggle("is-lit", progress >= 0.14 && progress < 0.82);
      nodes.server.classList.toggle("is-done", progress >= 0.82);
    }
    if (nodes.worker) {
      nodes.worker.classList.toggle("is-lit", progress >= 0.3 && progress < 0.84);
      nodes.worker.classList.toggle("is-done", progress >= 0.84);
    }
    if (nodes.attic) {
      nodes.attic.classList.toggle("is-lit", progress >= 0.48 && progress < 0.86);
      nodes.attic.classList.toggle("is-done", progress >= 0.86);
    }
    if (nodes.checkrun) {
      nodes.checkrun.classList.toggle("is-lit", progress >= 0.68 && progress < 0.84);
      nodes.checkrun.classList.toggle("is-done", progress >= 0.84);
    }

    if (els.svgCheckTitle && els.svgCheckSub) {
      if (progress >= 0.84) {
        els.svgCheckTitle.textContent = "15/15 checks green";
        els.svgCheckSub.textContent = "conclusion: success · 7.3 min";
      } else if (progress >= 0.5) {
        els.svgCheckTitle.textContent = "Building checks…";
        els.svgCheckSub.textContent = "streaming logs over gRPC";
      } else if (progress >= 0.25) {
        els.svgCheckTitle.textContent = "Evaluating flake…";
        els.svgCheckSub.textContent = "ReportEvalJobs · 15 attrs";
      } else {
        els.svgCheckTitle.textContent = "Queued run";
        els.svgCheckSub.textContent = "checks.x86_64-linux";
      }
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
    const memStr = `${memGiB.toFixed(2)} / 2.00 GiB`;
    if (memStr !== lastMemStr && els.svgMemReadout) {
      lastMemStr = memStr;
      els.svgMemReadout.textContent = memStr;
    }
    if (els.svgMemBar) {
      els.svgMemBar.style.transform = `scaleX(${clamp(memGiB / 2.0, 0.05, 1).toFixed(3)})`;
    }

    const hitPct = Math.round(rangeProgress(progress, 0.42, 0.76) * 94);
    const hitStr = `STORE HIT: ${hitPct}%`;
    if (hitStr !== lastHitStr && els.cacheHitLabel) {
      lastHitStr = hitStr;
      els.cacheHitLabel.textContent = hitStr;
    }
    if (els.svgCacheSub) {
      els.svgCacheSub.textContent =
        progress >= 0.82
          ? "main push · 0600 token"
          : `0.4 ms RTT · ${hitPct}% warm hit`;
    }

    const elapsedSec = Math.round(progress * 438);
    const clockStr = formatClockSeconds(elapsedSec);
    if (clockStr !== lastClockStr && els.theaterClock) {
      lastClockStr = clockStr;
      els.theaterClock.textContent = clockStr;
    }

    for (let i = 0; i < els.drvChips.length; i += 1) {
      const chip = els.drvChips[i];
      const stateEl = chip.querySelector(".drv-state");
      const doneAt = DRV_THRESHOLDS[i];
      const evalAt = 0.26 + i * 0.022;
      let state = "wait";
      if (progress >= doneAt) {
        state = DRV_IS_CACHED[i] ? "hit" : "ok";
      } else if (progress >= evalAt) {
        state = "eval";
      }
      if (chip.getAttribute("data-state") !== state) {
        chip.setAttribute("data-state", state);
        if (stateEl) {
          stateEl.textContent = state;
        }
      }
    }
  }

  /* ========================================================================
     ACT II: 7.3 MIN VS 56 MIN RACE SCRUBBER
     ======================================================================== */

  let lastRaceClock = "";
  let lastGarimpoStr = "";
  let lastGithubStr = "";
  let lastGithubPhase = "";

  function renderRaceProgress(rawP) {
    const progress = clamp(rawP / 0.86, 0, 1);
    const elapsedMin = progress * 56.0;
    const garimpoMin = Math.min(elapsedMin, 7.3);

    const raceClockStr = formatClockSeconds(elapsedMin * 60);
    if (raceClockStr !== lastRaceClock && els.raceClock) {
      lastRaceClock = raceClockStr;
      els.raceClock.textContent = raceClockStr;
    }

    const garimpoScale = clamp(elapsedMin / 7.3, 0.015, 1);
    const githubScale = clamp(elapsedMin / 56.0, 0.005, 1);
    if (els.barGarimpo) {
      els.barGarimpo.style.transform = `scaleX(${garimpoScale.toFixed(4)})`;
    }
    if (els.barGithub) {
      els.barGithub.style.transform = `scaleX(${githubScale.toFixed(4)})`;
    }

    const garimpoDone = elapsedMin >= 7.3;
    if (els.laneGarimpo) {
      els.laneGarimpo.classList.toggle("is-finished", garimpoDone);
    }

    const garimpoStr = `${garimpoMin.toFixed(1)} min`;
    if (garimpoStr !== lastGarimpoStr && els.garimpoTimer) {
      lastGarimpoStr = garimpoStr;
      els.garimpoTimer.textContent = garimpoStr;
    }

    const githubStr = `${elapsedMin.toFixed(1)} min`;
    if (githubStr !== lastGithubStr && els.githubTimer) {
      lastGithubStr = githubStr;
      els.githubTimer.textContent = githubStr;
    }

    let ghPhase = "Provisioning cold VM…";
    if (elapsedMin >= 48.5) {
      ghPhase = "WAN NAR upload & teardown";
    } else if (elapsedMin >= 7.8) {
      ghPhase = "Cold Cargo & Nix derivation rebuilds";
    } else if (elapsedMin >= 2.2) {
      ghPhase = "WAN cache miss & fallback restore";
    }
    if (ghPhase !== lastGithubPhase && els.githubPhaseLive) {
      lastGithubPhase = ghPhase;
      els.githubPhaseLive.textContent = ghPhase;
    }

    if (els.raceVerdict) {
      els.raceVerdict.classList.toggle("is-dim", progress < 0.5);
    }
  }

  /* ========================================================================
     CACHED LAYOUT METRICS + 60FPS SCROLL CHOREOGRAPHER
     ======================================================================== */

  const layout = {
    vh: window.innerHeight || 800,
    docMaxScroll: 1,
    heroHeight: 800,
    theaterTop: 0,
    theaterSpan: 1,
    raceTop: 0,
    raceSpan: 1,
    sectionTops: [],
  };

  function measureLayout() {
    layout.vh = window.innerHeight || 800;
    const docHeight = document.documentElement.scrollHeight;
    layout.docMaxScroll = Math.max(1, docHeight - layout.vh);

    if (els.hero) {
      layout.heroHeight = Math.max(1, els.hero.offsetHeight);
    }
    if (els.theater) {
      layout.theaterTop = els.theater.offsetTop;
      layout.theaterSpan = Math.max(1, els.theater.offsetHeight - layout.vh);
    }
    if (els.race) {
      layout.raceTop = els.race.offsetTop;
      layout.raceSpan = Math.max(1, els.race.offsetHeight - layout.vh);
    }

    layout.sectionTops = els.railItems
      .map((item) => {
        const id = item.getAttribute("data-rail");
        const target = id ? document.getElementById(id) : null;
        return { item, top: target ? target.offsetTop : 0 };
      })
      .sort((a, b) => a.top - b.top);
  }

  let scrollTickScheduled = false;

  function applyScrollFrame() {
    scrollTickScheduled = false;
    const y = window.scrollY || window.pageYOffset || 0;
    mineralState.scrollOffset = y;

    if (els.globalProgress) {
      const globalP = clamp(y / layout.docMaxScroll, 0, 1);
      els.globalProgress.style.transform = `scaleX(${globalP.toFixed(4)})`;
    }

    let activeRailItem = layout.sectionTops.length > 0 ? layout.sectionTops[0].item : null;
    const probe = y + layout.vh * 0.35;
    for (let i = 0; i < layout.sectionTops.length; i += 1) {
      if (probe >= layout.sectionTops[i].top) {
        activeRailItem = layout.sectionTops[i].item;
      }
    }
    for (let i = 0; i < els.railItems.length; i += 1) {
      els.railItems[i].classList.toggle("is-active", els.railItems[i] === activeRailItem);
    }

    if (isReducedMotion) {
      if (els.heroStage) {
        els.heroStage.style.transform = "";
        els.heroStage.style.opacity = "";
      }
      return;
    }

    if (els.heroStage) {
      const heroP = clamp(y / (layout.heroHeight * 0.85), 0, 1);
      const scale = 1 - heroP * 0.045;
      const translateY = -heroP * 38;
      const opacity = 1 - heroP * 0.82;
      els.heroStage.style.transform = `translate3d(0, ${translateY.toFixed(1)}px, 0) scale(${scale.toFixed(4)})`;
      els.heroStage.style.opacity = opacity.toFixed(3);
    }

    const pTheater = clamp((y - layout.theaterTop) / layout.theaterSpan, 0, 1);
    renderTheaterProgress(pTheater);

    const pRace = clamp((y - layout.raceTop) / layout.raceSpan, 0, 1);
    renderRaceProgress(pRace);
  }

  function scheduleScrollFrame() {
    if (!scrollTickScheduled) {
      scrollTickScheduled = true;
      window.requestAnimationFrame(applyScrollFrame);
    }
  }

  /* ========================================================================
     INTERACTIVE PHASE TABS (SCROLL JUMP OR DIRECT SWITCH IN REDUCED MOTION)
     ======================================================================== */

  const PHASE_TARGETS = [0.1, 0.34, 0.58, 0.92];

  function activatePhaseTab(phaseIndex) {
    const idx = clamp(phaseIndex, 0, 3);
    if (isReducedMotion) {
      renderTheaterProgress(PHASE_TARGETS[idx]);
      return;
    }
    const targetY = layout.theaterTop + PHASE_TARGETS[idx] * layout.theaterSpan;
    window.scrollTo({ top: targetY, behavior: "smooth" });
  }

  for (let i = 0; i < els.phasePills.length; i += 1) {
    const pill = els.phasePills[i];
    pill.addEventListener("click", () => {
      activatePhaseTab(Number(pill.getAttribute("data-phase-jump")));
    });
    pill.addEventListener("keydown", (event) => {
      if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
        event.preventDefault();
        const delta = event.key === "ArrowRight" ? 1 : -1;
        const next = (i + delta + els.phasePills.length) % els.phasePills.length;
        els.phasePills[next].focus();
        activatePhaseTab(next);
      }
    });
  }

  /* ========================================================================
     ACT III: FLEET SELECTOR & FAIL-CLOSED AVAILABILITY GATE SIMULATOR
     ======================================================================== */

  const FLEET_DATA = {
    "homelab-2": {
      module: "garimpo-worker OCI · Kubernetes",
      title: "homelab-2 — Primary 24/7 CI & Attic Host",
      desc: "Runs directly beside the LAN Attic NVMe cache (100 GiB PVC) over a persistent /nix/store. Serves PR checks around the clock at normal scheduling priority without disturbing your workstation.",
      specs: {
        containment: "Non-root OCI (uid 65532)",
        store: "Shared persistent /nix/store",
        priority: "Always-on normal scheduling",
        role: "PR checks + LAN Attic push",
      },
      vetoes: [
        {
          title: "Inhibitor file present",
          sub: "/run/garimpo-worker/inhibit",
          reason: "INHIBITOR_PRESENT · operator hold file detected",
        },
        {
          title: "Eval ceiling exceeded",
          sub: "workers × max_memory > 2048 MiB",
          reason: "MEMORY_BUDGET_GUARD · refusing unbounded nix-eval-jobs",
        },
        {
          title: "Maintenance drain active",
          sub: "worker paused via garimpo-web",
          reason: "WORKER_DRAINING · finishing active lease, halting new claims",
        },
      ],
      openReadout: "gate_eval() -> ALLOW · polling LeaseJob every 1.0s (adaptive backoff)",
    },
    nixos: {
      module: "nixosModules.garimpo-worker · cgroup v2",
      title: "nixos — Ryzen 9 9950X Off-Hours Overflow",
      desc: "16 cores / 32 threads and 60 GiB RAM stay completely untouched during work and gaming. Joins overnight libFuzzer and cargo-mutants sweeps only when every fail-closed Linux gate clears.",
      specs: {
        containment: "Dedicated user + cgroup v2 bounds",
        store: "Host nix-daemon + NVMe",
        priority: "Idle CPU/IO weight + off-hours only",
        role: "Overnight fuzzing & mutants",
      },
      vetoes: [
        {
          title: "Work hours window (09:00–19:00)",
          sub: "availabilityGate.allowedHours",
          reason: "OUTSIDE_WINDOW · workstation reserved for interactive use",
        },
        {
          title: "GPU or game process active",
          sub: "DRI client / vetoedProcess match",
          reason: "GPU_VETO · interactive graphics client detected on host",
        },
        {
          title: "Systemd conflict unit running",
          sub: "availabilityGate.conflictUnits",
          reason: "CONFLICT_UNIT · systemd unit veto tripped fail-closed",
        },
      ],
      openReadout: "gate_eval() -> ALLOW · off-hours cgroup v2 idle worker leasing batch jobs",
    },
    macbook: {
      module: "darwinModules.garimpo-worker · launchd QoS",
      title: "macbook — Apple Silicon Multi-Arch Builder",
      desc: "Handles native aarch64-darwin and linux-builder aarch64-linux checks strictly in Background QoS when plugged into AC power and idle. Unplug the charger or tap a key and leasing stops immediately.",
      specs: {
        containment: "launchd Background QoS user agent",
        store: "Local APFS /nix/store + linux-builder",
        priority: "Background I/O & CPU throttling",
        role: "aarch64-darwin & cross builds",
      },
      vetoes: [
        {
          title: "Running on battery (off AC)",
          sub: "pmset -g batt != AC Power",
          reason: "BATTERY_POWER · refusing CI builds off AC adapter",
        },
        {
          title: "User active (HID idle < 15m)",
          sub: "IOHIDSystem HIDIdleTime",
          reason: "HID_ACTIVE · keyboard/trackpad activity protects foreground feel",
        },
        {
          title: "Inhibitor file present",
          sub: "/var/run/garimpo-worker/inhibit",
          reason: "INHIBITOR_PRESENT · manual workstation hold active",
        },
      ],
      openReadout: "gate_eval() -> ALLOW · AC power + HID idle verified, ready for darwin leases",
    },
  };

  const fleetState = {
    activeMachine: "homelab-2",
    vetoes: {
      "homelab-2": [false, false, false],
      nixos: [true, false, false],
      macbook: [false, false, false],
    },
  };

  const fleetTabs = Array.from(document.querySelectorAll("[data-machine]"));
  const simSwitches = Array.from(document.querySelectorAll("[data-veto]"));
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

  function renderFleet() {
    const key = fleetState.activeMachine;
    const data = FLEET_DATA[key];
    const activeVetoes = fleetState.vetoes[key];
    if (!data) return;

    for (let i = 0; i < fleetTabs.length; i += 1) {
      const tab = fleetTabs[i];
      const isActive = tab.getAttribute("data-machine") === key;
      tab.classList.toggle("is-active", isActive);
      tab.setAttribute("aria-selected", isActive ? "true" : "false");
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
    for (let i = 0; i < simSwitches.length; i += 1) {
      const btn = simSwitches[i];
      const spec = data.vetoes[i];
      const isTripped = Boolean(activeVetoes[i]);
      btn.setAttribute("aria-pressed", isTripped ? "true" : "false");
      const titleEl = btn.querySelector(".switch-title");
      const subEl = btn.querySelector(".switch-sub");
      if (titleEl) titleEl.textContent = spec.title;
      if (subEl) subEl.textContent = spec.sub;
      if (isTripped) {
        trippedReasons.push(spec.reason);
      }
    }

    const isVetoed = trippedReasons.length > 0;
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
      fleetEls.readout.textContent = isVetoed
        ? `gate_eval() -> DENY · ${trippedReasons[0]}`
        : data.openReadout;
    }
  }

  for (let i = 0; i < fleetTabs.length; i += 1) {
    const tab = fleetTabs[i];
    tab.addEventListener("click", () => {
      fleetState.activeMachine = tab.getAttribute("data-machine") || "homelab-2";
      renderFleet();
    });
    tab.addEventListener("keydown", (event) => {
      if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
        event.preventDefault();
        const delta = event.key === "ArrowRight" ? 1 : -1;
        const next = (i + delta + fleetTabs.length) % fleetTabs.length;
        fleetTabs[next].focus();
        fleetState.activeMachine = fleetTabs[next].getAttribute("data-machine") || "homelab-2";
        renderFleet();
      }
    });
  }

  for (let i = 0; i < simSwitches.length; i += 1) {
    simSwitches[i].addEventListener("click", () => {
      const idx = Number(simSwitches[i].getAttribute("data-veto"));
      const key = fleetState.activeMachine;
      fleetState.vetoes[key][idx] = !fleetState.vetoes[key][idx];
      renderFleet();
    });
  }

  /* ========================================================================
     ACT V: INTERACTIVE WORKBENCH TABS & CLIPBOARD COPY
     ======================================================================== */

  const wbTabs = Array.from(document.querySelectorAll("[data-wb]"));
  const wbPanels = Array.from(document.querySelectorAll("[data-wb-panel]"));
  const wbCopyBtn = document.getElementById("wb-copy-btn");
  const copyStatusEl = document.getElementById("copy-status");
  let activeWorkbench = "local";
  let copyResetTimer = null;

  function selectWorkbench(key) {
    activeWorkbench = key;
    for (let i = 0; i < wbTabs.length; i += 1) {
      const tab = wbTabs[i];
      const active = tab.getAttribute("data-wb") === key;
      tab.classList.toggle("is-active", active);
      tab.setAttribute("aria-selected", active ? "true" : "false");
    }
    for (let i = 0; i < wbPanels.length; i += 1) {
      const panel = wbPanels[i];
      const active = panel.getAttribute("data-wb-panel") === key;
      panel.classList.toggle("is-active", active);
      panel.hidden = !active;
    }
  }

  for (let i = 0; i < wbTabs.length; i += 1) {
    const tab = wbTabs[i];
    tab.addEventListener("click", () => {
      selectWorkbench(tab.getAttribute("data-wb") || "local");
    });
    tab.addEventListener("keydown", (event) => {
      if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
        event.preventDefault();
        const delta = event.key === "ArrowRight" ? 1 : -1;
        const next = (i + delta + wbTabs.length) % wbTabs.length;
        wbTabs[next].focus();
        selectWorkbench(wbTabs[next].getAttribute("data-wb") || "local");
      }
    });
  }

  if (wbCopyBtn) {
    if (!navigator.clipboard || typeof navigator.clipboard.writeText !== "function") {
      wbCopyBtn.hidden = true;
    } else {
      wbCopyBtn.addEventListener("click", async () => {
        const source = document.querySelector(`[data-copy-source="${activeWorkbench}"]`);
        if (!source) return;
        const cleaned = (source.textContent || "")
          .split("\n")
          .map((line) => line.replace(/^\$\s+/, ""))
          .join("\n")
          .trim();
        if (!cleaned) return;

        if (copyResetTimer !== null) {
          window.clearTimeout(copyResetTimer);
          copyResetTimer = null;
        }
        try {
          await navigator.clipboard.writeText(cleaned);
          wbCopyBtn.textContent = "Copied";
          wbCopyBtn.setAttribute("data-state", "copied");
          if (copyStatusEl) copyStatusEl.textContent = "Copied command snippet to clipboard.";
        } catch (_err) {
          wbCopyBtn.textContent = "Failed";
          wbCopyBtn.removeAttribute("data-state");
          if (copyStatusEl) copyStatusEl.textContent = "Unable to copy snippet automatically.";
        }
        copyResetTimer = window.setTimeout(() => {
          copyResetTimer = null;
          wbCopyBtn.textContent = "Copy";
          wbCopyBtn.removeAttribute("data-state");
        }, 1800);
      });
    }
  }

  /* ========================================================================
     REVEAL OBSERVER & REDUCED-MOTION SYNCHRONIZATION
     ======================================================================== */

  function syncMotionMode() {
    isReducedMotion = reducedMotionQuery.matches;
    measureLayout();
    if (isReducedMotion) {
      stopMineralLoop();
      drawMineralFrame(0, true);
      renderTheaterProgress(PHASE_TARGETS[3]);
      renderRaceProgress(1);
      for (let i = 0; i < els.revealRows.length; i += 1) {
        els.revealRows[i].classList.add("is-visible");
      }
      applyScrollFrame();
    } else {
      applyScrollFrame();
      startMineralLoop();
    }
  }

  if (typeof IntersectionObserver === "function") {
    if (els.hero) {
      const heroObserver = new IntersectionObserver(
        (entries) => {
          mineralState.heroVisible = Boolean(entries[0] && entries[0].isIntersecting);
          if (mineralState.heroVisible) {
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
        for (let i = 0; i < entries.length; i += 1) {
          if (entries[i].isIntersecting) {
            entries[i].target.classList.add("is-visible");
            observer.unobserve(entries[i].target);
          }
        }
      },
      { rootMargin: "0px 0px -8% 0px", threshold: 0.08 }
    );
    for (let i = 0; i < els.revealRows.length; i += 1) {
      rowObserver.observe(els.revealRows[i]);
    }
  } else {
    for (let i = 0; i < els.revealRows.length; i += 1) {
      els.revealRows[i].classList.add("is-visible");
    }
  }

  let resizeTimer = null;
  window.addEventListener(
    "resize",
    () => {
      if (resizeTimer !== null) window.clearTimeout(resizeTimer);
      resizeTimer = window.setTimeout(() => {
        resizeTimer = null;
        resizeMineralCanvas();
        measureLayout();
        scheduleScrollFrame();
      }, 120);
    },
    { passive: true }
  );

  window.addEventListener("scroll", scheduleScrollFrame, { passive: true });
  if (typeof reducedMotionQuery.addEventListener === "function") {
    reducedMotionQuery.addEventListener("change", syncMotionMode);
  }

  renderFleet();
  resizeMineralCanvas();
  syncMotionMode();
})();
