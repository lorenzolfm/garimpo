import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

export const APP_CSS = new URL("../src/app.css", import.meta.url);
export const THEMES = /** @type {const} */ (["light", "dark"]);

/**
 * @typedef {(typeof THEMES)[number]} Theme
 * @typedef {readonly [red: number, green: number, blue: number, alpha: number]} Color
 */

const DECLARATION = /(--[a-z0-9-]+)\s*:\s*([^;]+);/g;
const HEX = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i;
const CALL = /^([a-z-]+)\((.*)\)$/s;
const MIXED = /^(.*\S)\s+(\d+(?:\.\d+)?)%$/s;
const DEPTH_MAX = 16;

/** @type {Readonly<Record<string, Color>>} */
const NAMED = {
  white: [255, 255, 255, 1],
  transparent: [0, 0, 0, 0],
};

/** The palette and the tokens at the top of app.css, by name. */
export async function readTokens() {
  const css = (await readFile(APP_CSS, "utf8")).replace(/\/\*.*?\*\//gs, "");
  const end = css.indexOf("@layer base");
  assert.ok(end > 0, "app.css must have its tokens before @layer base");
  /** @type {Map<string, string>} */
  const tokens = new Map();
  for (const [, name, value] of css.slice(0, end).matchAll(DECLARATION)) {
    assert.ok(!tokens.has(name), `app.css sets ${name} twice`);
    tokens.set(name, value.replace(/\s+/g, " ").trim());
  }
  assert.ok(tokens.size > 0, "app.css has no tokens");
  return tokens;
}

/** @param {string} list */
function splitArguments(list) {
  /** @type {string[]} */
  const parts = [];
  let depth = 0;
  let start = 0;
  for (let index = 0; index < list.length; index += 1) {
    if (list[index] === "(") depth += 1;
    if (list[index] === ")") depth -= 1;
    if (list[index] === "," && depth === 0) {
      parts.push(list.slice(start, index).trim());
      start = index + 1;
    }
  }
  return [...parts, list.slice(start).trim()];
}

/**
 * @param {Color} first
 * @param {number} share how much of the result is the first color, from 0 to 1
 * @param {Color} second
 * @returns {Color}
 */
function mix(first, share, second) {
  const alpha = first[3] * share + second[3] * (1 - share);
  if (alpha === 0) return NAMED.transparent;
  /** @param {0 | 1 | 2} channel */
  const blend = (channel) =>
    (first[channel] * first[3] * share + second[channel] * second[3] * (1 - share)) / alpha;
  return [blend(0), blend(1), blend(2), alpha];
}

/**
 * The color that a CSS value has in one theme. It knows only the functions that app.css uses.
 * @param {ReadonlyMap<string, string>} tokens
 * @param {string} value
 * @param {Theme} theme
 * @param {number} [depth]
 * @returns {Color}
 */
export function resolveColor(tokens, value, theme, depth = 0) {
  assert.ok(depth < DEPTH_MAX, `${value} refers to itself`);
  const hex = HEX.exec(value);
  if (hex) return [parseInt(hex[1], 16), parseInt(hex[2], 16), parseInt(hex[3], 16), 1];
  if (Object.hasOwn(NAMED, value)) return NAMED[value];
  const [, name, list] = CALL.exec(value) ?? [];
  assert.ok(name !== undefined && list !== undefined, `not a color that this test knows: ${value}`);
  /** @param {string} inner */
  const resolve = (inner) => resolveColor(tokens, inner, theme, depth + 1);
  const parts = splitArguments(list);
  if (name === "var") {
    const token = tokens.get(parts[0]);
    assert.ok(token !== undefined, `app.css has no ${parts[0]}`);
    return resolve(token);
  }
  if (name === "light-dark") {
    assert.equal(parts.length, 2, value);
    return resolve(parts[theme === "light" ? 0 : 1]);
  }
  assert.equal(name, "color-mix", `not a color that this test knows: ${value}`);
  assert.equal(parts[0], "in srgb", value);
  const [, first, share] = MIXED.exec(parts[1]) ?? [];
  assert.ok(first !== undefined && share !== undefined, `the first color needs a share: ${value}`);
  return mix(resolve(first), Number(share) / 100, resolve(parts[2]));
}

/**
 * @param {Color} color
 * @param {Color} backdrop
 * @returns {Color}
 */
export function over(color, backdrop) {
  assert.equal(backdrop[3], 1, "the backdrop must be opaque");
  return mix([color[0], color[1], color[2], 1], color[3], backdrop);
}

/** @param {Color} color */
export function toHex(color) {
  const digits = color.slice(0, 3).map((channel) => Math.round(channel).toString(16));
  return `#${digits.map((digit) => digit.padStart(2, "0")).join("")}`;
}

/** @param {number} channel */
function linear(channel) {
  const share = channel / 255;
  return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
}

/** @param {Color} color */
function luminance(color) {
  return 0.2126 * linear(color[0]) + 0.7152 * linear(color[1]) + 0.0722 * linear(color[2]);
}

/**
 * The contrast ratio of WCAG 2, from 1 to 21.
 * @param {Color} first
 * @param {Color} second
 */
export function contrast(first, second) {
  const [darker, lighter] = [luminance(first), luminance(second)].sort((a, b) => a - b);
  return (lighter + 0.05) / (darker + 0.05);
}

/** @param {Color} color */
function oklab(color) {
  const [red, green, blue] = [linear(color[0]), linear(color[1]), linear(color[2])];
  const long = Math.cbrt(0.4122214708 * red + 0.5363325363 * green + 0.0514459929 * blue);
  const medium = Math.cbrt(0.2119034982 * red + 0.6806995451 * green + 0.1073969566 * blue);
  const short = Math.cbrt(0.0883024619 * red + 0.2817188376 * green + 0.6299787005 * blue);
  return [
    0.2104542553 * long + 0.793617785 * medium - 0.0040720468 * short,
    1.9779984951 * long - 2.428592205 * medium + 0.4505937099 * short,
    0.0259040371 * long + 0.7827717662 * medium - 0.808675766 * short,
  ];
}

/**
 * How different two colors look: the distance in OKLab, times 100.
 * @param {Color} first
 * @param {Color} second
 */
export function difference(first, second) {
  const other = oklab(second);
  return 100 * Math.hypot(...oklab(first).map((axis, index) => axis - other[index]));
}

/**
 * How far apart two hues are, from 0 to 180 degrees.
 * @param {Color} first
 * @param {Color} second
 */
export function hueDistance(first, second) {
  const [one, other] = [first, second].map((color) => {
    const [, a, b] = oklab(color);
    return (Math.atan2(b, a) * 180) / Math.PI;
  });
  const turn = Math.abs(one - other) % 360;
  return Math.min(turn, 360 - turn);
}
