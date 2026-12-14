import { invoke } from "@tauri-apps/api/core";
import type {
  CanvasAssignment,
  CanvasCourse,
  CanvasExportResult,
  CanvasGrade,
  CanvasStatus,
  CanvasStudent,
  CanvasTarget,
  SessionCanvasLink,
} from "@deskcheck/protocol";

/** Typed wrappers for the Canvas commands in src-tauri/src/instructor/canvas.rs. */
export const canvasApi = {
  /** Whether a token is stored; makes no network call. */
  status: () => invoke<CanvasStatus>("canvas_status"),
  /** Checks the token with Canvas, then stores it. The token never comes back. */
  connect: (baseUrl: string, token: string) => invoke<CanvasStatus>("canvas_connect", { baseUrl, token }),
  disconnect: () => invoke<void>("canvas_disconnect"),
  /** Courses the instructor teaches or assists in, current term first. */
  courses: () => invoke<CanvasCourse[]>("canvas_courses"),
  /** Active students, sorted by last name. */
  students: (courseId: string) => invoke<CanvasStudent[]>("canvas_students", { courseId }),
  /** Newest first. */
  assignments: (courseId: string) => invoke<CanvasAssignment[]>("canvas_assignments", { courseId }),
  /** Sends grades, hidden from students until posted in Canvas if `hideGrades`. */
  exportGrades: (
    sessionId: string,
    courseId: string,
    courseName: string,
    target: CanvasTarget,
    grades: CanvasGrade[],
    hideGrades: boolean,
  ) => invoke<CanvasExportResult>("canvas_export", { sessionId, courseId, courseName, target, grades, hideGrades }),
  sessionLink: (sessionId: string) => invoke<SessionCanvasLink | null>("session_canvas_link", { sessionId }),
  /** Remembers which course a session belongs to (e.g. hosted from its roster). */
  linkSession: (sessionId: string, courseId: string, courseName: string) =>
    invoke<void>("canvas_link_session", { sessionId, courseId, courseName }),
};
