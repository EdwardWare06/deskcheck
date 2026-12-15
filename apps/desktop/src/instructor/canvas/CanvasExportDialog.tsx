import { useEffect, useMemo, useState } from "react";
import type {
  CanvasAssignment,
  CanvasCourse,
  CanvasExportResult,
  CanvasGrade,
  CanvasStudent,
  ResultsTable,
  SessionCanvasLink,
} from "@deskcheck/protocol";
import { Banner, Button, Checkbox, Dialog, Icon, Progress, TextField, pluralize, toast } from "@deskcheck/ui";
import { formatPoints } from "../workspace";
import { useResource } from "../data";
import { canvasApi, tokenProblem } from "./api";
import { canvasCoursesResource } from "./data";
import { CanvasTokenDialog } from "./CanvasSettings";
import { CoursePicker } from "./CoursePicker";
import { matchStudents } from "./match";
import "./canvas.css";

/** Every comment a student got, one line per question. */
export function studentComment(table: ResultsTable, i: number): string | null {
  const s = table.students[i]!;
  const lines = table.questions.flatMap((q, j) =>
    s.comments[j] ? [`Q${j + 1}${q.title ? ` (${q.title})` : ""}: ${s.comments[j]}`] : [],
  );
  return lines.length > 0 ? lines.join("\n") : null;
}

const NOT_SENT = "";

export function CanvasExportDialog({
  open,
  sessionId,
  table,
  onClose,
}: {
  open: boolean;
  sessionId: string;
  table: ResultsTable;
  onClose(): void;
}) {
  const [link, setLink] = useState<SessionCanvasLink | null>(null);
  const [course, setCourse] = useState<CanvasCourse | null>(null);
  const [roster, setRoster] = useState<CanvasStudent[] | null>(null);
  const [assignments, setAssignments] = useState<CanvasAssignment[] | null>(null);
  const [mode, setMode] = useState<"new" | "existing">("new");
  const [assignmentId, setAssignmentId] = useState("");
  const [name, setName] = useState(table.exam_title);
  const [points, setPoints] = useState(formatPoints(table.total_points));
  const [manual, setManual] = useState<Record<string, string>>({});
  const [includeUngraded, setIncludeUngraded] = useState(false);
  const [comments, setComments] = useState(true);
  const [hide, setHide] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<CanvasExportResult | null>(null);
  // Set when Canvas has no token or refused the stored one (it expired).
  const [reconnect, setReconnect] = useState<"missing" | "rejected" | null>(null);
  // Changes after a new token is stored, to load the class list again.
  const [connection, setConnection] = useState(0);
  const courses = useResource(canvasCoursesResource);

  const fail = (e: unknown) => {
    const problem = tokenProblem(e);
    if (problem) setReconnect(problem);
    else setError(String(e));
  };

  useEffect(() => {
    if (!open) return;
    const problem = courses.error ? tokenProblem(courses.error) : null;
    if (problem) setReconnect(problem);
  }, [open, courses.error]);

  // Start from the course (and assignment) this session was linked to before.
  useEffect(() => {
    if (!open) return;
    setResult(null);
    setError(null);
    setReconnect(null);
    setManual({});
    let stale = false;
    void Promise.all([canvasApi.sessionLink(sessionId).catch(() => null), canvasCoursesResource.refresh()]).then(
      ([l]) => {
        if (stale) return;
        setLink(l);
        const courses = canvasCoursesResource.get().data ?? [];
        const c = l ? courses.find((x) => x.id === l.course_id) : undefined;
        setCourse(c ?? null);
        if (l?.assignment_id) {
          setMode("existing");
          setAssignmentId(l.assignment_id);
          setComments(!l.comments_sent);
        }
      },
    );
    return () => {
      stale = true;
    };
  }, [open, sessionId]);

  useEffect(() => {
    setRoster(null);
    setAssignments(null);
    if (!course) return;
    let stale = false;
    Promise.all([canvasApi.students(course.id), canvasApi.assignments(course.id)]).then(
      ([s, a]) => {
        if (stale) return;
        setRoster(s);
        setAssignments(a);
      },
      (e) => !stale && fail(e),
    );
    return () => {
      stale = true;
    };
  }, [course, connection]); // eslint-disable-line react-hooks/exhaustive-deps

  const students = table.students.map((s, i) => ({ ...s, index: i })).filter((s) => s.status !== "removed");
  const matches = useMemo(() => (roster ? matchStudents(students, roster) : new Map()), [roster, students.length]); // eslint-disable-line react-hooks/exhaustive-deps

  const canvasFor = (key: string): string => manual[key] ?? matches.get(key)?.canvasId ?? NOT_SENT;
  const unmatched = students.filter((s) => !matches.get(s.key));
  const ungraded = students.filter((s) => s.ungraded > 0);
  const sending = students.filter((s) => canvasFor(s.key) && (includeUngraded || s.ungraded === 0));
  const used = new Map<string, number>();
  for (const s of sending) used.set(canvasFor(s.key), (used.get(canvasFor(s.key)) ?? 0) + 1);
  const doubled = [...used.values()].some((n) => n > 1);

  const existing = assignments?.find((a) => a.id === assignmentId);
  const pointsNum = Number(points);
  const targetOk = mode === "new" ? name.trim() !== "" && pointsNum > 0 : existing !== undefined;
  const canSend = course && roster && targetOk && sending.length > 0 && !doubled && !busy;

  const send = async () => {
    if (!course || !canSend) return;
    setBusy(true);
    setError(null);
    try {
      const grades: CanvasGrade[] = sending.map((s) => ({
        user_id: canvasFor(s.key),
        points: s.points,
        comment: comments ? studentComment(table, s.index) : null,
      }));
      const r = await canvasApi.exportGrades(
        sessionId,
        course.id,
        course.name,
        mode === "new" ? { kind: "new", name: name.trim(), points: pointsNum } : { kind: "existing", id: assignmentId },
        grades,
        hide,
      );
      setResult(r);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  if (reconnect) {
    return (
      <CanvasTokenDialog
        open={open}
        reason={reconnect}
        onClose={onClose}
        onConnected={() => {
          setReconnect(null);
          setError(null);
          setConnection((n) => n + 1);
        }}
      />
    );
  }

  if (result) {
    return (
      <Dialog
        open={open}
        title="Sent to Canvas"
        onClose={onClose}
        width={520}
        footer={
          <Button variant="primary" onClick={onClose}>
            Done
          </Button>
        }
      >
        <div className="canvas-export">
          <p>
            <Icon name="pass-filled" className="settings__ok" /> {pluralize(result.graded, "grade")} sent to “
            {result.assignment_name}”.
          </p>
          {result.hidden ? (
            <p className="muted">
              Students can't see them yet. Post them from the assignment's gradebook column when you're ready.
            </p>
          ) : (
            result.warning && (
              <Banner tone="warn" title="Grades may already be visible">
                {result.warning}
              </Banner>
            )
          )}
          <div className="canvas-export__url">
            <code className="dk-selectable">{result.assignment_url}</code>
            <Button
              size="sm"
              icon="copy"
              onClick={() =>
                void navigator.clipboard.writeText(result.assignment_url).then(() => toast("Link copied."))
              }
            >
              Copy link
            </Button>
          </div>
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      open={open}
      title="Send grades to Canvas"
      onClose={onClose}
      dismissable={!busy}
      width={620}
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button variant="primary" icon="cloud-upload" disabled={!canSend} onClick={() => void send()}>
            {busy ? "Sending…" : `Send ${pluralize(sending.length, "grade")}`}
          </Button>
        </>
      }
    >
      <div className="canvas-export">
        <CoursePicker value={course?.id ?? null} onChange={setCourse} />

        {course && !roster && !error && <Progress label="Loading the class list and assignments" />}

        {course && assignments && (
          <fieldset className="canvas-export__target">
            <legend className="dk-field__label">Assignment</legend>
            <label className="dk-check">
              <input type="radio" checked={mode === "new"} onChange={() => setMode("new")} />
              <span className="dk-check__label">Create a new assignment</span>
            </label>
            {mode === "new" && (
              <div className="canvas-export__new">
                <TextField label="Name" value={name} onChange={(e) => setName(e.target.value)} />
                <TextField
                  label="Points"
                  inputMode="decimal"
                  className="dk-input--mono"
                  value={points}
                  onChange={(e) => setPoints(e.target.value)}
                />
              </div>
            )}
            <label className="dk-check">
              <input
                type="radio"
                checked={mode === "existing"}
                disabled={assignments.length === 0}
                onChange={() => setMode("existing")}
              />
              <span className="dk-check__label">
                Use an assignment that's already in Canvas{assignments.length === 0 ? " (this course has none)" : ""}
              </span>
            </label>
            {mode === "existing" && (
              <select
                className="dk-input dk-select"
                aria-label="Assignment"
                value={assignmentId}
                onChange={(e) => setAssignmentId(e.target.value)}
              >
                <option value="" disabled>
                  Choose an assignment
                </option>
                {assignments.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.name}
                    {a.points_possible != null ? ` (${formatPoints(a.points_possible)} pts)` : ""}
                    {a.published ? "" : " (unpublished)"}
                  </option>
                ))}
              </select>
            )}
            {mode === "existing" && existing && existing.points_possible !== table.total_points && (
              <p className="small canvas-export__note">
                <Icon name="warning" /> It's worth {formatPoints(existing.points_possible ?? 0)} points in Canvas and{" "}
                {formatPoints(table.total_points)} here. Scores are sent as points, unchanged.
              </p>
            )}
            {mode === "existing" && existing && link?.assignment_id === existing.id && link.exported_at && (
              <p className="small muted">
                You sent grades here before. Sending again replaces them
                {link.comments_sent ? "; comments would be added a second time" : ""}.
              </p>
            )}
          </fieldset>
        )}

        {roster && (
          <div className="canvas-export__students">
            <div className="dk-field__label">Students</div>
            <p className="small muted">
              {students.length - unmatched.length} of {pluralize(students.length, "student")} matched to the Canvas
              class list by student ID{[...matches.values()].some((m) => m?.via === "name") ? " or name" : ""}.
            </p>
            {unmatched.length > 0 && (
              <table className="canvas-export__pairs">
                <tbody>
                  {unmatched.map((s) => (
                    <tr key={s.key}>
                      <td>
                        {s.name}
                        <div className="muted small mono">{s.student_id}</div>
                      </td>
                      <td>
                        <select
                          className="dk-input dk-select"
                          aria-label={`Canvas student for ${s.name}`}
                          value={canvasFor(s.key)}
                          onChange={(e) => setManual({ ...manual, [s.key]: e.target.value })}
                        >
                          <option value={NOT_SENT}>Don't send</option>
                          {roster.map((c) => (
                            <option key={c.id} value={c.id}>
                              {c.sortable_name ?? c.name}
                              {c.sis_user_id ? ` · ${c.sis_user_id}` : ""}
                            </option>
                          ))}
                        </select>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
            {doubled && (
              <Banner tone="danger" title="Two students are paired with the same Canvas student">
                Change one of them, or choose Don't send.
              </Banner>
            )}
            {ungraded.length > 0 && (
              <Checkbox
                label={`Also send the ${pluralize(ungraded.length, "student")} with answers that don't have points yet`}
                hint="Their totals would leave those answers out. Otherwise they're skipped and you can send them later."
                checked={includeUngraded}
                onChange={setIncludeUngraded}
              />
            )}
          </div>
        )}

        {roster && (
          <div className="canvas-export__options">
            <Checkbox
              label="Hide the grades until I post them in Canvas"
              hint="Students see nothing until you post the assignment's grades from the gradebook."
              checked={hide}
              onChange={setHide}
            />
            <Checkbox
              label="Include my grading comments"
              hint="Each student gets one Canvas comment listing your comments by question."
              checked={comments}
              onChange={setComments}
            />
          </div>
        )}

        {error && (
          <Banner tone="danger" title="Couldn't send the grades">
            {error}
          </Banner>
        )}
      </div>
    </Dialog>
  );
}
