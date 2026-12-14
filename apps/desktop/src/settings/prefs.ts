import { useSyncExternalStore } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";

/**
 * Preferences for this computer, kept in one store so every screen agrees.
 * Text size and contrast apply to both modes; the rest are the instructor's.
 */
export type Prefs = {
  /** Page zoom: 1 is 100%. Scales everything, the code editor included. */
  zoom: number;
  reduceMotion: boolean;
  highContrast: boolean;
  sidebarCollapsed: boolean;
  /** Grading shows "Student 4" instead of names and IDs. */
  hideNames: boolean;
  /** Grading opens questions grouped by identical answers. */
  groupAnswers: boolean;
  /** Command id → key chord, for chords changed from the default. "" unbinds. */
  keybinds: Record<string, string>;
};

const KEY = "deskcheck.prefs";

export const DEFAULT_PREFS: Prefs = {
  zoom: 1,
  reduceMotion: false,
  highContrast: false,
  sidebarCollapsed: false,
  hideNames: false,
  groupAnswers: false,
  keybinds: {},
};

export const ZOOM_STEPS = [0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2] as const;

function read(): Prefs {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<Prefs>;
    const bool = (x: unknown, d: boolean) => (typeof x === "boolean" ? x : d);
    const zoom = typeof v.zoom === "number" && v.zoom >= 0.5 && v.zoom <= 3 ? v.zoom : 1;
    const keybinds: Record<string, string> = {};
    if (v.keybinds && typeof v.keybinds === "object") {
      for (const [k, b] of Object.entries(v.keybinds)) if (typeof b === "string") keybinds[k] = b;
    }
    return {
      zoom,
      reduceMotion: bool(v.reduceMotion, false),
      highContrast: bool(v.highContrast, false),
      sidebarCollapsed: bool(v.sidebarCollapsed, false),
      hideNames: bool(v.hideNames, false),
      groupAnswers: bool(v.groupAnswers, false),
      keybinds,
    };
  } catch {
    return DEFAULT_PREFS;
  }
}

let state: Prefs = read();
const listeners = new Set<() => void>();

function apply(prev: Prefs | null) {
  const root = document.documentElement;
  root.toggleAttribute("data-reduce-motion", state.reduceMotion);
  root.toggleAttribute("data-high-contrast", state.highContrast);
  if (!prev || prev.zoom !== state.zoom) {
    // Outside the app (tests, a plain browser) there is no webview to zoom.
    try {
      void getCurrentWebview()
        .setZoom(state.zoom)
        .catch(() => {});
    } catch {
      // not running in Tauri
    }
  }
}

export const prefs = {
  get: (): Prefs => state,
  subscribe(l: () => void): () => void {
    listeners.add(l);
    return () => listeners.delete(l);
  },
  set(patch: Partial<Prefs>): void {
    const prev = state;
    state = { ...state, ...patch };
    localStorage.setItem(KEY, JSON.stringify(state));
    apply(prev);
    listeners.forEach((l) => l());
  },
  /** Apply the saved preferences; called once at startup. */
  init(): void {
    apply(null);
  },
};

export function usePrefs(): Prefs {
  return useSyncExternalStore(prefs.subscribe, prefs.get);
}

/** The next zoom step up or down from the current zoom. */
export function zoomStep(current: number, direction: 1 | -1): number {
  if (direction > 0) return ZOOM_STEPS.find((z) => z > current + 0.001) ?? ZOOM_STEPS[ZOOM_STEPS.length - 1]!;
  return [...ZOOM_STEPS].reverse().find((z) => z < current - 0.001) ?? ZOOM_STEPS[0];
}

export function zoomLabel(z: number): string {
  return `${Math.round(z * 100)}%`;
}
