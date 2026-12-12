import type { ExamController, ExamViewState } from "@deskcheck/exam-ui";
import type {
  Answer,
  IntegrityEvent,
  LockdownStatus,
  PracticeResults,
  RunResult,
  StudentExam,
} from "@deskcheck/protocol";
import { api, onNotice } from "../tauri";
import { Store, scheduleNoticeClear } from "./store";

/**
 * Practice mode: answers stay in memory, grading happens in the Rust core with
 * the same code the host uses. Nothing leaves the computer.
 */
export class PracticeController implements ExamController {
  private store: Store;
  private submitting: Promise<void> | null = null;
  private clock: number;
  private unlisten: (() => void) | null = null;
  private disposed = false;

  constructor(
    exam: StudentExam,
    lockdown: LockdownStatus,
    private readonly onFinished: (results: PracticeResults) => void,
  ) {
    const initial: ExamViewState = {
      exam,
      answers: {},
      phase: { state: "running", deadline: Date.now() + exam.duration_minutes * 60_000 },
      clockOffset: 0,
      connection: "local",
      unsaved: 0,
      lastSavedAt: null,
      announcements: [],
      notice: null,
      receipt: null,
      lockdown: lockdown.locked ? { active: lockdown.degraded.length === 0, label: lockdown.label } : null,
    };
    this.store = new Store(initial);
    this.clock = window.setInterval(() => this.checkClock(), 500);
    void onNotice((notice) => {
      this.store.update({ notice });
      scheduleNoticeClear(this.store);
    }).then((u) => {
      if (this.disposed) u();
      else this.unlisten = u;
    });
  }

  subscribe = (listener: () => void) => this.store.subscribe(listener);
  getState = () => this.store.get();

  setAnswer(questionId: string, answer: Answer): void {
    this.store.update({ answers: { ...this.store.get().answers, [questionId]: answer } });
  }

  recordEdits(): void {
    // Practice keeps no replay history.
  }

  navigate(): void {}

  reportIntegrity(event: IntegrityEvent): void {
    void api.reportIntegrity(event);
  }

  async run(): Promise<RunResult> {
    return {
      status: "unavailable",
      reason:
        "Practice mode can't run code. In a real exam, Run compiles your code on your instructor's computer and runs it with this input. For now, check your logic against the examples.",
    };
  }

  submit(): Promise<void> {
    this.submitting ??= this.doSubmit().catch((e) => {
      this.submitting = null;
      throw e;
    });
    return this.submitting;
  }

  dismissNotice(): void {
    this.store.update({ notice: null });
  }

  dispose(): void {
    this.disposed = true;
    window.clearInterval(this.clock);
    this.unlisten?.();
  }

  private async doSubmit(): Promise<void> {
    const answers: Record<string, Answer> = {};
    for (const [id, a] of Object.entries(this.store.get().answers)) if (a) answers[id] = a;
    const results = await api.practiceSubmit(answers);
    await api.examEnd();
    this.dispose();
    this.store.update({ receipt: results.receipt, phase: { state: "submitted" } });
    this.onFinished(results);
  }

  private checkClock(): void {
    const s = this.store.get();
    if (s.phase.state === "running" && Date.now() >= s.phase.deadline && !this.submitting) {
      // Time is up: submit what the student has.
      this.submit().catch(() => {});
    }
  }
}
