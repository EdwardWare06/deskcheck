import { useRef, useState } from "react";
import type { GradingEntry } from "@deskcheck/protocol";
import { Button, Icon, pluralize, toast } from "@deskcheck/ui";
import { instructorApi } from "../api";
import { gradesChanged } from "../data";
import { reportKey, testReports } from "./testReports";
import "./run-all.css";

type Phase =
  | { kind: "idle" }
  | { kind: "running"; done: number; total: number }
  | { kind: "done"; ran: number; failed: number; stopped: boolean };

/**
 * Runs a code question's tests on every student's answer, one after another
 * (the runner takes one job at a time), then offers the suggested points for
 * every answer not graded by hand. Grades the instructor set are never
 * overwritten.
 */
export function RunAllTests({
  sessionId,
  questionId,
  entries,
  onGraded,
}: {
  sessionId: string;
  questionId: string;
  entries: GradingEntry[];
  /** Grades or reports changed; reload what's shown. */
  onGraded(): void;
}) {
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  const [applying, setApplying] = useState(false);
  const stop = useRef(false);
  const answered = entries.filter((e) => e.answer);

  const runAll = async () => {
    stop.current = false;
    let ran = 0;
    let failed = 0;
    setPhase({ kind: "running", done: 0, total: answered.length });
    for (const entry of answered) {
      if (stop.current) break;
      try {
        const report = await instructorApi.gradingRunTests(sessionId, entry.key, questionId);
        testReports.set(reportKey(sessionId, entry.key, questionId), report);
        ran += 1;
      } catch (e) {
        failed += 1;
        // Docker stopped, or isn't installed: every other answer would fail the same way.
        if (failed === 1 && ran === 0) {
          toast(`Couldn't run the tests: ${String(e)}`, "danger");
          break;
        }
      }
      setPhase({ kind: "running", done: ran + failed, total: answered.length });
    }
    setPhase({ kind: "done", ran, failed, stopped: stop.current });
    onGraded();
  };

  // Answers with a report that the instructor hasn't graded by hand.
  const applicable = answered.flatMap((e) => {
    const report = testReports.get(reportKey(sessionId, e.key, questionId));
    if (!report || e.grade) return [];
    return [{ entry: e, points: report.compile_error ? 0 : report.suggested_points }];
  });

  const applyAll = async () => {
    setApplying(true);
    try {
      for (const { entry, points } of applicable) {
        await instructorApi.gradeSet({
          session_id: sessionId,
          student_key: entry.key,
          question_id: questionId,
          points,
          comment: null,
        });
      }
      toast(`Graded ${pluralize(applicable.length, "answer")} from their tests.`, "ok");
    } catch (e) {
      toast(`Couldn't save every grade: ${String(e)}`, "danger");
    } finally {
      setApplying(false);
      gradesChanged();
      onGraded();
    }
  };

  if (answered.length === 0) return null;

  return (
    <div className="run-all">
      <Icon name="beaker" />
      <span className="run-all__text">
        {phase.kind === "running"
          ? `Running tests: ${phase.done} of ${phase.total} answers…`
          : phase.kind === "done"
            ? `Tests ran on ${pluralize(phase.ran, "answer")}${phase.failed ? `; ${phase.failed} couldn't run` : ""}${phase.stopped ? " before you stopped" : ""}.`
            : `Run the tests on all ${pluralize(answered.length, "answer")}, then grade them from the results.`}
      </span>
      {phase.kind === "running" ? (
        <Button size="sm" onClick={() => (stop.current = true)}>
          Stop
        </Button>
      ) : (
        <>
          {applicable.length > 0 && (
            <Button size="sm" disabled={applying} onClick={() => void applyAll()}>
              {applying ? "Saving…" : `Use test points for ${pluralize(applicable.length, "answer")}`}
            </Button>
          )}
          <Button
            size="sm"
            variant={phase.kind === "idle" ? "primary" : "secondary"}
            icon="play"
            onClick={() => void runAll()}
          >
            {phase.kind === "idle" ? "Run all tests" : "Run all again"}
          </Button>
        </>
      )}
    </div>
  );
}
