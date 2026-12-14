import type { CanvasCourse } from "@deskcheck/protocol";
import { resource } from "../data";
import { canvasApi } from "./api";

export const canvasStatusResource = resource(() => canvasApi.status());

/** Loaded on first use and kept for the rest of the app's run; refresh() reloads. */
export const canvasCoursesResource = resource<CanvasCourse[]>(() => canvasApi.courses());

/** "Fall 2026" style label for a course, with its code if it has one. */
export function courseLabel(c: CanvasCourse): string {
  return c.course_code && !c.name.includes(c.course_code) ? `${c.course_code} · ${c.name}` : c.name;
}
