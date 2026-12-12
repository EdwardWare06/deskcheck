import { useEffect, useState } from "react";
import type { SessionSnapshot } from "@deskcheck/protocol";
import { Banner, Button, Dialog, TextAreaField, TextField, pluralize } from "@deskcheck/ui";
import { instructorApi } from "../api";

const NAME_KEY = "deskcheck.instructorName";

/** Split pasted IDs on newlines, commas, tabs and semicolons. */
export function parseRoster(text: string): string[] {
  return [
    ...new Set(
      text
        .split(/[\n,;\t]+/)
        .map((s) => s.trim())
        .filter(Boolean),
    ),
  ];
}

export function HostDialog({
  examId,
  examTitle,
  onClose,
  onStarted,
}: {
  examId: string | null;
  examTitle: string;
  onClose(): void;
  onStarted(snapshot: SessionSnapshot): void;
}) {
  const [name, setName] = useState(() => localStorage.getItem(NAME_KEY) ?? "");
  const [useRoster, setUseRoster] = useState(false);
  const [roster, setRoster] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** Why students won't be able to press Run, when the exam lets them. */
  const [runProblem, setRunProblem] = useState<string | null>(null);

  useEffect(() => {
    if (!examId) return;
    setError(null);
    setBusy(false);
    setRunProblem(null);
    let stale = false;
    void (async () => {
      const doc = await instructorApi.libraryRead(examId);
      const runnable = doc.exam?.questions.some((q) => q.type === "code" && q.allow_run);
      if (!runnable) return;
      const problem = await instructorApi.runnerStatus();
      if (!stale) setRunProblem(problem);
    })().catch(() => {});
    return () => {
      stale = true;
    };
  }, [examId]);

  const ids = parseRoster(roster);
  const canStart = name.trim() !== "" && (!useRoster || ids.length > 0) && !busy;

  const start = async () => {
    if (!examId || !canStart) return;
    setBusy(true);
    setError(null);
    localStorage.setItem(NAME_KEY, name.trim());
    try {
      const snapshot = await instructorApi.hostStart(examId, name.trim(), useRoster ? ids : null);
      onStarted(snapshot);
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={examId !== null}
      title={`Host “${examTitle}”`}
      onClose={onClose}
      dismissable={!busy}
      width={520}
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button variant="primary" icon="broadcast" disabled={!canStart} onClick={() => void start()}>
            {busy ? "Opening…" : "Open the waiting room"}
          </Button>
        </>
      }
    >
      <form
        className="host-dialog"
        onSubmit={(e) => {
          e.preventDefault();
          void start();
        }}
      >
        <p className="muted">
          Students can join as soon as the waiting room opens. The exam and its clock start only when you click Start.
        </p>
        <TextField
          label="Your name"
          value={name}
          autoFocus={name === ""}
          placeholder="Dr. Rivera"
          hint="Students see this in the waiting room, so they know they've joined the right exam."
          onChange={(e) => setName(e.target.value)}
        />
        <div className="dk-check">
          <input id="use-roster" type="checkbox" checked={useRoster} onChange={(e) => setUseRoster(e.target.checked)} />
          <div>
            <label htmlFor="use-roster" className="dk-check__label">
              Only let students on my roster join
            </label>
            <div className="dk-field__hint">
              Otherwise anyone with the join code can join, and you see who they say they are.
            </div>
          </div>
        </div>
        {useRoster && (
          <TextAreaField
            label="Student IDs"
            className="dk-input--mono"
            rows={5}
            value={roster}
            placeholder={"10234567\n10234568\n…"}
            hint={
              ids.length > 0
                ? `${pluralize(ids.length, "student")}. Paste a column from a spreadsheet, or separate IDs with commas.`
                : "Paste a column from a spreadsheet, or separate IDs with commas."
            }
            onChange={(e) => setRoster(e.target.value)}
          />
        )}
        {runProblem && (
          <Banner tone="warn" title="Students won't be able to run their code yet">
            {runProblem} Run starts working as soon as Docker is running, even during the exam.
          </Banner>
        )}
        {error && (
          <Banner tone="danger" title="The waiting room couldn't open">
            {error}
          </Banner>
        )}
      </form>
    </Dialog>
  );
}
