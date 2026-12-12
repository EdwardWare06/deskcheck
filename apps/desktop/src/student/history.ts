import type { Receipt } from "@deskcheck/protocol";

/** Exams submitted from this computer, newest first, kept so a student can find their receipt later. */
export type PastExam = { title: string; course: string | null; instructor: string; receipt: Receipt };

const KEY = "deskcheck.history";
const LIMIT = 20;

export function pastExams(): PastExam[] {
  try {
    const list = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(list) ? (list as PastExam[]).filter((e) => e && e.receipt && typeof e.title === "string") : [];
  } catch {
    return [];
  }
}

export function rememberSubmission(entry: PastExam): void {
  const rest = pastExams().filter((e) => e.receipt.answers_sha256 !== entry.receipt.answers_sha256);
  localStorage.setItem(KEY, JSON.stringify([entry, ...rest].slice(0, LIMIT)));
}
