const pixel = new OffscreenCanvas(1, 1).getContext("2d", { willReadFrequently: true });
const known = new Map();

const rgba = (text) => {
  const found = known.get(text);
  if (found !== undefined) return found;
  pixel.clearRect(0, 0, 1, 1);
  pixel.fillStyle = "#000";
  pixel.fillStyle = text;
  pixel.fillRect(0, 0, 1, 1);
  const [red, green, blue, alpha] = pixel.getImageData(0, 0, 1, 1).data;
  const color = { red, green, blue, alpha: alpha / 255 };
  known.set(text, color);
  return color;
};

const over = (top, below) => {
  const alpha = top.alpha + below.alpha * (1 - top.alpha);
  if (alpha === 0) return { red: 0, green: 0, blue: 0, alpha: 0 };
  const mix = (name) =>
    (top[name] * top.alpha + below[name] * below.alpha * (1 - top.alpha)) / alpha;
  return { red: mix("red"), green: mix("green"), blue: mix("blue"), alpha };
};

const hex = (color) => {
  const digits = (value) => Math.round(value).toString(16).padStart(2, "0");
  const solid = `#${digits(color.red)}${digits(color.green)}${digits(color.blue)}`;
  return color.alpha >= 0.995 ? solid : `${solid}${digits(color.alpha * 255)}`;
};

const luminance = (color) => {
  const linear = (value) => {
    const part = value / 255;
    return part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4;
  };
  return (
    0.2126 * linear(color.red) + 0.7152 * linear(color.green) + 0.0722 * linear(color.blue)
  );
};

const contrast = (one, other) => {
  const [low, high] = [luminance(one), luminance(other)].sort((a, b) => a - b);
  return (high + 0.05) / (low + 0.05);
};

const isShown = (element) => {
  const box = element.getBoundingClientRect();
  return (
    box.width > 1 &&
    box.height > 1 &&
    element.checkVisibility({ opacityProperty: true, visibilityProperty: true })
  );
};

const words = (text) => (text ?? "").replace(/\s+/g, " ").trim();

const short = (text, max) => (text.length > max ? `${text.slice(0, max - 1)}…` : text);

const describe = (element) => {
  const tag = element.tagName.toLowerCase();
  const id = element.id ? `#${element.id}` : "";
  const classes = [...element.classList].slice(0, 2).map((name) => `.${name}`);
  const text = short(words(element.textContent), 40);
  return `<${short(`${tag}${id}${classes.join("")}`, 60)}>${text ? ` "${text}"` : ""}`;
};
