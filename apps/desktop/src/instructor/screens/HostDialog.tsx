import { useEffect, useState } from "react";
import type { CanvasCourse, CanvasStudent, SessionSnapshot } from "@deskcheck/protocol";
import { Banner, Button, Dialog, Progress, Segmented, TextAreaField, TextField, pluralize } from "@deskcheck/ui";
import { instructorApi } from "../api";
import { useResource } from "../data";
import { canvasApi } from "../canvas/api";
import { canvasStatusResource } from "../canvas/data";
import { CoursePicker } from "../canvas/CoursePicker";
import { bestIdField, rosterIds, type IdField } from "../canvas/match";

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
  makeup,
  onClose,
  onStarted,
}: {
  examId: string | null;
  examTitle: string;
  /** Host the exam as a past session had it, for some of its students. */
  makeup?: { sessionId: string; studentIds: string[] };
  onClose(): void;
  onStarted(snapshot: SessionSnapshot): void;
}) {
  const [name, setName] = useState(() => localStorage.getItem(NAME_KEY) ?? "");
  const [useRoster, setUseRoster] = useState(false);
  const [roster, setRoster] = useState("");
  const [source, setSource] = useState<"paste" | "canvas">("paste");
  const [course, setCourse] = useState<CanvasCourse | null>(null);
  const [canvasIds, setCanvasIds] = useState<string[]>([]);
  const canvas = useResource(canvasStatusResource);
  const canvasOn = canvas.data?.connected === true;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** Why students won't be able to press Run, when the exam lets them. */
  const [runProblem, setRunProblem] = useState<string | null>(null);

  useEffect(() => {
    if (!examId) return;
    setError(null);
    setBusy(false);
    setRunProblem(null);
    if (makeup) {
      setUseRoster(true);
      setSource("paste");
      setRoster(makeup.studentIds.join("\n"));
    }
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
    // A makeup opens with its students filled in; only reset when the dialog opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [examId]);

  const ids = source === "canvas" ? canvasIds : parseRoster(roster);
  const canStart = name.trim() !== "" && (!useRoster || ids.length > 0) && !busy;

  const start = async () => {
    if (!examId || !canStart) return;
    setBusy(true);
    setError(null);
    localStorage.setItem(NAME_KEY, name.trim());
    try {
      const snapshot = await instructorApi.hostStart(
        examId,
        name.trim(),
        useRoster ? ids : null,
        makeup?.sessionId ?? null,
      );
      // Exporting grades later goes to this course without asking again.
      if (useRoster && source === "canvas" && course) {
        const current = await instructorApi.hostCurrent().catch(() => null);
        if (current) await canvasApi.linkSession(current[0].id, course.id, course.name).catch(() => {});
      }
      onStarted(snapshot);
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={examId !== null}
      title={makeup ? `Makeup for “${examTitle}”` : `Host “${examTitle}”`}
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
          {makeup
            ? "The same exam as the original session, even if you've edited it since. It's a separate session with its own join code and clock, and its results appear on their own in Sessions."
            : "Students can join as soon as the waiting room opens. The exam and its clock start only when you click Start."}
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
        {useRoster && canvasOn && !makeup && (
          <Segmented<"paste" | "canvas">
            label="Where the roster comes from"
            value={source}
            onChange={setSource}
            options={[
              { value: "paste", label: "Paste IDs", icon: "list-flat" },
              { value: "canvas", label: "From Canvas", icon: "plug" },
            ]}
          />
        )}
        {useRoster && source === "canvas" && <CanvasRoster course={course} onCourse={setCourse} onIds={setCanvasIds} />}
        {useRoster && source === "paste" && (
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

/** Pick a Canvas course and use its students' IDs as the roster. */
function CanvasRoster({
  course,
  onCourse,
  onIds,
}: {
  course: CanvasCourse | null;
  onCourse(c: CanvasCourse | null): void;
  onIds(ids: string[]): void;
}) {
  const [students, setStudents] = useState<CanvasStudent[] | null>(null);
  const [field, setField] = useState<IdField>("sis_user_id");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setStudents(null);
    setError(null);
    onIds([]);
    if (!course) return;
    let stale = false;
    canvasApi.students(course.id).then(
      (list) => {
        if (stale) return;
        setStudents(list);
        setField(bestIdField(list));
      },
      (e) => !stale && setError(String(e)),
    );
    return () => {
      stale = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [course?.id]);

  const roster = students ? rosterIds(students, field) : null;
  useEffect(() => {
    if (roster) onIds(roster.ids);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [students, field]);

  const both = students?.some((s) => s.sis_user_id) && students.some((s) => s.login_id);

  return (
    <div className="host-dialog__canvas">
      <CoursePicker value={course?.id ?? null} onChange={onCourse} />
      {error && (
        <Banner tone="danger" title="Couldn't load the class list">
          {error}
        </Banner>
      )}
      {course && !students && !error && <Progress label="Loading the class list" />}
      {students && roster && (
        <>
          {both && (
            <label className="dk-field">
              <span className="dk-field__label">Students join with their</span>
              <select
                className="dk-input dk-select"
                value={field}
                onChange={(e) => setField(e.target.value as IdField)}
              >
                <option value="sis_user_id">
                  Student ID from the school (SIS ID), e.g. {students.find((s) => s.sis_user_id)?.sis_user_id}
                </option>
                <option value="login_id">Canvas login, e.g. {students.find((s) => s.login_id)?.login_id}</option>
              </select>
            </label>
          )}
          <p className="muted small">
            {pluralize(roster.ids.length, "student")} on the roster. Tell students to type this ID when they join.
          </p>
          {roster.missing.length > 0 && (
            <Banner tone="warn" title={`${pluralize(roster.missing.length, "student")} without this ID in Canvas`}>
              {roster.missing.map((s) => s.name).join(", ")} can't join unless you switch to pasting IDs.
            </Banner>
          )}
        </>
      )}
    </div>
  );
}
