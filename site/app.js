(() => {
  if (!navigator.clipboard || typeof navigator.clipboard.writeText !== "function") {
    return;
  }

  const status = document.getElementById("copy-status");
  const buttons = document.querySelectorAll("[data-copy-target]");

  buttons.forEach((button) => {
    const targetId = button.getAttribute("data-copy-target");
    const target = targetId ? document.getElementById(targetId) : null;
    if (!target) {
      return;
    }

    button.hidden = false;

    button.addEventListener("click", async () => {
      const text = target.textContent || "";
      try {
        await navigator.clipboard.writeText(text);
        button.textContent = "Copied";
        if (status) {
          status.textContent = "Copied snippet to clipboard.";
        }
        window.setTimeout(() => {
          button.textContent = "Copy";
        }, 1800);
      } catch {
        button.textContent = "Failed";
        if (status) {
          status.textContent = "Unable to copy snippet automatically.";
        }
        window.setTimeout(() => {
          button.textContent = "Copy";
        }, 1800);
      }
    });
  });
})();
