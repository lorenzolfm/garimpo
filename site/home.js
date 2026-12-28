"use strict";
{
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  still.addEventListener("change", () => location.reload());

  const assert = (condition, message) => {
    if (!condition) throw new Error(message);
  };

  const said = document.querySelector(".said");
  const copies = Array.from(document.querySelectorAll("[data-copy]"), (button) => {
    const source = document.getElementById(button.dataset.copy);
    assert(source, `Nothing to copy: ${button.dataset.copy}`);
    return { button, source, label: button.querySelector("span") };
  });
  let copyTimer = 0;
  const resetCopies = () => {
    clearTimeout(copyTimer);
    for (const { label } of copies) label.textContent = "Copy";
    said.textContent = "";
  };
  for (const { button, source, label } of copies) {
    button.addEventListener("click", async () => {
      const text = source.matches("pre") ? source.innerText.trim()
        : source.textContent.replace(/\s+/g, " ").trim();
      let copied = true;
      try {
        await navigator.clipboard.writeText(text);
      } catch {
        copied = false;
      }
      resetCopies();
      if (copied) {
        label.textContent = "Copied";
        said.textContent = "Copied.";
      } else {
        getSelection().selectAllChildren(source);
        said.textContent = "Couldn’t copy it. The text is selected, so copy it yourself.";
      }
      copyTimer = setTimeout(resetCopies, 3200);
    });
  }

  if (!still.matches) {
    const root = document.documentElement;
    const $ = (selector) => document.querySelector(selector);
    const beats = [...document.querySelectorAll("[data-beat]")];
    const pan = $(".pan");
    const big = $(".pan.big");
    const canvas = $(".wash canvas");
    const pen = canvas.getContext("2d");
    const count = $(".count");
    const countNumber = $(".count b");
    const leftNumber = $(".left b");
    const nuggets = [...document.querySelectorAll(".nugget")];
    const grip = $(".grip");
    const heroWords = $(".hero .words");
    const heroHead = $("body > header");
    const layers = [[".land .hills", 0.18], [".sun", -0.12], [".birds", -0.3], [".land .bank", 0.62],
      [".land .cactus", 0.66], [".land .cactus.far", 0.5], [".land .person", 0.95]]
      .map(([selector, depth]) => [$(selector), depth]);
    const rays = $(".sun .rays");

    const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
    const mix = (a, b, k) => a + (b - a) * k;
    const ease = (k) => k * k * (3 - 2 * k);
    const span = (x, a, b) => clamp((x - a) / (b - a));

    let seed = 20;
    const random = () => {
      seed = (seed * 1664525 + 1013904223) % 4294967296;
      return seed / 4294967296;
    };
    const STONES = 300;
    const stones = Array.from({ length: STONES }, (_, i) => {
      const share = i / STONES;
      const out = share < 0.5 ? mix(2.12, 2.72, share / 0.5)
        : share < 0.72 ? mix(2.95, 3.75, (share - 0.5) / 0.22)
          : mix(4.05, 4.68, (share - 0.72) / 0.28);
      return {
        angle: random() * Math.PI * 2,
        radius: Math.sqrt(mix(0.36 ** 2, 0.85 ** 2, random())),
        size: mix(0.062, 0.118, random()),
        turn: random() * 6.3,
        sprite: Math.floor(random() * 24),
        enter: mix(0.86, 1.52, random()),
        out,
      };
    });
    stones.sort((a, b) => a.size - b.size);
    const golds = [{ angle: 3.9, radius: 0.5, size: 0.2 }, { angle: 0.7, radius: 0.46, size: 0.2 }];
    assert(heroHead, "Expected a top-level header");
    assert(heroWords, "Expected hero words");
    assert(beats.length === 8, "The keyframes expect eight sections");
    assert(nuggets.length === golds.length, "Each gold needs a nugget to land on");
    root.classList.add("live");

    const sprites = [];
    const CELL = 128;
    const sheet = new Image();
    sheet.onload = () => {
      for (let i = 0; i < 24; i += 1) {
        const cell = document.createElement("canvas");
        cell.width = CELL;
        cell.height = CELL;
        cell.getContext("2d").drawImage(sheet, (i % 6) * 160, Math.floor(i / 6) * 160, 160, 160, 0, 0, CELL, CELL);
        sprites.push(cell);
      }
      ask();
    };
    sheet.src = "assets/stones.svg";

    let track, W, H, unit, narrow, tops, ends, gripAt, nuggetAt, keys, ratio;
    const measure = () => {
      W = root.clientWidth;
      H = innerHeight;
      narrow = matchMedia("(max-width: 800px), (max-width: 1100px) and (orientation: portrait)").matches;
      unit = Math.min(H, W * 0.62);
      ratio = Math.min(devicePixelRatio || 1, narrow ? 2 : 1.5);
      canvas.width = Math.round(W * ratio);
      canvas.height = Math.round(H * ratio);
      tops = beats.map((beat) => beat.offsetTop + parseFloat(getComputedStyle(beat).paddingTop) * beat.matches(".swirl"));
      ends = beats.map((beat, i) => Math.max(tops[i] + 1, beat.offsetTop + beat.offsetHeight - H));
      const land = $(".land").getBoundingClientRect();
      const person = $(".land .person");
      const stage = $(".hero .stage").getBoundingClientRect();
      const px = land.left + person.offsetLeft + grip.offsetLeft;
      const py = land.top - stage.top + person.offsetTop + grip.offsetTop;
      gripAt = { x: px + grip.offsetWidth / 2, y: py + grip.offsetHeight / 2, d: grip.offsetWidth };
      const goldStage = $(".gold .stage");
      nuggetAt = nuggets.map((nugget) => {
        let x = 0, y = 0, node = nugget;
        while (node && node !== goldStage) {
          x += node.offsetLeft;
          y += node.offsetTop;
          node = node.offsetParent;
        }
        return { x: x + nugget.offsetWidth / 2, y: y + nugget.offsetHeight / 2, w: nugget.offsetWidth };
      });
      const bank = $(".track");
      track = { left: bank.offsetLeft, top: bank.offsetTop, scale: bank.offsetWidth / 2000 };
      const words = $(".pass .words");
      track.room = Math.max(96, track.top + 34 * track.scale - words.offsetTop - words.offsetHeight - 14);
      const heart = narrow ? Math.max(H * 1.75, W * 3.6) : 2700;
      const g = gripAt;
      const wide = Math.min(W * 1.18, H * 0.62);
      keys = narrow ? [
        [0, g.x, g.y, g.d, 0.3, 0],
        [0.12, g.x, g.y, g.d, 0.3, 0],
        [0.62, W * 0.5, H * 0.56, Math.min(W * 1.04, H * 0.62), 0.95, 1.6, -0.9],
        [1, W * 0.5, H * 0.76, wide, 1, 2.2],
        [1.7, W * 0.5, H * 0.76, wide, 1, 3.6, -0.9],
        [2, W * 0.5, H * 0.92, wide, 1, 4.2],
        [2.7, W * 0.5, H * 0.92, wide, 1, 6.6, -0.9],
        [3, W * 0.8, H * 0.5, Math.min(W * 0.5, H * 0.22), 1, 7.4],
        [3.7, W * 0.8, H * 0.5, Math.min(W * 0.5, H * 0.22), 1, 8.8],
        [3.78, W * 1.02, -H * 0.3, W * 0.5, 1, 9],
        [3.8, W * 0.5, H * 0.5, heart, 1, 9],
        [4, W * 0.5, H * 0.5, heart, 1, 9.8],
        [4.7, W * 0.5, H * 0.5, heart, 1, 12.4],
        [5, W * 0.5, H * 0.5, heart * 3, 1, 13],
      ] : [
        [0, g.x, g.y, g.d, 0.3, 0],
        [0.1, g.x, g.y, g.d, 0.3, 0],
        [0.6, W * 0.54, H * 0.5, unit * 1.0, 0.95, 1.6],
        [1, W * 0.775, H * 0.52, unit * 0.9, 1, 2.2],
        [1.7, W * 0.775, H * 0.52, unit * 0.9, 1, 3.6, 0.75],
        [2, W * 0.205, H * 0.52, unit * 0.92, 1, 4.6],
        [2.7, W * 0.205, H * 0.52, unit * 0.92, 1, 7, 0.75],
        [3, W * 0.93, H * 0.24, unit * 0.62, 1, 8],
        [3.7, W * 0.93, H * 0.24, unit * 0.62, 1, 9.4],
        [3.78, W * 0.97, -H * 0.42, unit * 0.62, 1, 9.7],
        [3.8, W * 0.5, H * 0.5, heart, 1, 9.7],
        [4, W * 0.5, H * 0.5, heart, 1, 10.4],
        [4.7, W * 0.5, H * 0.5, heart, 1, 13],
        [5, W * 0.5, H * 0.5, heart * 3, 1, 13.6],
      ];
      for (const nugget of nuggets) nugget.classList.remove("here");
    };
    const slope = [[-900, 70], [-30, 70], [160, 40], [360, 52], [560, 34], [800, 48], [1000, 30], [1180, 52],
      [1330, 92], [1430, 140], [1560, 170], [1760, 182], [2030, 190], [3000, 190]];
    const ground = (x) => {
      let i = 0;
      while (i < slope.length - 2 && x > slope[i + 1][0]) i += 1;
      return mix(slope[i][1], slope[i + 1][1], ease(span(x, slope[i][0], slope[i + 1][0])));
    };
    const at = (t) => {
      let i = 0;
      while (i < keys.length - 2 && t >= keys[i + 1][0]) i += 1;
      const from = keys[i], to = keys[i + 1];
      const p = span(t, from[0], to[0]);
      const k = ease(p);
      const out = from.slice(0, 6).map((value, index) => mix(value, to[index], k));
      if (Math.max(to[3] / from[3], from[3] / to[3]) > 1.5) out[3] = from[3] * (to[3] / from[3]) ** k;
      if (from[6]) {
        out[1] = mix(from[1], to[1], ease(span(p, 0.15, 1)));
        out[2] -= Math.sin(Math.PI * p) * from[6] * H;
      }
      return out;
    };
    const time = () => {
      const y = scrollY;
      let i = 0;
      while (i < beats.length - 1 && y >= tops[i + 1]) i += 1;
      if (y <= ends[i] || i === beats.length - 1) return i + 0.7 * span(y, tops[i], ends[i]);
      return i + 0.7 + 0.3 * span(y, ends[i], tops[i + 1]);
    };

    let drift = 0, last = 0, asked = false, before = -1, shown = "";
    const ask = () => {
      if (!asked) {
        asked = true;
        requestAnimationFrame(draw);
      }
    };
    const move = (element, x, y, extra = "") => {
      element.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px) ${extra}`;
    };
    const stamp = (image, x, y, size, turn, tilt) => {
      const c = Math.cos(turn) * size, s = Math.sin(turn) * size;
      pen.setTransform(ratio * c, ratio * s * tilt, -ratio * s, ratio * c * tilt, ratio * x, ratio * y);
      pen.drawImage(image, -0.5, -0.5, 1, 1);
    };
    const draw = (now) => {
      asked = false;
      const t = time();
      const night = t > 3.86 && t < 4.98;
      if (night) {
        drift += Math.min(now - last, 50) * 0.00009;
        ask();
      }
      last = now;
      if (!night && t === before) return;
      before = t;

      const gone = span(t, 0.1, 0.42);
      const hidden = gone > 0.5;
      move(heroHead, 0, -gone * H * 0.12);
      heroHead.style.opacity = (1 - gone).toFixed(3);
      heroHead.style.pointerEvents = hidden ? "none" : "";

      if (t < 1.05) {
        const k = ease(span(t, 0.02, 0.7));
        for (const [element, depth] of layers) move(element, 0, k * depth * H);
        rays.style.transform = `rotate(${(t * 50).toFixed(2)}deg)`;
        heroWords.style.opacity = (1 - gone).toFixed(3);
        heroWords.style.pointerEvents = hidden ? "none" : "";
        move(heroWords, 0, -gone * H * 0.12);
      }

      let [, x, y, d, tilt, rot] = at(Math.min(t, 5));
      rot += drift;
      let show = t < 5.02;
      if (t > 5.9) {
        const roll = span(t, 5.96, 6.98);
        d = Math.min(track.room, H * 0.4, W * (narrow ? 0.44 : 0.28));
        x = mix(-d * 0.6, W + d * 0.7, roll);
        const lift = t < 6 ? H * span(t, 6, 5.7) : t > 6.7 ? -H * span(t, 6.7, 7) : 0;
        y = track.top + ground((x - track.left) / track.scale) * track.scale - d / 2 + 4 + lift;
        rot = (x / (d / 2));
        tilt = 1;
        show = roll > 0 && roll < 1;
      }
      const alpha = t > 3.78 && t < 4.1 ? ease(span(t, 3.92, 4.02)) : 1;
      const large = d > 1000;
      if (large) big.style.opacity = alpha.toFixed(3);
      pan.style.visibility = show && !large ? "visible" : "hidden";
      big.style.visibility = show && large ? "visible" : "hidden";
      if (show) {
        const target = large ? big : pan;
        const scale = d / (large ? 2200 : 900);
        move(target, x, y, `scale(${scale.toFixed(4)}, ${(scale * tilt).toFixed(4)}) rotate(${rot.toFixed(4)}rad)`);
      }

      pen.setTransform(1, 0, 0, 1, 0, 0);
      pen.clearRect(0, 0, canvas.width, canvas.height);
      pen.globalAlpha = alpha;
      const R = d / 2;
      let inside = 0;
      if (sprites.length === 24 && t > 0.8 && t < 5) {
        for (const stone of stones) {
          const fall = span(t, stone.enter, stone.enter + 0.14);
          const wash = (t - stone.out) / 0.26;
          if (fall === 0) continue;
          if (fall === 1 && wash < 0.35) inside += 1;
          if (wash > 1.6) continue;
          const push = wash > 0 ? wash * wash : 0;
          const r = (stone.radius + push * 1.5) * R;
          const a = stone.angle + rot * (1.25 - stone.radius * 0.3) + push * 0.9;
          const drop = 1 - fall * fall;
          const grow = 1 + drop * 1.1;
          const px = x + Math.cos(a) * r + (narrow ? drop * W * 1.2 : 0);
          const py = y + Math.sin(a) * r * tilt - drop * H * (narrow ? 0.1 : 1.1);
          const size = stone.size * Math.min(R, H * (narrow ? 0.42 : 0.86)) * grow
            * (narrow && t < 3.8 ? span(py, H * 0.36, H * 0.5) : 1);
          if (size < 1) continue;
          if (px < -size || px > W + size || py < -size || py > H + size) continue;
          stamp(sprites[stone.sprite], px, py, size, stone.turn + rot * 1.3 + push * 4 + drop * 3, 1);
        }
        inside += golds.filter((_, i) => t > 0.98 + i * 0.1).length;
      }
      const reach = ease(span(t, 4.72, 5));
      golds.forEach((gold, i) => {
        const nugget = nuggets[i];
        const landed = reach === 1 || (narrow && t >= 5);
        if (nugget.classList.contains("here") !== landed) nugget.classList.toggle("here", landed);
        const fall = span(t, 0.9 + i * 0.1, 1.08 + i * 0.1);
        if (landed || fall === 0 || nugget.naturalWidth === 0) return;
        const settled = Math.min(R, H * (narrow ? 0.48 : 0.7));
        const drop = 1 - fall * fall;
        const free = gold.angle + rot * 1.1;
        const side = i === 0 ? Math.PI : 0;
        const turnBack = Math.atan2(Math.sin(side - free), Math.cos(side - free));
        const a = free + turnBack * ease(span(t, 4.5, 4.72));
        const inner = Math.min(R * gold.radius, (narrow ? 0.4 : 0.44) * H + (narrow ? 0 : W * 0.02));
        const stageTop = tops[5] - scrollY > 0 ? tops[5] - scrollY : 0;
        const home = nuggetAt[i];
        const px = mix(x + Math.cos(a) * inner * (narrow && R > W ? 0.7 : 1) + (narrow ? drop * W : 0), home.x, reach);
        const py = mix(y + Math.sin(a) * inner * tilt - (narrow ? 0 : drop * H), home.y + stageTop, reach);
        const width = mix(gold.size * settled * 1.5, home.w, reach);
        const spin = mix((gold.angle + rot) % (Math.PI * 2), 0, reach);
        const c = Math.cos(spin) * width, s = Math.sin(spin) * width, e = 400 / 460;
        pen.setTransform(ratio * c, ratio * s, -ratio * s * e, ratio * c * e, ratio * px, ratio * py);
        pen.drawImage(nugget, -0.5, -0.5, 1, 1);
      });

      const seen = Math.min(span(t, 0.98, 1.06), 1 - span(t, narrow ? 2.72 : 3.7, narrow ? 2.85 : 3.8));
      count.style.opacity = seen.toFixed(2);
      if (seen > 0) move(count, x, y, `scale(${clamp(R / 430, 0.46, 1.15).toFixed(3)})`);
      const text = String(inside);
      if (text !== shown) {
        shown = text;
        countNumber.textContent = text;
        leftNumber.textContent = text;
      }
    };

    const settle = () => {
      measure();
      before = -1;
      ask();
    };
    const showHero = (event) => {
      const t = time();
      if (t > 0.1 && (event.target.matches(":focus-visible") || span(t, 0.1, 0.42) > 0.5)) {
        scrollTo({ top: 0, behavior: "instant" });
      }
    };
    heroHead.addEventListener("focusin", showHero);
    $(".hero").addEventListener("focusin", showHero);
    addEventListener("scroll", ask, { passive: true });
    addEventListener("resize", settle);
    addEventListener("load", settle);
    document.fonts?.ready.then(settle);
    new ResizeObserver(settle).observe($("#main"));
    measure();
    draw(performance.now());
  }
}
