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
// A Space press made with Shift, Ctrl, Alt or Meta held also carries
// `modified: true`; the key is absent otherwise.

const FIELD_SELECTOR =
  'input, textarea, select, [contenteditable]:not([contenteditable="false"])';
const DIALOG_SELECTOR =
  'dialog[open], [role="dialog"], [role="alertdialog"], [aria-modal="true"]';
const SURFACE_SELECTOR = "[data-timer-surface]";
// The few controls that yield Space to the page while they have keyboard
// focus: the two "Retry saving" buttons and the toast's "Undo". Nothing else
// does.
const YIELDS_SPACE_SELECTOR = "[data-timer-yields-space]";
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

function send(kind, source, t, wall, modified) {
  const message = { kind, source, t, wall };
  if (modified === true) {
    message.modified = true;
  }
  dioxus.send(message);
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

// Whether the focused element is one of the controls that yield Space (see
// `YIELDS_SPACE_SELECTOR`) and is showing keyboard focus.
//
// Two rules decide who owns Space. The general one is the timer's: Space
// starts and stops the timer wherever focus is, and only a text field, a
// select or an open dialog (`keyBelongsToPage`) takes it from the timer. A
// focused button does not: after a dialog or a menu closes, focus is returned
// to the element that opened it, and Space there must start the timer, not
// open the dialog or menu again. The exception is a control the app puts in
// front of a keyboard user for one action, which Space must be able to
// activate: the retry and undo buttons. They carry `data-timer-yields-space`,
// and yield only under `:focus-visible`, which tells keyboard focus from the
// focus a mouse click leaves behind. Current engines do not match it for a
// button focused by a click, so after a click Space still times.
function controlYieldsSpace() {
  const focused = elementOf(document.activeElement);
  return (
    focused !== null &&
    focused.matches(`${YIELDS_SPACE_SELECTOR}:focus-visible`)
  );
}

// Whether a Space event belongs to the page rather than to the timer: a text
// field, an open dialog, or a control that yields it.
function spaceBelongsToPage(event) {
  return keyBelongsToPage(event) || controlYieldsSpace();
}

function onKeyDown(event) {
  const t = Math.floor(performance.now());
  const wall = Date.now();

  if (event.code === "Space") {
    if (spaceBelongsToPage(event)) {
      return;
    }
    // A press made with Shift, Ctrl, Alt or Meta held is forwarded with a flag
    // and left alone: the shim does not know whether the timer will consume
    // it (it does only to stop a solve in progress, when the page is inert
    // anyway), so the browser's own handling of the key is not cancelled. Its
    // release is forwarded like any other, below.
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) {
      if (event.repeat) {
        return;
      }
      spaceDown = true;
      send("press", "keyboard", t, wall, true);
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
    event.shiftKey ||
    spaceBelongsToPage(event)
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

// Gives up a press whose release can no longer be seen: the window lost focus
// or the page was hidden, and the key or finger may come up elsewhere. One
// "cancel" tells the timer to drop the hold, so a later unrelated release
// cannot start a solve. Nothing is sent when nothing is held.
function abandonHeld(t, wall) {
  let source = null;
  if (spaceDown) {
    source = "keyboard";
  } else if (activePointers.size > 0) {
    source = "touch";
  }
  if (source === null) {
    return;
  }
  spaceDown = false;
  activePointers.clear();
  send("cancel", source, t, wall);
}

function onBlur() {
  const t = Math.floor(performance.now());
  const wall = Date.now();

  abandonHeld(t, wall);
}

function onVisibilityChange() {
  const t = Math.floor(performance.now());
  const wall = Date.now();

  if (document.visibilityState === "hidden") {
    abandonHeld(t, wall);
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
// Not a capture listener: a capturing one would also hear the blur of every
// element, and only the window losing focus is wanted.
window.addEventListener("blur", onBlur);
document.addEventListener("visibilitychange", onVisibilityChange, capture);

// Rust sends a message when the hook's component unmounts.
await dioxus.recv();

window.removeEventListener("keydown", onKeyDown, capture);
window.removeEventListener("keyup", onKeyUp, capture);
document.removeEventListener("pointerdown", onPointerDown, capture);
document.removeEventListener("pointerup", onPointerUp, capture);
document.removeEventListener("pointercancel", onPointerCancel, capture);
document.removeEventListener("contextmenu", onContextMenu, capture);
window.removeEventListener("blur", onBlur);
document.removeEventListener("visibilitychange", onVisibilityChange, capture);
return null;
