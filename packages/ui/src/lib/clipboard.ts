/**
 * Copies via a temporary off-screen textarea, for when the async Clipboard API
 * is missing or denied: Hoplet is often served over plain HTTP on a LAN, which
 * browsers treat as an insecure context.
 */
function copyViaExecCommand(text: string): boolean {
  const previous = document.activeElement;
  const textarea = document.createElement("textarea");
  textarea.value = text;
  textarea.setAttribute("readonly", "");
  textarea.style.position = "fixed";
  textarea.style.opacity = "0";
  // 16px: iOS Safari zooms the page into a focused field set smaller,
  // and select() can focus this one.
  textarea.style.fontSize = "16px";
  document.body.appendChild(textarea);
  textarea.select();
  // iOS Safari's select() only moves the caret to the end; the explicit
  // range is what selects the text there, so the copy isn't empty.
  textarea.setSelectionRange(0, textarea.value.length);
  let ok = false;
  try {
    ok = document.execCommand("copy");
  } catch {
    ok = false;
  }
  textarea.remove();
  if (previous instanceof HTMLElement) previous.focus({ preventScroll: true });
  return ok;
}

/** Resolves to whether the text reached the clipboard. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return copyViaExecCommand(text);
  }
}
