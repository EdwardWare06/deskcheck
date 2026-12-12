import { useEffect, useRef, useState } from "react";
import type { Exam, PracticeResults } from "@deskcheck/protocol";
import { ExamShell, disposeExamModels } from "@deskcheck/exam-ui";
import { Banner, Button, Progress, Tag } from "@deskcheck/ui";
import { PracticeController } from "../../student/controllers/PracticeController";
import { PracticeResultsScreen } from "../../student/screens/PracticeResults";
import { api } from "../../student/tauri";
import { onboarding } from "../data";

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
    (async () => {
      try {
        const studentExam = await api.practiceStart(exam);
        const lockdown = await api.examBegin(false);
        if (cancelled) return;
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
    })();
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
