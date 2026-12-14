import { createContext, useContext, useEffect, useState } from "react";
import type { Exam, HostPhase, SessionRecord, SessionSnapshot } from "@deskcheck/protocol";

export type Page = "home" | "exams" | "sessions" | "settings";

/** What the live session is doing, as the shell shows it outside the dashboard. */
export type LiveStatus = {
  sessionId: string;
  title: string;
  joinCode: string;
  phase: HostPhase;
  /** Remaining time as reported, and when it was reported. */
  remainingMs?: number;
  reportedAt: number;
  students: number;
  working: number;
  submitted: number;
  /** Students waiting on the instructor (on hold, asking, rejoining). */
  attention: number;
};

export function liveStatusOf(sessionId: string, snap: SessionSnapshot, attention: number): LiveStatus {
  const present = snap.students.filter((s) => s.status !== "removed");
  return {
    sessionId,
    title: snap.exam_title,
    joinCode: snap.join_code,
    phase: snap.phase,
    remainingMs: snap.remaining_ms,
    reportedAt: Date.now(),
    students: present.length,
    working: present.filter((s) => s.status === "working").length,
    submitted: present.filter((s) => s.status === "submitted").length,
    attention,
  };
}

export type Workspace = {
  go(page: Page): void;
  openExam(id: string): void;
  newExam(): void;
  importExam(): void;
  /** Preview a saved exam as a student would take it. */
  previewExam(id: string): void;
  /** Preview exam content directly (from the editor). */
  previewDraft(exam: Exam): void;
  hostExam(id: string): void;
  /** Host a makeup of a past session for some of its class (student IDs). */
  hostMakeup(record: SessionRecord, studentIds: string[]): void;
  openPalette(): void;
  openLive(): void;
  openSession(record: SessionRecord): void;
  resumeSession(record: SessionRecord): void;
  /** Grade a session's answers, optionally starting at one question. */
  gradeSession(sessionId: string, examTitle: string, questionId?: string): void;
  live: LiveStatus | null;
};

export const WorkspaceContext = createContext<Workspace | null>(null);

export function useWorkspace(): Workspace {
  const w = useContext(WorkspaceContext);
  if (!w) throw new Error("useWorkspace outside the instructor shell");
  return w;
}

/** A server-reported remaining time, counted down locally between reports. */
export function useCountdown(
  remainingMs: number | undefined,
  reportedAt: number,
  running: boolean,
): number | undefined {
  const [, tick] = useState(0);
  useEffect(() => {
    if (!running) return;
    const t = window.setInterval(() => tick((n) => n + 1), 250);
    return () => window.clearInterval(t);
  }, [running]);
  if (remainingMs === undefined) return undefined;
  return running ? Math.max(0, remainingMs - (Date.now() - reportedAt)) : remainingMs;
}

export function greeting(now = new Date()): string {
  const h = now.getHours();
  return h < 12 ? "Good morning" : h < 18 ? "Good afternoon" : "Good evening";
}

export function formatDateTime(ms: number): string {
  const d = new Date(ms);
  const today = new Date();
  const yesterday = new Date(today.getTime() - 86_400_000);
  const time = d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  if (d.toDateString() === today.toDateString()) return `Today, ${time}`;
  if (d.toDateString() === yesterday.toDateString()) return `Yesterday, ${time}`;
  const sameYear = d.getFullYear() === today.getFullYear();
  return `${d.toLocaleDateString([], { month: "short", day: "numeric", year: sameYear ? undefined : "numeric" })}, ${time}`;
}

export function formatDate(ms: number): string {
  const d = new Date(ms);
  const today = new Date();
  if (d.toDateString() === today.toDateString()) return "Today";
  const sameYear = d.getFullYear() === today.getFullYear();
  return d.toLocaleDateString([], { month: "short", day: "numeric", year: sameYear ? undefined : "numeric" });
}

export function formatPoints(n: number): string {
  return Number.isInteger(n) ? String(n) : n.toFixed(1);
}

/** "1 pt", "2.5 pts" */
export function pointsLabel(n: number): string {
  return `${formatPoints(n)} ${n === 1 ? "pt" : "pts"}`;
}
