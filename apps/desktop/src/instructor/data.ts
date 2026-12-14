import { useEffect, useSyncExternalStore } from "react";
import type { ExamSummary, HostEnvironment, SessionRecord } from "@deskcheck/protocol";
import { instructorApi } from "./api";

/**
 * A value loaded from the backend and shared by every screen that shows it.
 * `refresh()` reloads it; overlapping refreshes collapse into one.
 */
type Resource<T> = {
  get(): { data: T | null; error: string | null };
  subscribe(listener: () => void): () => void;
  refresh(): Promise<void>;
};

export function resource<T>(load: () => Promise<T>): Resource<T> {
  let state: { data: T | null; error: string | null } = { data: null, error: null };
  let inFlight: Promise<void> | null = null;
  let again = false;
  const listeners = new Set<() => void>();

  const refresh = async (): Promise<void> => {
    if (inFlight) {
      again = true;
      return inFlight;
    }
    inFlight = (async () => {
      do {
        again = false;
        try {
          state = { data: await load(), error: null };
        } catch (e) {
          state = { data: state.data, error: String(e) };
        }
        listeners.forEach((l) => l());
      } while (again);
    })();
    try {
      await inFlight;
    } finally {
      inFlight = null;
    }
  };

  return {
    get: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    refresh,
  };
}

/** Grades were given or cleared somewhere; open results reload. */
export const GRADES_CHANGED = "dk-grades-changed";

export function gradesChanged(): void {
  window.dispatchEvent(new Event(GRADES_CHANGED));
}

export const examsResource = resource<ExamSummary[]>(() => instructorApi.libraryList());
export const sessionsResource = resource<SessionRecord[]>(() => instructorApi.sessionList());
export const environmentResource = resource<HostEnvironment>(() => instructorApi.hostEnvironment());

/** Subscribe to a resource, loading it the first time it's used. */
export function useResource<T>(r: Resource<T>): { data: T | null; error: string | null; refresh(): Promise<void> } {
  const state = useSyncExternalStore(r.subscribe, r.get);
  useEffect(() => {
    if (state.data === null && state.error === null) void r.refresh();
    // Load once per mount when empty.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [r]);
  return { ...state, refresh: r.refresh };
}

/** Exams changed on disk (saved, created, deleted). Debounced for autosave. */
let examsTimer: number | null = null;
export function examsChanged(): void {
  if (examsTimer !== null) window.clearTimeout(examsTimer);
  examsTimer = window.setTimeout(() => {
    examsTimer = null;
    void examsResource.refresh();
  }, 400);
}

export function sessionsChanged(): void {
  void sessionsResource.refresh();
}

// ---------------------------------------------------------------------------
// Small persisted preferences
// ---------------------------------------------------------------------------

const NAME_KEY = "deskcheck.instructorName";
export const instructorName = {
  get: (): string => localStorage.getItem(NAME_KEY) ?? "",
  set: (name: string) => localStorage.setItem(NAME_KEY, name),
};

/** Steps of the getting-started checklist the app can't infer from data. */
const DONE_KEY = "deskcheck.onboarding";
export type OnboardingStep = "previewed" | "exported" | "dismissed";
export const onboarding = {
  done(step: OnboardingStep): boolean {
    try {
      return (JSON.parse(localStorage.getItem(DONE_KEY) ?? "[]") as string[]).includes(step);
    } catch {
      return false;
    }
  },
  mark(step: OnboardingStep): void {
    const list = new Set<string>();
    try {
      for (const s of JSON.parse(localStorage.getItem(DONE_KEY) ?? "[]") as string[]) list.add(s);
    } catch {
      // start over
    }
    list.add(step);
    localStorage.setItem(DONE_KEY, JSON.stringify([...list]));
  },
};
