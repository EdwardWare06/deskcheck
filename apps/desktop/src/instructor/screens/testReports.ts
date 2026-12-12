import type { TestReport } from "@deskcheck/protocol";

/**
 * Test reports from this run of the app, by session, student and question,
 * so moving between students (or running everyone's at once) keeps them.
 */
export const testReports = new Map<string, TestReport>();

export function reportKey(sessionId: string, studentKey: string, questionId: string): string {
  return `${sessionId}:${studentKey}:${questionId}`;
}
