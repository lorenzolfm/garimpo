const pause = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));
const observed = (type) =>
  new Promise((resolve) => {
    if (!PerformanceObserver.supportedEntryTypes.includes(type)) return resolve([]);
    const entries = [];
    const observer = new PerformanceObserver((list) => entries.push(...list.getEntries()));
    observer.observe({ type, buffered: true });
    setTimeout(() => {
      observer.disconnect();
      resolve(entries);
    }, 200);
  });

await pause(1000);
const [paints, largest, shifts, tasks] = await Promise.all(
  ["paint", "largest-contentful-paint", "layout-shift", "longtask"].map(observed),
);
const [visit] = performance.getEntriesByType("navigation");
const paint = paints.find((entry) => entry.name === "first-contentful-paint");
const whole = (value) => (value > 0 ? Math.round(value) : null);

const moved = () => {
  let [worst, sum, first, last] = [0, 0, 0, 0];
  for (const shift of shifts) {
    if (shift.hadRecentInput) continue;
    if (sum > 0 && (shift.startTime - last > 1000 || shift.startTime - first > 5000)) sum = 0;
    if (sum === 0) first = shift.startTime;
    sum += shift.value;
    last = shift.startTime;
    worst = Math.max(worst, sum);
  }
  return Math.round(worst * 1000) / 1000;
};

return {
  ttfb_ms: whole(visit?.responseStart ?? 0),
  fcp_ms: whole(paint?.startTime ?? 0),
  lcp_ms: whole(largest.at(-1)?.startTime ?? 0),
  cls: moved(),
  load_ms: whole(visit?.loadEventEnd ?? 0),
  blocking_ms: Math.round(tasks.reduce((sum, task) => sum + Math.max(0, task.duration - 50), 0)),
  dom_elements: document.getElementsByTagName("*").length,
};
