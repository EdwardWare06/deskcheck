import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Answer,
  AppInfo,
  Exam,
  FileContent,
  IntegrityEvent,
  JournalBody,
  LiveEvent,
  LockdownStatus,
  PracticeResults,
  Preflight,
  ResumeInfo,
  RunResult,
  StudentExam,
  StudentNotice,
} from "@deskcheck/protocol";

/** Typed wrappers for the Rust commands in src-tauri. */
export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  preflight: (blockedApps?: string[]) => invoke<Preflight>("preflight", { blockedApps }),
  examBegin: (lock: boolean, blockedApps?: string[]) => invoke<LockdownStatus>("exam_begin", { lock, blockedApps }),
  examEnd: () => invoke<void>("exam_end"),
  reportIntegrity: (event: IntegrityEvent) => invoke<void>("report_integrity", { event }),
  practiceStart: (exam?: Exam) => invoke<StudentExam>("practice_start", { exam: exam ?? null }),
  practiceSubmit: (answers: Record<string, Answer>) => invoke<PracticeResults>("practice_submit", { answers }),
  practiceRun: (questionId: string, files: FileContent[], stdin: string) =>
    invoke<RunResult>("practice_run", { questionId, files, stdin }),

  liveJoin: (req: { code: string; name: string; studentId: string; address?: string }) =>
    invoke<void>("live_join", {
      code: req.code,
      name: req.name,
      studentId: req.studentId,
      address: req.address ?? null,
    }),
  liveJournal: (bodies: JournalBody[]) => invoke<void>("live_journal", { bodies }),
  liveRun: (questionId: string, files: FileContent[], stdin: string) =>
    invoke<RunResult>("live_run", { questionId, files, stdin }),
  liveSubmit: () => invoke<void>("live_submit"),
  liveAsk: (text: string) => invoke<boolean>("live_ask", { text }),
  liveLeave: () => invoke<void>("live_leave"),
  liveResumeInfo: () => invoke<ResumeInfo | null>("live_resume_info"),
};

export function onLiveEvent(cb: (event: LiveEvent) => void): Promise<UnlistenFn> {
  return listen<LiveEvent>("live-event", (e) => cb(e.payload));
}

export function onNotice(cb: (notice: StudentNotice) => void): Promise<UnlistenFn> {
  return listen<StudentNotice>("integrity-notice", (e) => cb(e.payload));
}
