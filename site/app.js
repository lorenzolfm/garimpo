const steps = [...document.querySelectorAll(".steps article")];
const controls = document.querySelector(".controls");
const counter = controls.querySelector(".counter");
const demo = document.querySelector(".demo");
let selected = 0;

const panels = steps.map((step, index) => {
  const heading = step.querySelector("h3");
  const description = step.querySelector("p");
  const example = document.querySelector(`[data-step="${step.id}"]`);
  const button = document.createElement("button");
  button.textContent = heading.textContent;
  description.id = `${step.id}-description`;
  example.id = `${step.id}-example`;
  button.setAttribute("aria-controls", `${description.id} ${example.id}`);
  button.addEventListener("click", () => selectStep(index));
  heading.replaceChildren(button);
  return { button, description, example };
});

function showStep(index) {
  selected = index;
  panels.forEach(({ button, description, example }, i) => {
    button.setAttribute("aria-expanded", String(i === index));
    button.setAttribute("aria-disabled", String(i === index));
    description.hidden = i !== index;
    example.hidden = i !== index;
  });
  counter.textContent = `Step ${index + 1} of ${steps.length}`;
}

function selectStep(index) {
  const next = (index + steps.length) % steps.length;
  showStep(next);
  history.replaceState(null, "", "#" + steps[next].id);
}

function followLink() {
  const index = steps.findIndex((step) => "#" + step.id === location.hash);
  if (index !== -1) {
    showStep(index);
    demo.scrollIntoView({ block: "center" });
  } else if (location.hash === "#how") {
    showStep(0);
  }
}

controls.querySelector(".previous").addEventListener("click", () => selectStep(selected - 1));
controls.querySelector(".next").addEventListener("click", () => selectStep(selected + 1));
controls.hidden = false;
showStep(0);
followLink();
window.addEventListener("hashchange", followLink);

if (navigator.clipboard?.writeText) {
  for (const code of document.querySelectorAll("details code")) {
    const copy = document.createElement("button");
    copy.className = "copy";
    copy.textContent = "Copy";
    copy.setAttribute("aria-live", "polite");
    let reset;
    copy.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(code.textContent);
        copy.textContent = "Copied";
      } catch {
        const range = document.createRange();
        range.selectNodeContents(code);
        const selection = window.getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
        copy.textContent = "Selected";
      }
      clearTimeout(reset);
      reset = setTimeout(() => (copy.textContent = "Copy"), 2000);
    });
    code.before(copy);
  }
}
