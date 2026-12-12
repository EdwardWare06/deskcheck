import type {
  Answer,
  FileContent,
  IntegrityEvent,
  NoticeLevel,
  Phase,
  Receipt,
  RunResult,
  StudentExam,
  TextChange,
} from "@deskcheck/protocol";

/**
 * Where the exam's data lives. The exam UI never talks to Tauri or the network
 * directly; it renders an `ExamViewState` and calls these methods. There are
 * three implementations:
 *
 * - practice mode in the student app (graded locally, no host),
 * - a live exam in the student app (journaled, synced to the host),
 * - "preview as student" in the instructor app.
 */
export interface ExamController {
  subscribe(listener: () => void): () => void;
  getState(): ExamViewState;

  /** Called on every change. Implementations update state immediately and
   * debounce persistence. */
  setAnswer(questionId: string, answer: Answer): void;
  /** Fine-grained editor changes, for replay. */
  recordEdits(questionId: string, file: string, changes: TextChange[]): void;
  navigate(questionId: string): void;
  reportIntegrity(event: IntegrityEvent): void;

  run(questionId: string, files: FileContent[], stdin: string): Promise<RunResult>;
  /** Persist everything pending and submit. Resolves once the receipt exists. */
  submit(): Promise<void>;

  askProctor?(text: string): void;
  dismissNotice(): void;
}

export type ConnectionState =
  /** No host: practice or preview. */
  "local" | "online" | "reconnecting" | "offline";

export interface ExamViewState {
  exam: StudentExam;
  answers: Readonly<Record<string, Answer | undefined>>;
  phase: Phase;
  /** `serverTime - localTime` in ms, so countdowns follow the host's clock. */
  clockOffset: number;
  connection: ConnectionState;
  /** Answers and edits not yet stored by the host (or on disk, locally). */
  unsaved: number;
  lastSavedAt: number | null;
  announcements: ReadonlyArray<{ text: string; at: number }>;
  notice: { message: string; level: NoticeLevel } | null;
  receipt: Receipt | null;
  /** Shown in the status bar, e.g. "Lockdown active". */
  lockdown: { active: boolean; label: string } | null;
}

export function isAnswered(answer: Answer | undefined): boolean {
  if (!answer) return false;
  switch (answer.type) {
    case "choice":
      return answer.selected.length > 0;
    case "boolean":
      return true;
    case "text":
      return answer.text.trim().length > 0;
    case "code":
      // Counted as answered once the student has typed anything; the starter
      // code alone is not an answer. Callers that know the starter files use
      // `codeDiffersFromStarter` for precision.
      return answer.files.some((f) => f.content.trim().length > 0);
  }
}

export function codeDiffersFromStarter(answer: Answer | undefined, starter: ReadonlyArray<FileContent>): boolean {
  if (!answer || answer.type !== "code") return false;
  return answer.files.some((f) => {
    const original = starter.find((s) => s.name === f.name);
    return !original || original.content.replace(/\r\n/g, "\n") !== f.content.replace(/\r\n/g, "\n");
  });
}

/** Milliseconds left for the student, or null when no clock is running. */
export function remainingMs(state: ExamViewState, now = Date.now()): number | null {
  switch (state.phase.state) {
    case "running":
      return Math.max(0, state.phase.deadline - (now + state.clockOffset));
    case "paused":
      return state.phase.remaining_ms;
    default:
      return null;
  }
}
