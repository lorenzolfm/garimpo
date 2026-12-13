(() => {
  "use strict";

  if (!navigator.clipboard || typeof navigator.clipboard.writeText !== "function") {
    return;
  }

  const COPY_BUTTONS_MAX = 64;
  const FEEDBACK_RESET_DELAY_MS = 1800;

  const COPY_STATE = Object.freeze({
    IDLE: "idle",
    COPIED: "copied",
    FAILED: "failed",
  });

  const BUTTON_LABELS = Object.freeze({
    [COPY_STATE.IDLE]: "Copy",
    [COPY_STATE.COPIED]: "Copied",
    [COPY_STATE.FAILED]: "Failed",
  });

  function assert(condition, message) {
    if (!condition) {
      throw new Error(`site/app.js invariant violated: ${message}`);
    }
  }

  const statusElement = document.getElementById("copy-status");
  let statusAnnounceTimerId = null;

  function announceStatus(message) {
    assert(typeof message === "string", "status message must be a string");
    assert(message.length > 0, "status message must not be empty");
    if (!statusElement) {
      return;
    }
    if (statusAnnounceTimerId !== null) {
      window.clearTimeout(statusAnnounceTimerId);
      statusAnnounceTimerId = null;
    }
    statusElement.textContent = "";
    statusAnnounceTimerId = window.setTimeout(() => {
      statusAnnounceTimerId = null;
      statusElement.textContent = message;
    }, 0);
  }

  function bindCopyButton(button) {
    assert(button instanceof HTMLElement, "copy button must be an HTMLElement");

    const targetId = button.getAttribute("data-copy-target");
    if (!targetId) {
      return;
    }
    const target = document.getElementById(targetId);
    if (!target) {
      return;
    }

    const controller = {
      state: COPY_STATE.IDLE,
      timerId: null,
      attemptSequence: 0,
    };

    function transition(nextState) {
      assert(
        Object.prototype.hasOwnProperty.call(BUTTON_LABELS, nextState),
        `unknown copy state: ${String(nextState)}`
      );
      if (controller.timerId !== null) {
        window.clearTimeout(controller.timerId);
        controller.timerId = null;
      }
      controller.state = nextState;
      button.textContent = BUTTON_LABELS[nextState];

      if (nextState !== COPY_STATE.IDLE) {
        assert(controller.timerId === null, "timer must be cleared before scheduling");
        controller.timerId = window.setTimeout(() => {
          controller.timerId = null;
          transition(COPY_STATE.IDLE);
        }, FEEDBACK_RESET_DELAY_MS);
      }
    }

    button.hidden = false;
    transition(COPY_STATE.IDLE);

    button.addEventListener("click", async () => {
      controller.attemptSequence += 1;
      const attemptId = controller.attemptSequence;
      assert(attemptId > 0, "attempt sequence must stay positive");

      const text = target.textContent || "";
      if (text.length === 0) {
        transition(COPY_STATE.FAILED);
        announceStatus("Unable to copy empty snippet.");
        return;
      }

      try {
        await navigator.clipboard.writeText(text);
        if (attemptId !== controller.attemptSequence) {
          return;
        }
        transition(COPY_STATE.COPIED);
        announceStatus("Copied snippet to clipboard.");
      } catch (_error) {
        if (attemptId !== controller.attemptSequence) {
          return;
        }
        transition(COPY_STATE.FAILED);
        announceStatus("Unable to copy snippet automatically.");
      }
    });
  }

  const buttons = document.querySelectorAll("[data-copy-target]");
  assert(
    buttons.length <= COPY_BUTTONS_MAX,
    `expected at most ${COPY_BUTTONS_MAX} copy buttons, found ${buttons.length}`
  );

  for (let index = 0; index < buttons.length; index += 1) {
    bindCopyButton(buttons[index]);
  }
})();
