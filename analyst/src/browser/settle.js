const pause = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));
const bottom = Math.min(document.documentElement.scrollHeight, HEIGHT_MAX);
for (let top = 0; top < bottom; top += innerHeight) {
  scrollTo(0, top);
  await pause(100);
}
scrollTo(0, 0);
await Promise.race([document.fonts.ready, pause(3000)]);
await pause(700);
const [visit] = performance.getEntriesByType("navigation");
return {
  status: visit?.responseStatus ?? 0,
  height: Math.max(document.documentElement.scrollHeight, innerHeight),
};
