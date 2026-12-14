import { useEffect, useRef, type RefObject } from "react";
import { prefs, usePrefs } from "./prefs";

/**
 * Keyboard shortcuts. A chord is written "Mod+Shift+K": Mod is ⌘ on a Mac and
 * Ctrl elsewhere; Ctrl is the Control key on a Mac (and the same as Mod
 * elsewhere). Letters and digits are matched by their physical key, so
 * shortcuts work with any keyboard layout and with Option held on a Mac.
 */
export type Chord = string;

export type CommandGroup = "General" | "Tabs" | "Text size" | "Students" | "Grading";

export type CommandDef = { id: string; label: string; group: CommandGroup; default: Chord };

export const COMMANDS = [
  { id: "palette", label: "Open the command palette", group: "General", default: "Mod+K" },
  { id: "settings", label: "Open settings", group: "General", default: "Mod+," },
  { id: "sidebar", label: "Collapse or expand the sidebar", group: "General", default: "Mod+B" },
  { id: "newExam", label: "New exam", group: "General", default: "Mod+N" },
  { id: "closeTab", label: "Close the tab", group: "Tabs", default: "Mod+W" },
  { id: "nextTab", label: "Next tab", group: "Tabs", default: "Ctrl+Tab" },
  { id: "prevTab", label: "Previous tab", group: "Tabs", default: "Ctrl+Shift+Tab" },
  { id: "zoomIn", label: "Make text bigger", group: "Text size", default: "Mod+=" },
  { id: "zoomOut", label: "Make text smaller", group: "Text size", default: "Mod+-" },
  { id: "zoomReset", label: "Reset text size", group: "Text size", default: "Mod+0" },
  { id: "prevStudent", label: "Previous student", group: "Students", default: "ArrowUp" },
  { id: "nextStudent", label: "Next student", group: "Students", default: "ArrowDown" },
  { id: "prevQuestion", label: "Previous question", group: "Grading", default: "Alt+ArrowLeft" },
  { id: "nextQuestion", label: "Next question", group: "Grading", default: "Alt+ArrowRight" },
  { id: "nextUngraded", label: "Next answer without points", group: "Grading", default: "Alt+N" },
  { id: "fullPoints", label: "Full points", group: "Grading", default: "Alt+F" },
  { id: "halfPoints", label: "Half points", group: "Grading", default: "Alt+H" },
  { id: "zeroPoints", label: "Zero points", group: "Grading", default: "Alt+0" },
  { id: "focusComment", label: "Write a comment", group: "Grading", default: "Alt+C" },
  { id: "toggleGroups", label: "Group identical answers on or off", group: "Grading", default: "Alt+G" },
  { id: "toggleNames", label: "Hide or show names", group: "Grading", default: "" },
] as const satisfies ReadonlyArray<CommandDef>;

export type CommandId = (typeof COMMANDS)[number]["id"];

export const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.userAgent);

const MODIFIERS = ["Mod", "Ctrl", "Alt", "Shift"] as const;

/** The key part of a chord for a keyboard event, or null for a lone modifier. */
function keyName(e: KeyboardEvent): string | null {
  if (["Control", "Meta", "Alt", "Shift", "OS", "Dead"].includes(e.key) && !e.code.startsWith("Key")) return null;
  const c = e.code;
  if (c.startsWith("Key")) return c.slice(3);
  if (c.startsWith("Digit")) return c.slice(5);
  if (c.startsWith("Numpad") && /\d$/.test(c)) return c.slice(6);
  const named: Record<string, string> = {
    Equal: "=",
    NumpadAdd: "=",
    Minus: "-",
    NumpadSubtract: "-",
    Comma: ",",
    Period: ".",
    Slash: "/",
    BracketLeft: "[",
    BracketRight: "]",
    Semicolon: ";",
    Quote: "'",
    Backquote: "`",
    Backslash: "\\",
    Space: "Space",
  };
  if (named[c]) return named[c];
  if (e.key === " ") return "Space";
  return e.key.length === 1 ? e.key.toUpperCase() : e.key;
}

/** The chord a keyboard event makes, in canonical order, or null. */
export function chordOf(e: KeyboardEvent): Chord | null {
  const key = keyName(e);
  if (!key) return null;
  const parts: string[] = [];
  if (isMac) {
    if (e.metaKey) parts.push("Mod");
    if (e.ctrlKey) parts.push("Ctrl");
  } else if (e.ctrlKey || e.metaKey) {
    parts.push("Mod");
  }
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  parts.push(key);
  return parts.join("+");
}

/** Canonical form, so "shift+mod+k" and "Mod+Shift+K" compare equal. */
export function normalizeChord(chord: Chord): Chord {
  if (!chord) return "";
  const parts = chord.split("+").filter(Boolean);
  // A chord ending in "+" means the plus key itself; we write it as "=".
  if (chord.endsWith("++")) parts.push("=");
  const lower = parts.map((p) => p.toLowerCase());
  const mods = MODIFIERS.filter(
    (m) => lower.includes(m.toLowerCase()) || (!isMac && m === "Mod" && lower.includes("ctrl")),
  );
  // Off a Mac, Ctrl and Mod are the same key.
  const finalMods = isMac ? mods : mods.filter((m) => m !== "Ctrl");
  const key = parts.filter((p) => !MODIFIERS.some((m) => m.toLowerCase() === p.toLowerCase())).pop() ?? "";
  const k = key.length === 1 ? key.toUpperCase() : key;
  return [...finalMods, k].join("+");
}

const SYMBOLS: Record<string, string> = {
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  Enter: isMac ? "↩" : "Enter",
  Escape: "Esc",
  Backspace: isMac ? "⌫" : "Backspace",
  Tab: isMac ? "⇥" : "Tab",
};

/** How a chord is shown: "⌘K" on a Mac, "Ctrl+K" elsewhere. */
export function formatChord(chord: Chord): string {
  if (!chord) return "";
  const parts = normalizeChord(chord).split("+");
  const key = parts.pop()!;
  const shown = SYMBOLS[key] ?? key;
  if (isMac) {
    const m = { Ctrl: "⌃", Alt: "⌥", Shift: "⇧", Mod: "⌘" } as Record<string, string>;
    return [...["Ctrl", "Alt", "Shift", "Mod"].filter((x) => parts.includes(x)).map((x) => m[x]), shown].join("");
  }
  const m = { Mod: "Ctrl", Alt: "Alt", Shift: "Shift" } as Record<string, string>;
  return [...parts.map((x) => m[x] ?? x), shown].join("+");
}

/** The chord for a command, after the user's changes. */
export function chordFor(id: CommandId, overrides = prefs.get().keybinds): Chord {
  const def = COMMANDS.find((c) => c.id === id)!;
  return normalizeChord(overrides[id] ?? def.default);
}

export function useChord(id: CommandId): string {
  const p = usePrefs();
  return formatChord(chordFor(id, p.keybinds));
}

/** Commands whose chords are the same. Grading and student lists can share keys with nothing else. */
export function conflicts(overrides: Record<string, string>): Map<string, CommandId[]> {
  const byChord = new Map<string, CommandId[]>();
  for (const c of COMMANDS) {
    const chord = chordFor(c.id, overrides);
    if (!chord) continue;
    byChord.set(chord, [...(byChord.get(chord) ?? []), c.id]);
  }
  for (const [k, v] of byChord) if (v.length < 2) byChord.delete(k);
  return byChord;
}

/** Whether a chord would type text in a field instead of being a shortcut. */
function typesText(chord: Chord): boolean {
  const parts = chord.split("+");
  return !parts.some((p) => p === "Mod" || p === "Ctrl" || p === "Alt");
}

function isTextTarget(el: EventTarget | null): el is HTMLElement {
  if (!(el instanceof HTMLElement)) return false;
  if (el.isContentEditable || el.closest(".monaco-editor")) return true;
  if (el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement) return true;
  if (el instanceof HTMLInputElement) return !["checkbox", "radio", "button", "submit", "range"].includes(el.type);
  return false;
}

type Handlers = Partial<Record<CommandId, (e: KeyboardEvent) => void>>;
type Registration = {
  handlers: RefObject<Handlers>;
  scope?: RefObject<HTMLElement | null>;
  enabled: RefObject<boolean>;
};

const registrations: Registration[] = [];
let listening = false;

function visible(el: HTMLElement | null | undefined): boolean {
  if (!el || !el.isConnected) return false;
  return el.checkVisibility ? el.checkVisibility() : el.offsetParent !== null;
}

function onKeyDown(e: KeyboardEvent) {
  if (e.defaultPrevented || e.isComposing) return;
  const chord = chordOf(e);
  if (!chord) return;
  const overrides = prefs.get().keybinds;
  const target = e.target;
  // Recording a new shortcut in Settings.
  if (target instanceof Element && target.closest("[data-recording]")) return;
  const inDialog = target instanceof Element && target.closest("dialog[open]") !== null;
  // Newest registrations first: a screen's shortcuts win over the shell's.
  for (let i = registrations.length - 1; i >= 0; i--) {
    const r = registrations[i]!;
    if (!r.enabled.current) continue;
    if (r.scope && !visible(r.scope.current)) continue;
    for (const [id, handler] of Object.entries(r.handlers.current ?? {})) {
      if (!handler || chordFor(id as CommandId, overrides) !== chord) continue;
      if (inDialog && id !== "palette") continue;
      // Plain keys type in text fields, except fields that list the command
      // in data-keys (the points box takes the next-student keys).
      if (typesText(chord) && isTextTarget(target)) {
        const optIn = target.closest<HTMLElement>("[data-keys]")?.dataset.keys?.split(" ") ?? [];
        if (!optIn.includes(id)) continue;
      }
      e.preventDefault();
      e.stopPropagation();
      handler(e);
      return;
    }
  }
}

/**
 * Handle shortcuts while mounted. With `scope`, only while that element is
 * on screen (so hidden tabs don't react). Handlers may change every render.
 */
export function useKeybinds(
  handlers: Handlers,
  options: { scope?: RefObject<HTMLElement | null>; enabled?: boolean } = {},
) {
  const handlersRef = useRef(handlers);
  handlersRef.current = handlers;
  const enabledRef = useRef(options.enabled ?? true);
  enabledRef.current = options.enabled ?? true;
  const scope = options.scope;
  useEffect(() => {
    const reg: Registration = { handlers: handlersRef, scope, enabled: enabledRef };
    registrations.push(reg);
    if (!listening) {
      window.addEventListener("keydown", onKeyDown, true);
      listening = true;
    }
    return () => {
      const i = registrations.indexOf(reg);
      if (i >= 0) registrations.splice(i, 1);
    };
  }, [scope]);
}
