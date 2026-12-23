/**
 * Remembers the control the user last activated so a dialog can grow out of it.
 *
 * Most dialogs here are opened with a controlled `open` prop rather than a
 * DialogTrigger, so the dialog cannot know its trigger. Tracking activation in
 * one place gives every dialog the same motion with nothing to pass at the
 * call site.
 */

interface Origin {
  x: number;
  y: number;
  width: number;
  at: number;
}

const CONTROL = 'button, a[href], [role="button"], [role="menuitem"], [role="option"], [role="row"]';

/** Beyond this, the open was not caused by that click (e.g. a server event). */
const MAX_AGE_MS = 1000;

let last: Origin | null = null;

function record(target: EventTarget | null) {
  if (!(target instanceof Element)) return;
  const control = target.closest(CONTROL);
  // Drop the previous origin too: a click on plain content opened nothing.
  if (!control) {
    last = null;
    return;
  }
  const rect = control.getBoundingClientRect();
  if (rect.width === 0 || rect.height === 0) return;
  last = {
    x: rect.left + rect.width / 2,
    y: rect.top + rect.height / 2,
    width: rect.width,
    at: performance.now(),
  };
}

if (typeof document !== "undefined") {
  // `click` covers pointer, Enter and Space on native controls. Capture runs
  // before the handler that opens the dialog.
  document.addEventListener("click", (event) => record(event.target), true);
}

export function readDialogOrigin(): Origin | null {
  if (!last || performance.now() - last.at > MAX_AGE_MS) return null;
  return last;
}

/** Transform that places a centered (or top-anchored) panel over `origin`. */
export function originTransform(origin: Origin | null, position: "center" | "top") {
  const restY = position === "top" ? "0%" : "-50%";
  if (!origin || typeof window === "undefined") return { scale: 0.97, x: "-50%", y: restY };
  const dx = Math.round(origin.x - window.innerWidth / 2);
  const restCenter = position === "top" ? window.innerHeight * 0.12 : window.innerHeight / 2;
  const dy = Math.round(origin.y - restCenter);
  return {
    // Uniform scale keeps text undistorted; the floor keeps a small icon
    // button from collapsing the panel to a dot.
    scale: Math.min(0.9, Math.max(0.3, origin.width / 400)),
    x: `calc(-50% + ${dx}px)`,
    y: `calc(${restY} + ${dy}px)`,
  };
}
