import { useEffect, useMemo, useState } from "react";
import type { ExamDocument, ExamSummary, Question } from "@deskcheck/protocol";
import { Button, EmptyState, Icon, MenuButton, Progress, Tag, cx, pluralize } from "@deskcheck/ui";
import { instructorApi } from "../api";
import { examsResource, sessionsResource, useResource } from "../data";
import { QUESTION_TYPES } from "../editor/model";
import { formatDate, formatDateTime, formatPoints, pointsLabel, useWorkspace } from "../workspace";
import { useExamActions } from "./examActions";

type Sort = "recent" | "title";

export function ExamsPage() {
  const w = useWorkspace();
  const exams = useResource(examsResource);
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<Sort>("recent");
  const [selected, setSelected] = useState<string | null>(null);
  const actions = useExamActions();

  const list = useMemo(() => {
    const q = query.trim().toLowerCase();
    const all = (exams.data ?? []).filter(
      (e) => !q || e.title.toLowerCase().includes(q) || (e.course ?? "").toLowerCase().includes(q),
    );
    return all.sort((a, b) => (sort === "recent" ? b.modified - a.modified : a.title.localeCompare(b.title)));
  }, [exams.data, query, sort]);

  const current = list.find((e) => e.id === selected) ?? list[0] ?? null;

  if (!exams.data) return <Progress label="Loading exams" />;

  if (exams.data.length === 0) {
    return (
      <div className="page-wide">
        <PageHead />
        <div className="dk-card">
          <EmptyState
            icon="file-code"
            title="No exams yet"
            actions={
              <>
                <Button icon="folder-opened" onClick={w.importExam}>
                  Import…
                </Button>
                <Button variant="primary" icon="add" onClick={w.newExam}>
                  New exam
                </Button>
              </>
            }
          >
            Write one here with multiple choice, written and code questions, or import an exam file a colleague shared.
          </EmptyState>
        </div>
      </div>
    );
  }

  return (
    <div className="master-detail">
      <section className="master">
        <div className="master__head">
          <PageHead />
          <div className="master__tools">
            <div className="search">
              <Icon name="search" />
              <input
                className="search__input"
                placeholder="Search exams"
                aria-label="Search exams"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
              />
            </div>
            <MenuButton
              label="Sort"
              icon="list-filter"
              items={[
                {
                  label: "Recently edited",
                  icon: sort === "recent" ? "check" : "blank",
                  onSelect: () => setSort("recent"),
                },
                { label: "Title", icon: sort === "title" ? "check" : "blank", onSelect: () => setSort("title") },
              ]}
            />
          </div>
        </div>
        <ul className="master__list" role="listbox" aria-label="Exams">
          {list.length === 0 && <li className="master__none muted">No exams match “{query}”.</li>}
          {list.map((e) => (
            <li key={e.id} role="option" aria-selected={e.id === current?.id}>
              <button
                type="button"
                className={cx("exam-row", e.id === current?.id && "exam-row--on")}
                onClick={() => setSelected(e.id)}
                onDoubleClick={() => w.openExam(e.id)}
              >
                <span className="exam-row__icon">
                  <Icon name="file-code" />
                </span>
                <span className="exam-row__main">
                  <span className="exam-row__title">{e.title || "Untitled exam"}</span>
                  <span className="exam-row__meta">
                    {e.course && <>{e.course} · </>}
                    {pluralize(e.question_count, "question")} · {pointsLabel(e.total_points)}
                  </span>
                </span>
                <span className="exam-row__side">
                  <ExamState exam={e} />
                  <span className="exam-row__date">{formatDate(e.modified)}</span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      </section>
      <section className="detail">
        {current && <ExamDetail key={current.id} summary={current} actions={actions.menu} />}
      </section>
      {actions.dialogs}
    </div>
  );
}

function PageHead() {
  const w = useWorkspace();
  return (
    <div className="page-head">
      <div>
        <h1 className="dk-page-title">Exams</h1>
        <p className="page-head__lede">Saved on this computer as plain-text files you can export and share.</p>
      </div>
      <div className="page-head__actions">
        <Button icon="folder-opened" onClick={w.importExam}>
          Import…
        </Button>
        <Button variant="primary" icon="add" onClick={w.newExam}>
          New exam
        </Button>
      </div>
    </div>
  );
}

export function ExamState({ exam }: { exam: ExamSummary }) {
  if (exam.unreadable)
    return (
      <Tag tone="danger" icon="error">
        Can't be read
      </Tag>
    );
  if (exam.errors > 0)
    return (
      <Tag tone="danger" icon="error">
        {pluralize(exam.errors, "problem")}
      </Tag>
    );
  if (exam.question_count === 0) return <Tag>Draft</Tag>;
  return (
    <Tag tone="ok" icon="pass">
      Ready
    </Tag>
  );
}

function typeInfo(q: Question) {
  return QUESTION_TYPES.find((t) => t.type === q.type) ?? QUESTION_TYPES[0]!;
}

function excerpt(text: string, max = 90): string {
  const plain = text
    .replace(/```[\s\S]*?```/g, " [code] ")
    .replace(/[`*_#>]/g, "")
    .replace(/\s+/g, " ")
    .trim();
  return plain.length > max ? `${plain.slice(0, max - 1)}…` : plain;
}

function ExamDetail({
  summary,
  actions,
}: {
  summary: ExamSummary;
  actions(e: ExamSummary): ReturnType<ReturnType<typeof useExamActions>["menu"]>;
}) {
  const w = useWorkspace();
  const sessions = useResource(sessionsResource);
  const [doc, setDoc] = useState<ExamDocument | null>(null);

  useEffect(() => {
    let cancelled = false;
    instructorApi.libraryRead(summary.id).then(
      (d) => !cancelled && setDoc(d),
      () => {},
    );
    return () => {
      cancelled = true;
    };
  }, [summary.id, summary.modified]);

  const exam = doc?.exam ?? null;
  const history = (sessions.data ?? []).filter((s) => s.exam_id === summary.id);
  const ready = !summary.unreadable && summary.errors === 0 && summary.question_count > 0;
  const liveHere = w.live !== null;

  const byType = QUESTION_TYPES.map((t) => {
    const qs = exam?.questions.filter((q) => q.type === t.type) ?? [];
    return { ...t, count: qs.length, points: qs.reduce((n, q) => n + q.points, 0) };
  }).filter((t) => t.count > 0);

  return (
    <div className="detail__inner">
      <header className="detail__head">
        <div className="detail__titles">
          {summary.course && <div className="dk-kicker">{summary.course}</div>}
          <h2 className="detail__title dk-display">{summary.title || "Untitled exam"}</h2>
          <div className="detail__sub muted">Edited {formatDateTime(summary.modified)}</div>
        </div>
        <div className="detail__actions">
          <Button icon="edit" onClick={() => w.openExam(summary.id)}>
            Edit
          </Button>
          <Button
            variant="primary"
            icon="broadcast"
            disabled={!ready || liveHere}
            title={liveHere ? "Another exam is live" : !ready ? "Fix the exam's problems first" : undefined}
            onClick={() => w.hostExam(summary.id)}
          >
            Host…
          </Button>
          <MenuButton label="More actions" items={actions(summary)} variant="secondary" size="md" />
        </div>
      </header>

      <div className="dk-stats">
        <Stat value={summary.question_count} label={summary.question_count === 1 ? "question" : "questions"} />
        <Stat value={formatPoints(summary.total_points)} label={summary.total_points === 1 ? "point" : "points"} />
        <Stat value={summary.duration_minutes} label="minutes" />
        <Stat value={history.length} label={history.length === 1 ? "time hosted" : "times hosted"} />
      </div>

      {(summary.unreadable || summary.errors > 0) && (
        <div className="callout callout--danger">
          <Icon name="error" />
          <div>
            <strong>
              {summary.unreadable
                ? "The exam file can't be read."
                : `${pluralize(summary.errors, "problem")} to fix before hosting.`}
            </strong>{" "}
            <button type="button" className="link-button" onClick={() => w.openExam(summary.id)}>
              Open in the editor
            </button>
          </div>
        </div>
      )}

      <div className="detail__grid">
        <section className="dk-card">
          <div className="dk-card__head">
            <span className="dk-card__title">
              <Icon name="list-ordered" />
              Questions
            </span>
            {byType.length > 0 && (
              <span className="type-mix" aria-label="Points by question type">
                {byType.map((t) => (
                  <span
                    key={t.type}
                    className="type-mix__item"
                    title={`${t.label}: ${pluralize(t.count, "question")}, ${pointsLabel(t.points)}`}
                  >
                    <Icon name={t.icon} /> {t.count}
                  </span>
                ))}
              </span>
            )}
          </div>
          {!doc ? (
            <div className="dk-card__body muted">Loading…</div>
          ) : !exam || exam.questions.length === 0 ? (
            <EmptyState
              icon="list-ordered"
              title="No questions yet"
              actions={
                <Button size="sm" onClick={() => w.openExam(summary.id)}>
                  Add questions
                </Button>
              }
            />
          ) : (
            <ol className="outline">
              {exam.questions.map((q, i) => {
                const t = typeInfo(q);
                return (
                  <li key={q.id} className="outline__item">
                    <span className="outline__num">{i + 1}</span>
                    <Icon name={t.icon} className="outline__icon" label={t.label} />
                    <span className="outline__text">
                      <span className="outline__title">
                        {q.title || excerpt(q.prompt, 70) || <span className="muted">No prompt yet</span>}
                      </span>
                      {q.title && q.prompt && <span className="outline__prompt">{excerpt(q.prompt)}</span>}
                    </span>
                    <span className="outline__points mono">{formatPoints(q.points)}</span>
                  </li>
                );
              })}
            </ol>
          )}
        </section>

        <div className="detail__side">
          {exam && (
            <section className="dk-card">
              <div className="dk-card__head">
                <span className="dk-card__title">
                  <Icon name="settings" />
                  During the exam
                </span>
              </div>
              <ul className="facts">
                <Fact icon="watch" label="Time limit" value={`${exam.duration_minutes} minutes`} />
                <Fact
                  icon="list-ordered"
                  label="Question order"
                  value={exam.settings.shuffle_questions ? "Shuffled per student" : "As written"}
                />
                <Fact
                  icon="shield"
                  label="When something is flagged"
                  value={exam.settings.integrity.hold_on_flag ? "Pause the student" : "Record it only"}
                />
                <Fact
                  icon="circle-slash"
                  label="Blocked apps"
                  value={
                    exam.settings.integrity.blocked_apps.length === 0
                      ? "Default list"
                      : pluralize(exam.settings.integrity.blocked_apps.length, "app")
                  }
                />
                <Fact
                  icon="code"
                  label="Editor help"
                  value={
                    [
                      exam.settings.editor.auto_close_brackets && "brackets",
                      exam.settings.editor.auto_indent && "indent",
                      exam.settings.editor.word_suggestions && "suggestions",
                    ]
                      .filter(Boolean)
                      .join(", ") || "None"
                  }
                />
              </ul>
            </section>
          )}

          <section className="dk-card">
            <div className="dk-card__head">
              <span className="dk-card__title">
                <Icon name="history" />
                Hosted
              </span>
            </div>
            {history.length === 0 ? (
              <p className="dk-card__body muted small">Not hosted yet. Sessions you run with this exam show up here.</p>
            ) : (
              <ul className="mini-list">
                {history.slice(0, 5).map((s) => (
                  <li key={s.id}>
                    <button type="button" className="mini-list__item" onClick={() => w.openSession(s)}>
                      <span>{formatDateTime(s.created_at)}</span>
                      <span className="muted small">
                        {s.stats ? `${s.stats.submitted}/${s.stats.students} submitted` : "No data"}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}

function Stat({ value, label }: { value: string | number; label: string }) {
  return (
    <div className="dk-stat">
      <span className="dk-stat__value">{value}</span>
      <span className="dk-stat__label">{label}</span>
    </div>
  );
}

function Fact({ icon, label, value }: { icon: string; label: string; value: string }) {
  return (
    <li className="facts__item">
      <Icon name={icon} />
      <span className="facts__label">{label}</span>
      <span className="facts__value">{value}</span>
    </li>
  );
}
