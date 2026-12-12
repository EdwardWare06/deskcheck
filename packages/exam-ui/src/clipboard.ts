/**
 * The exam's own clipboard.
 *
 * Students can copy and paste freely *within* the exam (moving a helper
 * function, duplicating a loop). Text that was copied outside the exam cannot
 * be pasted. We remember what was last copied or cut inside the exam and only
 * allow a paste whose text matches it.
 *
 * The lockdown layer also clears the system clipboard when the exam starts, so
 * this mostly matters if something is copied elsewhere during the exam.
 */

let lastInternalCopy: string | null = null;

function normalize(text: string): string {
  return text.replace(/\r\n?/g, "\n");
}

export function rememberCopy(text: string): void {
  if (text.length > 0) lastInternalCopy = normalize(text);
}

export function isInternalPaste(text: string): boolean {
  return lastInternalCopy !== null && normalize(text) === lastInternalCopy;
}

/** For tests. */
export function resetClipboard(): void {
  lastInternalCopy = null;
}

/**
 * Wires copy/cut/paste on a DOM subtree. `onBlocked` receives the number of
 * characters in a refused paste. Returns a cleanup function.
 */
export function guardClipboard(
  root: HTMLElement,
  handlers: {
    onBlocked: (chars: number) => void;
    onInternalPaste?: (text: string) => void;
    /** What a copy right now would put on the clipboard. Needed for widgets
     * like Monaco that fill the clipboard in their own handler, after ours. */
    getCopyText?: () => string;
  },
): () => void {
  const onCopyEvent = (e: ClipboardEvent) => {
    const fromWidget = handlers.getCopyText?.();
    if (fromWidget) {
      rememberCopy(fromWidget);
      return;
    }
    const target = e.target;
    if (target instanceof HTMLTextAreaElement || target instanceof HTMLInputElement) {
      const { selectionStart: start, selectionEnd: end, value } = target;
      if (start !== null && end !== null && end > start) rememberCopy(value.slice(start, end));
      return;
    }
    const selection = document.getSelection()?.toString() ?? "";
    if (selection) rememberCopy(selection);
  };
  const onPaste = (e: ClipboardEvent) => {
    const text = e.clipboardData?.getData("text/plain") ?? "";
    if (text.length === 0) return;
    if (isInternalPaste(text)) {
      handlers.onInternalPaste?.(text);
      return;
    }
    e.preventDefault();
    e.stopImmediatePropagation();
    handlers.onBlocked(text.length);
  };
  const onDrop = (e: DragEvent) => {
    // Dragging text in from another app is a paste by another name.
    const text = e.dataTransfer?.getData("text/plain") ?? "";
    if (text && !isInternalPaste(text)) {
      e.preventDefault();
      e.stopImmediatePropagation();
      handlers.onBlocked(text.length);
    }
  };

  // Capture phase, so we see the event before Monaco's own handlers.
  root.addEventListener("copy", onCopyEvent, true);
  root.addEventListener("cut", onCopyEvent, true);
  root.addEventListener("paste", onPaste, true);
  root.addEventListener("drop", onDrop, true);
  return () => {
    root.removeEventListener("copy", onCopyEvent, true);
    root.removeEventListener("cut", onCopyEvent, true);
    root.removeEventListener("paste", onPaste, true);
    root.removeEventListener("drop", onDrop, true);
  };
}
