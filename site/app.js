"use strict";

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

const demo = document.querySelector(".demo");
assert(demo, "Missing walkthrough");
const controls = demo.querySelector(".controls");
assert(controls, "Missing walkthrough controls");
const counter = controls.querySelector(".counter");
const previous = controls.querySelector(".previous");
const next = controls.querySelector(".next");
assert(counter, "Missing step counter");
assert(previous instanceof HTMLButtonElement, "Missing previous button");
assert(next instanceof HTMLButtonElement, "Missing next button");

const steps = demo.querySelectorAll(".steps article");
const examples = demo.querySelectorAll(".output pre");
assert(steps.length === 4, "Expected four walkthrough steps");
assert(examples.length === steps.length, "Unmatched examples");

const panels = Array.from(steps, (step, index) => {
  const heading = step.querySelector("h3");
  const description = step.querySelector("p");
  const example = examples[index];
  assert(step.id, "Missing step ID");
  assert(document.getElementById(step.id) === step, `Duplicate step ID: ${step.id}`);
  assert(heading, `Missing heading: ${step.id}`);
  assert(description, `Missing description: ${step.id}`);
  assert(example.id === `${step.id}-example`, `Mismatched example: ${step.id}`);
  assert(document.getElementById(example.id) === example, `Duplicate example ID: ${example.id}`);
  assert(!document.getElementById(`${step.id}-description`), `Duplicate description: ${step.id}`);
  return { step, heading, description, example, button: document.createElement("button") };
});

let selected = 0;
for (const [index, panel] of panels.entries()) {
  const { step, heading, description, example, button } = panel;
  button.textContent = heading.textContent;
  description.id = `${step.id}-description`;
  button.setAttribute("aria-controls", `${description.id} ${example.id}`);
  button.addEventListener("click", () => selectStep(index));
  heading.replaceChildren(button);
}

function showStep(index) {
  assert(Number.isInteger(index), "Expected a step index");
  assert(index >= 0, "Negative step index");
  assert(index < panels.length, "Step index past the end");
  selected = index;
  for (const panel of panels) {
    const active = panel === panels[selected];
    panel.button.setAttribute("aria-expanded", String(active));
    panel.button.setAttribute("aria-disabled", String(active));
    panel.description.hidden = !active;
    panel.example.hidden = !active;
  }
  counter.textContent = `Step ${selected + 1} of ${panels.length}`;
}

function selectStep(index) {
  assert(index >= -1, "Cannot go back more than one step past the start");
  assert(index <= panels.length, "Cannot go forward more than one step past the end");
  const target = (index + panels.length) % panels.length;
  if (target === selected) return;
  showStep(target);
  history.replaceState(history.state, "", "#" + panels[target].step.id);
}

function followLink() {
  let id;
  try {
    id = decodeURIComponent(location.hash.slice(1));
  } catch {
    return;
  }
  const index = panels.findIndex(({ step }) => step.id === id);
  if (index !== -1) {
    showStep(index);
    if (demo.offsetHeight <= window.innerHeight) {
      demo.scrollIntoView({ block: "center" });
    } else {
      panels[index].step.scrollIntoView({ block: "start" });
    }
  } else if (id === "how") {
    showStep(0);
  }
}

previous.addEventListener("click", () => selectStep(selected - 1));
next.addEventListener("click", () => selectStep(selected + 1));
showStep(0);
controls.hidden = false;
followLink();
window.addEventListener("hashchange", followLink);

if (navigator.clipboard?.writeText) {
  const snippets = document.querySelectorAll(".files pre > code");
  assert(snippets.length === 3, "Expected three configuration snippets");
  let currentCopy;
  let resetTimer;

  for (const code of snippets) {
    const details = code.closest("details");
    assert(details, "Snippet must belong to a configuration file");
    assert(code.textContent.trim(), "Empty configuration snippet");

    const copy = document.createElement("button");
    copy.className = "copy";
    copy.textContent = "Copy";
    copy.setAttribute("aria-live", "polite");
    copy.addEventListener("click", async () => {
      if (copy.hasAttribute("aria-disabled")) return;
      clearTimeout(resetTimer);
      if (currentCopy) currentCopy.textContent = "Copy";
      currentCopy = copy;
      copy.setAttribute("aria-disabled", "true");

      let copied;
      try {
        await navigator.clipboard.writeText(code.textContent);
        copied = true;
      } catch {
        copied = false;
      }
      copy.removeAttribute("aria-disabled");
      if (currentCopy !== copy || !details.open) return;

      if (copied) {
        copy.textContent = "Copied";
      } else {
        const selection = window.getSelection();
        selection?.selectAllChildren(code);
        copy.textContent = selection?.toString() === code.textContent ? "Selected" : "Copy failed";
      }
      resetTimer = setTimeout(() => (copy.textContent = "Copy"), 2000);
    });
    code.before(copy);
  }
}
