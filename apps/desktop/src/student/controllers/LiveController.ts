import type { ExamController, ExamViewState } from "@deskcheck/exam-ui";
import type {
  Answer,
  FileContent,
  IntegrityEvent,
  JournalBody,
  LinkState,
  NoticeLevel,
  Phase,
  Receipt,
  RunResult,
  SavedAnswer,
  StudentExam,
  TextChange,
} from "@deskcheck/protocol";
import { api } from "../tauri";
import { Store, scheduleNoticeClear } from "./store";

/** Answers are written to disk this long after the last keystroke. */
const ANSWER_DEBOUNCE_MS = 400;
/** Editor changes (for replay) are batched for this long. */
const EDIT_BATCH_MS = 1_000;

export function connectionFor(link: LinkState): ExamViewState["connection"] {
  return link === "online" ? "online" : link === "offline" ? "offline" : "reconnecting";
}

/**
 * A live exam. The UI updates immediately; every change goes to the Rust
 * client, which writes it to disk and then sends it to the host. Nothing here
 * talks to the network directly.
 */
export class LiveController implements ExamController {
  private store: Store;
  private pendingAnswers = new Map<string, number>();
  private batch: JournalBody[] = [];
  private batchTimer: number | null = null;
  /** Entries the Rust client holds that the host hasn't acknowledged. */
  private hostUnsaved = 0;
  private submitted: Promise<void> | null = null;
  private resolveSubmitted: (() => void) | null = null;
  private clock: number;
  private timeUpHandled = false;

  constructor(exam: StudentExam, saved: SavedAnswer[], phase: Phase, clockOffset: number, link: LinkState) {
    const answers: Record<string, Answer> = {};
    for (const s of saved) answers[s.question_id] = s.answer;
    this.store = new Store({
      exam,
      answers,
      phase,
      clockOffset,
      connection: connectionFor(link),
      unsaved: 0,
      lastSavedAt: null,
      announcements: [],
      notice: null,
      receipt: null,
      lockdown: null,
    });
    this.clock = window.setInterval(() => this.checkClock(), 500);
  }

  subscribe = (listener: () => void) => this.store.subscribe(listener);
  getState = () => this.store.get();

  // -------------------------------------------------------------------------
  // From the exam UI
  // -------------------------------------------------------------------------

  setAnswer(questionId: string, answer: Answer): void {
    this.store.update({ answers: { ...this.store.get().answers, [questionId]: answer } });
    const existing = this.pendingAnswers.get(questionId);
    if (existing !== undefined) window.clearTimeout(existing);
    this.pendingAnswers.set(
      questionId,
      window.setTimeout(() => this.flushAnswer(questionId), ANSWER_DEBOUNCE_MS),
    );
    this.refreshUnsaved();
  }

  recordEdits(questionId: string, file: string, changes: TextChange[]): void {
    const last = this.batch.at(-1);
    if (last?.kind === "edits" && last.question_id === questionId && last.file === file) {
      last.changes.push(...changes);
    } else {
      this.batch.push({ kind: "edits", question_id: questionId, file, changes: [...changes] });
    }
    this.scheduleBatch(EDIT_BATCH_MS);
  }

  navigate(questionId: string): void {
    this.batch.push({ kind: "navigate", question_id: questionId });
    this.scheduleBatch(250);
  }

  reportIntegrity(event: IntegrityEvent): void {
    // Routed through the Rust side, which journals it with the OS events.
    void api.reportIntegrity(event);
  }

  run(questionId: string, files: FileContent[], stdin: string): Promise<RunResult> {
    return api.liveRun(questionId, files, stdin);
  }

  submit(): Promise<void> {
    this.submitted ??= (async () => {
      const done = new Promise<void>((resolve) => (this.resolveSubmitted = resolve));
      await this.flushAll();
      await api.liveSubmit();
      // Resolves when the host's receipt arrives, which waits for the
      // connection if the student is offline.
      await done;
    })().catch((e: unknown) => {
      this.submitted = null;
      throw e;
    });
    return this.submitted;
  }

  async askProctor(text: string): Promise<void> {
    const sent = await api.liveAsk(text);
    if (!sent) {
      this.setNotice("You're offline, so the message wasn't sent. Raise your hand instead.", "warning");
    }
  }

  dismissNotice(): void {
    this.store.update({ notice: null });
  }

  // -------------------------------------------------------------------------
  // From the session
  // -------------------------------------------------------------------------

  applyStatus(link: LinkState, unsaved: number, lastSavedAt: number | null, clockOffset: number): void {
    this.hostUnsaved = unsaved;
    this.store.update({
      connection: connectionFor(link),
      clockOffset,
      lastSavedAt: lastSavedAt ?? this.store.get().lastSavedAt,
    });
    this.refreshUnsaved();
  }

  applyPhase(phase: Phase): void {
    if (phase.state === "running") this.timeUpHandled = false;
    this.store.update({ phase });
  }

  addAnnouncement(text: string, at: number): void {
    const list = this.store.get().announcements;
    if (list.some((a) => a.at === at && a.text === text)) return;
    this.store.update({ announcements: [...list, { text, at }] });
  }

  setNotice(message: string, level: NoticeLevel): void {
    this.store.update({ notice: { message, level } });
    scheduleNoticeClear(this.store);
  }

  setLockdown(lockdown: ExamViewState["lockdown"]): void {
    this.store.update({ lockdown });
  }

  markSubmitted(receipt: Receipt): void {
    this.dispose();
    this.store.update({ receipt, phase: { state: "submitted" } });
    this.resolveSubmitted?.();
  }

  dispose(): void {
    window.clearInterval(this.clock);
    for (const t of this.pendingAnswers.values()) window.clearTimeout(t);
    this.pendingAnswers.clear();
    if (this.batchTimer !== null) window.clearTimeout(this.batchTimer);
    this.batchTimer = null;
  }

  // -------------------------------------------------------------------------

  private refreshUnsaved(): void {
    const unsaved = this.hostUnsaved + this.pendingAnswers.size;
    if (unsaved !== this.store.get().unsaved) this.store.update({ unsaved });
  }

  private scheduleBatch(ms: number): void {
    if (this.batchTimer !== null) return;
    this.batchTimer = window.setTimeout(() => {
      this.batchTimer = null;
      void this.flushBatch();
    }, ms);
  }

  private async flushAnswer(questionId: string): Promise<void> {
    const timer = this.pendingAnswers.get(questionId);
    if (timer === undefined) return;
    window.clearTimeout(timer);
    this.pendingAnswers.delete(questionId);
    const answer = this.store.get().answers[questionId];
    if (!answer) return;
    // Edits for this question go first, so replay lines up with the answer.
    await this.flushBatch();
    await this.write([{ kind: "answer", question_id: questionId, answer }]);
    this.refreshUnsaved();
  }

  private async flushBatch(): Promise<void> {
    if (this.batchTimer !== null) {
      window.clearTimeout(this.batchTimer);
      this.batchTimer = null;
    }
    if (this.batch.length === 0) return;
    const bodies = this.batch;
    this.batch = [];
    await this.write(bodies);
  }

  private async flushAll(): Promise<void> {
    await this.flushBatch();
    await Promise.all([...this.pendingAnswers.keys()].map((id) => this.flushAnswer(id)));
  }

  private async write(bodies: JournalBody[]): Promise<void> {
    try {
      await api.liveJournal(bodies);
    } catch (e) {
      // Disk full or similar. Keep the answer in memory and say so; the
      // next change tries again.
      this.setNotice(String(e), "warning");
    }
  }

  private checkClock(): void {
    const s = this.store.get();
    if (s.phase.state !== "running" || this.timeUpHandled) return;
    if (s.phase.deadline - (Date.now() + s.clockOffset) <= 0) {
      // Time is up: hand in what's here. The host also collects it on its own
      // after a short grace period.
      this.timeUpHandled = true;
      this.submit().catch(() => {});
    }
  }
}
