// Timer input shim: the keyboard and touch adapter.
//
// Contract: this script only reports edges (press, release, cancel) with a
// timestamp taken inside the listener. It keeps no timer state and decides
// nothing about what an edge means; the timer state machine does.
//
// It is the body of an async function run by `document::eval`, where
// `dioxus.send` reaches Rust and `dioxus.recv` waits for Rust. Any message
// from Rust removes every listener and ends the script.
//
// Each message is `{ kind, source, t, wall }`: `kind` is "press", "release" or
// "cancel", `source` is "keyboard" or "touch", `t` is `performance.now()`
// floored to whole milliseconds (the monotonic clock durations are measured
// on), and `wall` is `Date.now()` (the wall clock, only for stamping a solve).

const FIELD_SELECTOR =
  'input, textarea, select, [contenteditable]:not([contenteditable="false"])';
const DIALOG_SELECTOR =
  'dialog[open], [role="dialog"], [role="alertdialog"], [aria-modal="true"]';
const SURFACE_SELECTOR = "[data-timer-surface]";
const POINTER_IGNORE_SELECTOR =
  "button, a[href], input, select, textarea, label, summary, [contenteditable], [data-timer-ignore]";

const capture = { capture: true };

// Whether a Space press was forwarded and its release is still owed. A
// release whose press was filtered out is never forwarded.
let spaceDown = false;

// The pointers currently pressing the timer surface. Several fingers count as
// one press: the press goes out when the first lands and the release when the
// last lifts.
const activePointers = new Set();

function send(kind, source, t, wall) {
  dioxus.send({ kind, source, t, wall });
}

function elementOf(node) {
  return node instanceof Element ? node : null;
}

function insideField(event) {
  const target = elementOf(event.target);
  const focused = elementOf(document.activeElement);
  return (
    (target !== null && target.closest(FIELD_SELECTOR) !== null) ||
    (focused !== null && focused.closest(FIELD_SELECTOR) !== null)
  );
}

function dialogOpen() {
  return document.querySelector(DIALOG_SELECTOR) !== null;
}

// Whether a key event belongs to the page (a text field, an open dialog)
// rather than to the timer.
function keyBelongsToPage(event) {
  return insideField(event) || dialogOpen();
}

function onKeyDown(event) {
  const t = Math.floor(performance.now());
  const wall = Date.now();

  if (event.code === "Space") {
    if (event.ctrlKey || event.altKey || event.metaKey) {
      return;
    }
    if (keyBelongsToPage(event)) {
      return;
    }
    // The timer consumes the key: no page scroll, no button activation.
    event.preventDefault();
    if (event.repeat) {
      return;
    }
    spaceDown = true;
    send("press", "keyboard", t, wall);
    return;
  }

  if (event.code === "Escape") {
    if (event.repeat || keyBelongsToPage(event)) {
      return;
    }
    send("cancel", "keyboard", t, wall);
  }
}

function onKeyUp(event) {
  const t = Math.floor(performance.now());
  const wall = Date.now();

  if (event.code !== "Space") {
    return;
  }
  if (spaceDown) {
    // The press went out, so its release must too, even when focus has moved
    // since: otherwise the timer would be left holding.
    spaceDown = false;
    event.preventDefault();
    send("release", "keyboard", t, wall);
    return;
  }
  if (
    event.ctrlKey ||
    event.altKey ||
    event.metaKey ||
    keyBelongsToPage(event)
  ) {
    return;
  }
  // Button activation happens on keyup, so it is prevented here as well.
  event.preventDefault();
}

function surfaceTarget(event) {
  const target = elementOf(event.target);
  if (target === null || target.closest(SURFACE_SELECTOR) === null) {
    return null;
  }
  return target;
}

function onPointerDown(event) {
  const t = Math.floor(performance.now());
  const wall = Date.now();

  const target = surfaceTarget(event);
  if (target === null) {
    return;
  }
  if (event.button !== 0 || target.closest(POINTER_IGNORE_SELECTOR) !== null) {
    return;
  }
  const nonePressing = activePointers.size === 0;
  activePointers.add(event.pointerId);
  if (nonePressing) {
    event.preventDefault();
    send("press", "touch", t, wall);
  }
}

function onPointerUp(event) {
  const t = Math.floor(performance.now());
  const wall = Date.now();

  if (activePointers.delete(event.pointerId) && activePointers.size === 0) {
    send("release", "touch", t, wall);
  }
}

function onPointerCancel(event) {
  const t = Math.floor(performance.now());
  const wall = Date.now();

  // A cancelled touch must not leave the timer holding, or an unrelated later
  // release would start a solve.
  if (activePointers.delete(event.pointerId) && activePointers.size === 0) {
    send("cancel", "touch", t, wall);
  }
}

function onContextMenu(event) {
  if (surfaceTarget(event) !== null) {
    event.preventDefault();
  }
}

window.addEventListener("keydown", onKeyDown, capture);
window.addEventListener("keyup", onKeyUp, capture);
document.addEventListener("pointerdown", onPointerDown, capture);
document.addEventListener("pointerup", onPointerUp, capture);
document.addEventListener("pointercancel", onPointerCancel, capture);
document.addEventListener("contextmenu", onContextMenu, capture);

// Rust sends a message when the hook's component unmounts.
await dioxus.recv();

window.removeEventListener("keydown", onKeyDown, capture);
window.removeEventListener("keyup", onKeyUp, capture);
document.removeEventListener("pointerdown", onPointerDown, capture);
document.removeEventListener("pointerup", onPointerUp, capture);
document.removeEventListener("pointercancel", onPointerCancel, capture);
document.removeEventListener("contextmenu", onContextMenu, capture);
return null;
