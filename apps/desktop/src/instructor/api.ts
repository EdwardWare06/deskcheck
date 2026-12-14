import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Accommodation,
  EditReplay,
  ExamStats,
  Exam,
  ExamDocument,
  ExamSummary,
  GradeInput,
  GradingProgress,
  GradingSheet,
  HostCommand,
  HostEnvironment,
  HostEvent,
  Language,
  RelayStatus,
  ResultsTable,
  SessionRecord,
  SessionSnapshot,
  StudentDetail,
  TestReport,
} from "@deskcheck/protocol";

/** Typed wrappers for the instructor commands in src-tauri/src/instructor. */
export const instructorApi = {
  libraryList: () => invoke<ExamSummary[]>("library_list"),
  libraryRead: (id: string) => invoke<ExamDocument>("library_read", { id }),
  librarySave: (id: string, exam: Exam) => invoke<ExamDocument>("library_save", { id, exam }),
  librarySaveSource: (id: string, source: string) => invoke<ExamDocument>("library_save_source", { id, source }),
  libraryCreate: (title: string) => invoke<string>("library_create", { title }),
  libraryDuplicate: (id: string) => invoke<string>("library_duplicate", { id }),
  libraryDelete: (id: string) => invoke<void>("library_delete", { id }),
  libraryImport: (path: string) => invoke<string>("library_import", { path }),
  libraryExport: (id: string, path: string) => invoke<void>("library_export", { id, path }),
  languages: () => invoke<Language[]>("exam_languages"),

  /** With `makeupOf`, hosts the exam exactly as that session had it. */
  hostStart: (examId: string, instructor: string, roster: string[] | null, makeupOf: string | null = null) =>
    invoke<SessionSnapshot>("host_start", { examId, instructor, roster, makeupOf }),
  hostSessions: () => invoke<SessionRecord[]>("host_sessions"),
  hostResume: (sessionId: string) => invoke<SessionSnapshot>("host_resume", { sessionId }),
  hostCurrent: () => invoke<[SessionRecord, SessionSnapshot] | null>("host_current"),
  hostSnapshot: () => invoke<SessionSnapshot>("host_snapshot"),
  hostCommand: (command: HostCommand) => invoke<void>("host_command", { command }),
  hostDetail: (key: string) => invoke<StudentDetail | null>("host_detail", { key }),
  hostStop: (close: boolean) => invoke<void>("host_stop", { close }),
  hostDiscard: (sessionId: string) => invoke<void>("host_discard", { sessionId }),
  hostResults: () => invoke<ResultsTable>("host_results"),
  gradingProgress: (sessionId: string) => invoke<GradingProgress[]>("grading_progress", { sessionId }),
  gradingSheet: (sessionId: string, questionId: string) =>
    invoke<GradingSheet>("grading_sheet", { sessionId, questionId }),
  gradeSet: (input: GradeInput) => invoke<void>("grade_set", { input }),
  gradingRunTests: (sessionId: string, studentKey: string, questionId: string) =>
    invoke<TestReport>("grading_run_tests", { sessionId, studentKey, questionId }),
  /** Why code can't be run on this computer, or null if it can. */
  runnerStatus: () => invoke<string | null>("runner_status"),
  hostEnvironment: () => invoke<HostEnvironment>("host_environment"),
  hostRelayStatus: () => invoke<RelayStatus>("host_relay_status"),
  sessionList: () => invoke<SessionRecord[]>("session_list"),
  sessionResults: (sessionId: string) => invoke<ResultsTable>("session_results", { sessionId }),
  sessionSnapshot: (sessionId: string) => invoke<SessionSnapshot>("session_snapshot", { sessionId }),
  sessionDetail: (sessionId: string, key: string) => invoke<StudentDetail | null>("session_detail", { sessionId, key }),
  /** How a student wrote one answer. `file` is empty for a written answer. */
  sessionReplay: (sessionId: string, key: string, questionId: string, file: string) =>
    invoke<EditReplay | null>("session_replay", { sessionId, key, questionId, file }),
  sessionDelete: (sessionId: string) => invoke<void>("session_delete", { sessionId }),
  sessionStats: (sessionId: string) => invoke<ExamStats>("session_stats", { sessionId }),
  accommodationsGet: () => invoke<Accommodation[]>("accommodations_get"),
  accommodationsSet: (list: Accommodation[]) => invoke<Accommodation[]>("accommodations_set", { list }),
  saveCsv: (path: string, contents: string) => invoke<void>("save_csv", { path, contents }),
};

export function onHostEvent(cb: (event: HostEvent) => void): Promise<UnlistenFn> {
  return listen<HostEvent>("host-event", (e) => cb(e.payload));
}
