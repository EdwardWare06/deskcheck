import type { ExamViewState } from "@deskcheck/exam-ui";

/** A tiny observable state holder for controllers (used with
 * `useSyncExternalStore`, so `get` must return the same object until it
 * changes). */
export class Store {
  private listeners = new Set<() => void>();

  constructor(private state: ExamViewState) {}

  get = (): ExamViewState => this.state;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  update(patch: Partial<ExamViewState>): void {
    this.state = { ...this.state, ...patch };
    for (const l of this.listeners) l();
  }
}

/** Info-level notices clear themselves; warnings stay until dismissed. */
export function scheduleNoticeClear(store: Store, ms = 10_000): void {
  const notice = store.get().notice;
  if (!notice || notice.level !== "info") return;
  window.setTimeout(() => {
    if (store.get().notice === notice) store.update({ notice: null });
  }, ms);
}
