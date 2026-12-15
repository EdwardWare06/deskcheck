import { useCallback, useEffect, useState } from "react";
import type { ResultsTable } from "@deskcheck/protocol";
import { Banner, Button, EmptyState, MenuButton, Progress, Segmented, Tag, cx, pluralize, toast } from "@deskcheck/ui";
import { instructorApi } from "../api";
import { pickCsvPath } from "../dialogs";
import { GRADES_CHANGED, onboarding, useResource } from "../data";
import { formatPoints } from "../workspace";
import { canvasStatusResource } from "../canvas/data";
import { CanvasExportDialog } from "../canvas/CanvasExportDialog";
import { CanvasTokenDialog } from "../canvas/CanvasSettings";
import { QuestionStatsView } from "./QuestionStats";
import { STATUS } from "./status";
import "../pools.css";

function csvCell(value: string | number): string {
  const s = String(value);
  // Quote anything with separators, quotes or newlines; guard against formula injection in spreadsheets.
  const safe = /^[=+\-@\t\r]/.test(s) ? `'${s}` : s;
  return /[",\n\r]/.test(safe) ? `"${safe.replace(/"/g, '""')}"` : safe;
}

/** What a cell says for a question the student wasn't given (question pools). */
const NOT_ASSIGNED = "Not assigned";

/** Whether students' exams are worth different totals (pools with unequal points). */
function totalsVary(table: ResultsTable): boolean {
  return table.students.some((s) => s.total_points !== table.total_points);
}

export function toCsv(table: ResultsTable): string {
  const varying = totalsVary(table);
  const header = [
    "Name",
    "Student ID",
    "Status",
    "Submitted",
    ...table.questions.map((q, i) => `Q${i + 1}${q.title ? ` ${q.title}` : ""} (/${formatPoints(q.points)})`),
    varying ? "Total" : `Total (/${formatPoints(table.total_points)})`,
    ...(varying ? ["Out of"] : []),
    "Questions not graded yet",
    "Flags",
    "Notices",
    "Comments",
  ];
  const rows = table.students.map((s) => [
    s.name,
    s.student_id,
    STATUS[s.status].label,
    s.submitted_at ? new Date(s.submitted_at).toISOString() : "",
    ...table.questions.map((_, i) => {
      if (s.outcomes[i] === null) return NOT_ASSIGNED;
      const p = s.scores[i];
      return p === null || p === undefined ? "" : formatPoints(p);
    }),
    formatPoints(s.points),
    ...(varying ? [formatPoints(s.total_points)] : []),
    s.ungraded,
    s.flags,
    s.notices,
    table.questions.flatMap((_, i) => (s.comments[i] ? [`Q${i + 1}: ${s.comments[i]}`] : [])).join("\n"),
  ]);
  return [header, ...rows].map((r) => r.map(csvCell).join(",")).join("\r\n") + "\r\n";
}

export function Results({
  sessionId,
  fetch,
  selected,
  onSelect,
  onGrade,
}: {
  sessionId: string;
  fetch(): Promise<ResultsTable>;
  selected?: string | null;
  /** Clicking a student opens their details. */
  onSelect?: (key: string) => void;
  /** Open grading, at a question if one was clicked. */
  onGrade?: (questionId?: string) => void;
}) {
  const [table, setTable] = useState<ResultsTable | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [view, setView] = useState<"scores" | "stats">("scores");
  const [canvasOpen, setCanvasOpen] = useState(false);
  const [connecting, setConnecting] = useState(false);
  const canvas = useResource(canvasStatusResource);

  const load = useCallback(async () => {
    try {
      setTable(await fetch());
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, [fetch]);

  useEffect(() => {
    void load();
    const reload = () => void load();
    window.addEventListener(GRADES_CHANGED, reload);
    return () => window.removeEventListener(GRADES_CHANGED, reload);
  }, [load]);

  const exportCsv = async () => {
    if (!table) return;
    try {
      const path = await pickCsvPath(table.exam_title.replace(/[^\w\- ]+/g, "").trim() || "results");
      if (!path) return;
      await instructorApi.saveCsv(path, toCsv(table));
      onboarding.mark("exported");
      toast(`Saved ${path.split(/[\\/]/).pop()}`);
    } catch (e) {
      toast(`Couldn't save the CSV: ${String(e)}`, "danger");
    }
  };

  if (error) {
    return (
      <Banner tone="danger" title="Couldn't load results">
        {error}
      </Banner>
    );
  }
  if (!table) return <Progress label="Loading results" />;

  const submitted = table.students.filter((s) => s.status === "submitted").length;
  const counted = table.students.filter((s) => s.status !== "removed");
  const left = counted.reduce((n, s) => n + s.ungraded, 0);

  return (
    <div className="results">
      <div className="results__head">
        <Segmented<"scores" | "stats">
          label="Show"
          value={view}
          onChange={setView}
          options={[
            { value: "scores", label: "Scores", icon: "table" },
            { value: "stats", label: "Question stats", icon: "graph" },
          ]}
        />
        <p className="muted results__summary">
          {submitted} of {pluralize(table.students.length, "student")} submitted.{" "}
          {counted.length === 0
            ? ""
            : left === 0
              ? "Every answer has points."
              : `${left} ${left === 1 ? "answer needs" : "answers need"} grading by hand (written answers and code).`}
        </p>
        <div className="results__actions">
          <Button size="sm" icon="refresh" onClick={() => void load()}>
            Refresh
          </Button>
          {onGrade && (
            <Button
              size="sm"
              variant={left > 0 ? "primary" : "secondary"}
              icon="checklist"
              disabled={table.students.length === 0}
              onClick={() => onGrade()}
            >
              Grade answers
            </Button>
          )}
          <MenuButton
            label="Export"
            icon="export"
            size="sm"
            variant={left > 0 && onGrade ? "secondary" : "primary"}
            items={[
              {
                label: "Canvas…",
                icon: "cloud-upload",
                hint: canvas.data?.connected
                  ? "Send grades to a course's gradebook"
                  : "Connect your Canvas account first",
                disabled: table.students.length === 0,
                onSelect: () => (canvas.data?.connected ? setCanvasOpen(true) : setConnecting(true)),
              },
              {
                label: "CSV file…",
                icon: "desktop-download",
                hint: "For a spreadsheet or another gradebook",
                disabled: table.students.length === 0,
                onSelect: () => void exportCsv(),
              },
            ]}
          >
            Export…
          </MenuButton>
        </div>
      </div>
      <CanvasTokenDialog
        open={connecting}
        reason="missing"
        onClose={() => setConnecting(false)}
        onConnected={() => {
          setConnecting(false);
          setCanvasOpen(true);
        }}
      />
      {table.students.length > 0 && (
        <CanvasExportDialog
          open={canvasOpen}
          sessionId={sessionId}
          table={table}
          onClose={() => setCanvasOpen(false)}
        />
      )}
      {view === "stats" && table.students.length > 0 ? (
        <QuestionStatsView sessionId={sessionId} table={table} onGrade={onGrade} />
      ) : table.students.length === 0 ? (
        <EmptyState icon="person" title="No students joined">
          Results appear here as students submit.
        </EmptyState>
      ) : (
        <div className="results__scroll">
          <table className="data-table results-grid">
            <thead>
              <tr>
                <th scope="col">Student</th>
                <th scope="col">Status</th>
                {table.questions.map((q, i) => (
                  <th key={q.id} scope="col" className="num" title={q.title ?? `Question ${i + 1}`}>
                    {onGrade ? (
                      <button className="results-grid__q" onClick={() => onGrade(q.id)}>
                        Q{i + 1}
                      </button>
                    ) : (
                      `Q${i + 1}`
                    )}
                    <div className="muted small">/{formatPoints(q.points)}</div>
                  </th>
                ))}
                <th scope="col" className="num">
                  Total
                  <div className="muted small">
                    {totalsVary(table) ? "varies" : `/${formatPoints(table.total_points)}`}
                  </div>
                </th>
                <th scope="col">Flags</th>
              </tr>
            </thead>
            <tbody>
              {table.students.map((s) => (
                <tr
                  key={s.key}
                  data-row-key={s.key}
                  className={cx(onSelect && "students-table__row", s.key === selected && "students-table__row--on")}
                  onClick={onSelect && (() => onSelect(s.key))}
                >
                  <td>
                    {s.name}
                    <div className="muted small mono">{s.student_id}</div>
                  </td>
                  <td>{STATUS[s.status].label}</td>
                  {table.questions.map((q, i) => {
                    const o = s.outcomes[i];
                    if (o === null) {
                      return (
                        <td key={q.id} className="num pool-unassigned" title="This student wasn't given this question">
                          {NOT_ASSIGNED.toLowerCase()}
                        </td>
                      );
                    }
                    const p = s.scores[i];
                    const hand = s.by_hand[i];
                    const title = hand
                      ? `Graded by you${s.comments[i] ? `: ${s.comments[i]}` : ""}`
                      : o?.status === "graded"
                        ? o.detail
                        : "Not graded yet";
                    return (
                      <td key={q.id} className={cx("num mono", hand && "results-grid__hand")} title={title}>
                        {p === null || p === undefined ? <span className="muted">–</span> : formatPoints(p)}
                      </td>
                    );
                  })}
                  <td className="num mono">
                    <strong>{formatPoints(s.points)}</strong>
                    {s.total_points !== table.total_points && (
                      <span className="muted small"> /{formatPoints(s.total_points)}</span>
                    )}
                    {s.ungraded > 0 && <div className="muted small results-grid__left">{s.ungraded} to grade</div>}
                  </td>
                  <td>{s.flags > 0 ? <Tag tone="danger">{s.flags}</Tag> : <span className="muted">0</span>}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}
