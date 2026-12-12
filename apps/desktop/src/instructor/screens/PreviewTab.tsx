import { useEffect, useRef, useState } from "react";
import type { Exam, PracticeResults } from "@deskcheck/protocol";
import { ExamShell, disposeExamModels } from "@deskcheck/exam-ui";
import { Banner, Button, Progress, Tag } from "@deskcheck/ui";
import { PracticeController } from "../../student/controllers/PracticeController";
import { PracticeResultsScreen } from "../../student/screens/PracticeResults";
import { api } from "../../student/tauri";
import { onboarding } from "../data";

/** Preview starts run one at a time: two overlapping starts (a quick reopen,
 * or React's double effects in development) would both try to enter exam mode. */
let starting: Promise<unknown> = Promise.resolve();

type State =
  | { kind: "starting" }
  | { kind: "taking"; controller: PracticeController; startedAt: number }
  | { kind: "results"; results: PracticeResults; startedAt: number }
  | { kind: "failed"; message: string };

/**
 * The exam as a student sees it, without locking this computer. Graded with
 * the same code as a real session; the activity log is shown afterwards so the
 * instructor sees what their dashboard would have recorded.
 */
export function PreviewTab({ exam, theme, onClose }: { exam: Exam; theme: "light" | "dark"; onClose(): void }) {
  const [state, setState] = useState<State>({ kind: "starting" });
  const [attempt, setAttempt] = useState(0);
  const controllerRef = useRef<PracticeController | null>(null);

  useEffect(() => {
    let cancelled = false;
    setState({ kind: "starting" });
    const start = starting.then(async () => {
      if (cancelled) return;
      try {
        const studentExam = await api.practiceStart(exam);
        // A preview left open by a crash or reload would block this one, and
        // instructor mode never has a real exam to protect.
        await api.examEnd().catch(() => {});
        const lockdown = await api.examBegin(false);
        if (cancelled) {
          await api.examEnd().catch(() => {});
          return;
        }
        const startedAt = Date.now();
        const controller = new PracticeController(studentExam, lockdown, (results) => {
          disposeExamModels();
          void api.examEnd().catch(() => {});
          onboarding.mark("previewed");
          setState({ kind: "results", results, startedAt });
        });
        controllerRef.current = controller;
        setState({ kind: "taking", controller, startedAt });
      } catch (e) {
        await api.examEnd().catch(() => {});
        if (!cancelled) setState({ kind: "failed", message: String(e) });
      }
    });
    starting = start;
    return () => {
      cancelled = true;
      controllerRef.current?.dispose();
      controllerRef.current = null;
      disposeExamModels();
    };
  }, [exam, attempt]);

  switch (state.kind) {
    case "starting":
      return <Progress label="Opening the preview" />;
    case "failed":
      return (
        <div className="page-narrow">
          <Banner tone="danger" title="Couldn't start the preview">
            {state.message}
          </Banner>
          <Button onClick={onClose}>Close preview</Button>
        </div>
      );
    case "taking":
      return (
        <div className="preview-frame">
          <ExamShell
            controller={state.controller}
            theme={theme}
            badge={<Tag tone="accent">Preview</Tag>}
            renderSubmitted={() => <Progress label="Grading" />}
          />
        </div>
      );
    case "results":
      return (
        <div className="ishell__scroll">
          <div className="page-wide">
            <Banner tone="info" title="This is what you'd see, not the student">
              Students see their automatic score only. The activity log below shows what your dashboard would have
              recorded for this attempt; students are never shown it.
            </Banner>
            <PracticeResultsScreen
              results={state.results}
              startedAt={state.startedAt}
              showActivity
              homeLabel="Close preview"
              againLabel="Take it again"
              onHome={onClose}
              onAgain={() => setAttempt((n) => n + 1)}
            />
          </div>
        </div>
      );
  }
}
