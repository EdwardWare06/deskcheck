import { useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState, type RefObject } from "react";
import type {
  Answer,
  GradingEntry,
  GradingProgress,
  GradingSheet,
  Question,
  TestReport,
  TestResult,
} from "@deskcheck/protocol";
import { Markdown, TYPE_LABELS, languageForFence, monaco, useColorizeVersion } from "@deskcheck/exam-ui";
import { Banner, Button, EmptyState, Icon, Progress, Segmented, Tag, cx, toast } from "@deskcheck/ui";
import { instructorApi } from "../api";
import { gradesChanged } from "../data";
import { formatPoints, pointsLabel } from "../workspace";
import { STATUS } from "./status";
import { RunAllTests } from "./RunAllTests";
import { reportKey, testReports } from "./testReports";
import { anonymousNames, groupAnswers, type AnswerGroup } from "./groups";
import { prefs, usePrefs } from "../../settings/prefs";
import { useChord, useKeybinds } from "../../settings/keys";
import { usePaletteItems, type PaletteItem } from "../shell/CommandPalette";

/** What keyboard shortcuts can do to the open grading form. */
type PanelHandle = { setPoints(points: number): void; focusComment(): void };

/** The points that count for an entry right now, if any. */
function currentPoints(e: GradingEntry): number | null {
  if (e.grade) return e.grade.points;
  return e.auto.status === "graded" ? e.auto.points : null;
}

/**
 * Grade one question across every student, then the next. Answers that are
 * graded automatically can be overridden; the rest wait for a person.
 */
export function GradeTab({
  sessionId,
  examTitle,
  question,
  nonce,
}: {
  sessionId: string;
  examTitle: string;
  /** The question to open on, when the tab was opened from a results column. */
  question?: string;
  nonce: number;
}) {
  const [progress, setProgress] = useState<GradingProgress[] | null>(null);
  const [questionId, setQuestionId] = useState<string | null>(question ?? null);
  const [sheet, setSheet] = useState<GradingSheet | null>(null);
  const [studentKey, setStudentKey] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** Bumped when grades change outside the panel (all tests run, points applied). */
  const [reloads, setReloads] = useState(0);
  const shownQuestion = useRef<string | null>(null);
  /** Moving to another question to find answers without points: start on the first. */
  const wantUngraded = useRef(false);
  const p = usePrefs();
  const [grouped, setGrouped] = useState(p.groupAnswers);
  const [groupKey, setGroupKey] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const panel = useRef<PanelHandle | null>(null);

  const loadProgress = useCallback(
    () =>
      instructorApi.gradingProgress(sessionId).then(
        (p) => {
          setProgress(p);
          return p;
        },
        (e) => {
          setError(String(e));
          return null;
        },
      ),
    [sessionId],
  );

  // Open on the requested question, else the first one that needs a person.
  useEffect(() => {
    void loadProgress().then((p) => {
      if (!p) return;
      setQuestionId(
        (current) =>
          question ?? current ?? (p.find((q) => q.needs_hand && q.graded < q.students) ?? p[0])?.question_id ?? null,
      );
    });
  }, [loadProgress, question, nonce]);

  useEffect(() => {
    if (!questionId) return;
    let stale = false;
    // A reload of the same question keeps showing the old sheet meanwhile.
    if (shownQuestion.current !== questionId) {
      setSheet(null);
      setGroupKey(null);
    }
    shownQuestion.current = questionId;
    instructorApi.gradingSheet(sessionId, questionId).then(
      (s) => {
        if (stale) return;
        setSheet(s);
        const firstUngraded = wantUngraded.current;
        wantUngraded.current = false;
        setStudentKey(
          (current) =>
            (
              (firstUngraded ? undefined : s.entries.find((e) => e.key === current)) ??
              s.entries.find((e) => currentPoints(e) === null) ??
              s.entries[0]
            )?.key ?? null,
        );
      },
      (e) => !stale && setError(String(e)),
    );
    return () => {
      stale = true;
    };
  }, [sessionId, questionId, reloads]);

  const saveMany = async (
    targets: GradingEntry[],
    points: number | null,
    comment: string,
  ): Promise<GradingEntry[] | null> => {
    if (!sheet) return null;
    const done = new Set<string>();
    try {
      for (const entry of targets) {
        await instructorApi.gradeSet({
          session_id: sessionId,
          student_key: entry.key,
          question_id: sheet.question.id,
          points,
          comment: comment || null,
        });
        done.add(entry.key);
      }
    } catch (e) {
      toast(`Couldn't save the grade: ${String(e)}`, "danger");
    }
    const grade = points === null ? undefined : { points, comment: comment.trim() || undefined, at: Date.now() };
    const entries = sheet.entries.map((e) => (done.has(e.key) ? { ...e, grade } : e));
    setSheet({ ...sheet, entries });
    if (done.size > 0) {
      void loadProgress();
      gradesChanged();
    }
    return done.size === targets.length ? entries : null;
  };

  const save = async (entry: GradingEntry, points: number | null, comment: string, advance: boolean) => {
    if (!sheet) return;
    try {
      const entries = await saveMany([entry], points, comment);
      if (!entries) return;
      if (advance) {
        const i = entries.findIndex((e) => e.key === entry.key);
        const next =
          entries.slice(i + 1).find((e) => currentPoints(e) === null) ??
          entries.find((e) => currentPoints(e) === null) ??
          entries[i + 1];
        if (next) setStudentKey(next.key);
      }
    } catch (e) {
      toast(`Couldn't save the grade: ${String(e)}`, "danger");
    }
  };

  const names = useMemo(() => anonymousNames(sheet?.entries.map((e) => e.key) ?? []), [sheet]);
  const nameOf = (e: GradingEntry) => (p.hideNames ? (names.get(e.key) ?? "Student") : e.name);
  const groups = useMemo(() => (sheet && grouped ? groupAnswers(sheet.question, sheet.entries) : []), [sheet, grouped]);
  const group = groups.find((g) => g.key === groupKey) ?? groups[0] ?? null;

  const stepStudent = (step: 1 | -1) => {
    if (!sheet) return;
    if (grouped) {
      const next = groups[(group ? groups.indexOf(group) : -1) + step];
      if (next) setGroupKey(next.key);
      return;
    }
    const next = sheet.entries[sheet.entries.findIndex((e) => e.key === studentKey) + step];
    if (next) setStudentKey(next.key);
  };
  const stepQuestion = (step: 1 | -1) => {
    if (!progress) return;
    const next = progress[progress.findIndex((q) => q.question_id === questionId) + step];
    if (next) setQuestionId(next.question_id);
  };
  const nextUngraded = () => {
    if (!sheet || !progress) return;
    const i = sheet.entries.findIndex((e) => e.key === studentKey);
    const here = [...sheet.entries.slice(i + 1), ...sheet.entries.slice(0, i + 1)].find(
      (e) => currentPoints(e) === null,
    );
    if (here) {
      setGrouped(false);
      setStudentKey(here.key);
      return;
    }
    const qi = progress.findIndex((q) => q.question_id === questionId);
    const q = [...progress.slice(qi + 1), ...progress.slice(0, qi)].find((q) => q.graded < q.students);
    if (q) {
      wantUngraded.current = true;
      setQuestionId(q.question_id);
    } else {
      toast("Every answer has points.");
    }
  };

  useKeybinds(
    {
      prevStudent: () => stepStudent(-1),
      nextStudent: () => stepStudent(1),
      prevQuestion: () => stepQuestion(-1),
      nextQuestion: () => stepQuestion(1),
      nextUngraded,
      fullPoints: () => sheet && panel.current?.setPoints(sheet.question.points),
      halfPoints: () => sheet && panel.current?.setPoints(sheet.question.points / 2),
      zeroPoints: () => panel.current?.setPoints(0),
      focusComment: () => panel.current?.focusComment(),
      toggleGroups: () => setGrouped((g) => !g),
      toggleNames: () => prefs.set({ hideNames: !prefs.get().hideNames }),
    },
    { scope: rootRef },
  );

  const paletteItems = useMemo((): PaletteItem[] => {
    const students = (sheet?.entries ?? []).map((e): PaletteItem => ({
      id: `grade-student:${e.key}`,
      label: p.hideNames ? (names.get(e.key) ?? "Student") : e.name,
      detail: p.hideNames ? undefined : e.student_id,
      icon: "person",
      group: "Grading",
      run: () => {
        setGrouped(false);
        setStudentKey(e.key);
      },
    }));
    const questions = (progress ?? []).map((q, i): PaletteItem => ({
      id: `grade-question:${q.question_id}`,
      label: `Question ${i + 1}${q.title ? `: ${q.title}` : ""}`,
      detail: `${q.graded} of ${q.students} graded`,
      icon: "checklist",
      group: "Grading",
      run: () => setQuestionId(q.question_id),
    }));
    return [...students, ...questions];
  }, [sheet, progress, names, p.hideNames]);
  usePaletteItems(paletteItems, rootRef);

  if (error) {
    return (
      <div className="page-narrow">
        <Banner tone="danger" title="Couldn't open grading">
          {error}
        </Banner>
      </div>
    );
  }
  if (!progress) return <Progress label="Loading answers" />;

  const entry = sheet?.entries.find((e) => e.key === studentKey) ?? null;
  const totalLeft = progress.reduce((n, p) => n + (p.students - p.graded), 0);

  return (
    <div className="grade" ref={rootRef}>
      <nav className="grade__rail" aria-label="Questions">
        <div className="grade__rail-head">
          <div className="dk-kicker">Grading</div>
          <div className="grade__exam" title={examTitle}>
            {examTitle}
          </div>
          <div className="muted small">
            {totalLeft === 0 ? "Everything is graded." : `${totalLeft} ${totalLeft === 1 ? "answer" : "answers"} left`}
          </div>
        </div>
        <ol className="grade__questions">
          {progress.map((p, i) => {
            const done = p.students > 0 && p.graded === p.students;
            return (
              <li key={p.question_id}>
                <button
                  className={cx("grade__q", p.question_id === questionId && "grade__q--on")}
                  onClick={() => setQuestionId(p.question_id)}
                >
                  <span className="grade__q-num">{i + 1}</span>
                  <span className="grade__q-body">
                    <span className="grade__q-title">{p.title ?? `Question ${i + 1}`}</span>
                    <span className="grade__q-meta">
                      {p.needs_hand ? "By hand" : "Automatic"}
                      <span>
                        {p.graded} of {p.students}
                      </span>
                    </span>
                    <span className="grade__q-bar">
                      <span style={{ width: `${p.students ? (p.graded / p.students) * 100 : 0}%` }} />
                    </span>
                  </span>
                  {done && <Icon name="check" className="grade__q-done" />}
                </button>
              </li>
            );
          })}
        </ol>
      </nav>

      {!sheet ? (
        <Progress label="Loading answers" />
      ) : sheet.entries.length === 0 ? (
        <EmptyState icon="person" title="No students to grade">
          Answers appear here once students join and work on the exam.
        </EmptyState>
      ) : (
        <div className="grade__main">
          <QuestionHeader question={sheet.question} number={sheet.number} />
          {sheet.question.type === "code" && sheet.question.tests.length > 0 && (
            <RunAllTests
              sessionId={sessionId}
              questionId={sheet.question.id}
              entries={sheet.entries}
              onGraded={() => {
                setReloads((n) => n + 1);
                void loadProgress();
              }}
            />
          )}
          <GradeToolbar grouped={grouped} groups={groups.length} onGrouped={setGrouped} hideNames={p.hideNames} />
          <div className="grade__body">
            {grouped ? (
              <ul className="grade__students" aria-label="Groups of identical answers">
                {groups.map((g) => {
                  const pts = groupPoints(g);
                  return (
                    <li key={g.key}>
                      <button
                        className={cx("grade__student", g === group && "grade__student--on")}
                        onClick={() => setGroupKey(g.key)}
                      >
                        <span className="grade__student-name">
                          <span className="grade__group-preview">{g.preview}</span>
                          <span className="muted small">
                            {g.entries.length === 1 ? "1 student" : `${g.entries.length} students`}
                          </span>
                        </span>
                        <span className={cx("grade__student-pts mono", pts === null && "muted")}>
                          {pts === null ? "–" : pts === "mixed" ? "mixed" : formatPoints(pts)}
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            ) : (
              <ul className="grade__students" aria-label="Students">
                {sheet.entries.map((e) => {
                  const pts = currentPoints(e);
                  return (
                    <li key={e.key}>
                      <button
                        className={cx("grade__student", e.key === studentKey && "grade__student--on")}
                        onClick={() => setStudentKey(e.key)}
                      >
                        <span className="grade__student-name">
                          {nameOf(e)}
                          {!p.hideNames && <span className="muted small mono">{e.student_id}</span>}
                        </span>
                        <span className={cx("grade__student-pts mono", pts === null && "muted")}>
                          {pts === null ? "–" : formatPoints(pts)}
                          {e.grade && <Icon name="edit" className="grade__hand" label="Graded by you" />}
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
            {grouped && group && (
              <GroupPanel
                key={`${sheet.question.id}:${group.key}:${reloads}`}
                handle={panel}
                question={sheet.question}
                group={group}
                index={groups.indexOf(group)}
                count={groups.length}
                nameOf={nameOf}
                onApply={async (targets, points, comment) => {
                  const entries = await saveMany(targets, points, comment);
                  if (entries) {
                    toast(
                      `${targets.length === 1 ? "1 student" : `${targets.length} students`} given ${formatPoints(points)} ${points === 1 ? "point" : "points"}.`,
                    );
                    const i = groups.indexOf(group);
                    const next =
                      groups.slice(i + 1).find((g) => groupPoints(g) === null) ??
                      groups.find((g) => groupPoints(g) === null && g !== group);
                    if (next) setGroupKey(next.key);
                  }
                }}
                onOpenStudent={(key) => {
                  setGrouped(false);
                  setStudentKey(key);
                }}
                onStep={stepStudent}
              />
            )}
            {!grouped && entry && (
              <GradePanel
                key={`${sheet.question.id}:${entry.key}:${reloads}`}
                handle={panel}
                sessionId={sessionId}
                question={sheet.question}
                entry={entry}
                name={nameOf(entry)}
                hideId={p.hideNames}
                index={sheet.entries.indexOf(entry)}
                count={sheet.entries.length}
                onSave={(points, comment, advance) => void save(entry, points, comment, advance)}
                onStep={stepStudent}
              />
            )}
          </div>
        </div>
      )}
    </div>
  );
}

function QuestionHeader({ question, number }: { question: Question; number: number }) {
  const [open, setOpen] = useState(false);
  return (
    <header className={cx("grade__question", open && "grade__question--open")}>
      <div className="grade__question-top">
        <div>
          <div className="dk-kicker">
            Question {number} · {TYPE_LABELS[question.type]} · {pointsLabel(question.points)}
          </div>
          <h2 className="grade__question-title">{question.title ?? `Question ${number}`}</h2>
        </div>
        <Button size="sm" variant="ghost" icon={open ? "chevron-up" : "chevron-down"} onClick={() => setOpen(!open)}>
          {open ? "Hide prompt" : "Show prompt"}
        </Button>
      </div>
      {open && (
        <div className="grade__prompt">
          <Markdown source={question.prompt} />
          <AnswerKey question={question} />
        </div>
      )}
    </header>
  );
}

/** What a correct answer looks like, so it's at hand while grading. */
function AnswerKey({ question }: { question: Question }) {
  switch (question.type) {
    case "short_answer":
      return question.accept.length > 0 ? (
        <p className="small">
          <strong>Accepted:</strong>{" "}
          {question.accept
            .map((m) =>
              m.kind === "exact" ? m.value : m.kind === "regex" ? `/${m.pattern}/` : `${m.value} ± ${m.tolerance}`,
            )
            .join(" · ")}
        </p>
      ) : null;
    case "code":
      return question.tests.length > 0 ? (
        <div className="small">
          <strong>Tests</strong>
          <ul className="grade__tests">
            {question.tests.map((t) => (
              <li key={t.name}>
                {t.name}
                {t.hidden && <Tag>Hidden</Tag>}
              </li>
            ))}
          </ul>
        </div>
      ) : null;
    case "long_answer":
      return question.min_words || question.max_words ? (
        <p className="small muted">
          Length asked for: {question.min_words ?? 0}–{question.max_words ?? "any"} words
        </p>
      ) : null;
    default:
      return null;
  }
}

function GradePanel({
  handle,
  sessionId,
  question,
  entry,
  name,
  hideId,
  index,
  count,
  onSave,
  onStep,
}: {
  handle: RefObject<PanelHandle | null>;
  sessionId: string;
  question: Question;
  entry: GradingEntry;
  name: string;
  hideId: boolean;
  index: number;
  count: number;
  onSave(points: number | null, comment: string, advance: boolean): void;
  onStep(step: 1 | -1): void;
}) {
  const initial = currentPoints(entry);
  const [points, setPoints] = useState(initial === null ? "" : formatPoints(initial));
  const [comment, setComment] = useState(entry.grade?.comment ?? "");
  const pointsRef = useRef<HTMLInputElement>(null);
  const commentRef = useRef<HTMLTextAreaElement>(null);
  const prevKey = useChord("prevStudent");
  const nextKey = useChord("nextStudent");
  useImperativeHandle(handle, () => ({
    setPoints: (n) => {
      setPoints(formatPoints(n));
      pointsRef.current?.focus();
    },
    focusComment: () => commentRef.current?.focus(),
  }));

  useEffect(() => {
    pointsRef.current?.focus();
    pointsRef.current?.select();
  }, []);

  const value = points.trim() === "" ? null : Number(points);
  const invalid = value !== null && (!Number.isFinite(value) || value < 0 || value > question.points);
  const changed =
    (entry.grade ? value !== entry.grade.points : value !== null && value !== initial) ||
    comment.trim() !== (entry.grade?.comment ?? "");

  const submit = (advance: boolean) => {
    if (invalid) return;
    onSave(value, comment, advance);
  };

  return (
    <section className="grade__panel" aria-label={`${name}'s answer`}>
      <div className="grade__panel-head">
        <div>
          <h3 className="grade__who">{name}</h3>
          <div className="muted small">
            {!hideId && <span className="mono">{entry.student_id} · </span>}
            {STATUS[entry.status].label}
          </div>
        </div>
        <div className="grade__nav">
          <span className="muted small">
            {index + 1} of {count}
          </span>
          <Button
            size="sm"
            iconOnly
            icon="arrow-up"
            aria-label="Previous student"
            title={prevKey ? `Previous student (${prevKey})` : "Previous student"}
            disabled={index === 0}
            onClick={() => onStep(-1)}
          />
          <Button
            size="sm"
            iconOnly
            icon="arrow-down"
            aria-label="Next student"
            title={nextKey ? `Next student (${nextKey})` : "Next student"}
            disabled={index === count - 1}
            onClick={() => onStep(1)}
          />
        </div>
      </div>

      <div className="grade__answer dk-selectable">
        <AnswerBody question={question} answer={entry.answer} />
        {question.type === "code" && question.tests.length > 0 && entry.answer && (
          <TestRunner
            sessionId={sessionId}
            studentKey={entry.key}
            questionId={question.id}
            onUse={(p) => setPoints(formatPoints(p))}
          />
        )}
      </div>

      <form
        className="grade__form"
        onSubmit={(e) => {
          e.preventDefault();
          submit(true);
        }}
      >
        {entry.auto.status === "graded" && (
          <p className="grade__auto small">
            <Icon name="symbol-event" />
            Graded automatically: {formatPoints(entry.auto.points)} of {formatPoints(entry.auto.max_points)}
            {entry.auto.detail ? ` (${entry.auto.detail})` : ""}.
            {entry.grade ? " Your grade replaces it." : " Change the points to override it."}
          </p>
        )}
        <div className="grade__form-row">
          <label className="dk-field grade__points">
            <span className="dk-field__label">Points</span>
            <span className="grade__points-field">
              <input
                ref={pointsRef}
                data-keys="prevStudent nextStudent"
                className="dk-input mono"
                inputMode="decimal"
                value={points}
                placeholder="–"
                aria-invalid={invalid}
                onChange={(e) => setPoints(e.target.value)}
              />
              <span className="muted">/ {formatPoints(question.points)}</span>
            </span>
          </label>
          <div className="grade__quick">
            <Button size="sm" onClick={() => setPoints("0")}>
              0
            </Button>
            {question.points >= 2 && (
              <Button size="sm" onClick={() => setPoints(formatPoints(question.points / 2))}>
                Half
              </Button>
            )}
            <Button size="sm" onClick={() => setPoints(formatPoints(question.points))}>
              Full
            </Button>
          </div>
        </div>
        <label className="dk-field grade__comment">
          <span className="dk-field__label">Comment (optional, included in the export)</span>
          <textarea
            ref={commentRef}
            className="dk-input"
            rows={2}
            value={comment}
            onChange={(e) => setComment(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
                e.preventDefault();
                submit(true);
              }
            }}
          />
        </label>
        <div className="grade__actions">
          {invalid && <span className="grade__error small">Enter 0 to {formatPoints(question.points)}.</span>}
          {entry.grade && (
            <Button variant="ghost" icon="discard" onClick={() => onSave(null, "", false)}>
              {entry.auto.status === "graded" ? "Use the automatic grade" : "Clear grade"}
            </Button>
          )}
          <span className="grade__spacer" />
          <span className="muted small">
            Enter saves and moves on · {nextKey ? `${prevKey} ${nextKey} students · ` : ""}more shortcuts in Settings
          </span>
          <Button type="submit" variant="primary" disabled={invalid || (!changed && value === null)}>
            {changed || !entry.grade ? "Save and next" : "Next"}
          </Button>
        </div>
      </form>
    </section>
  );
}

function AnswerBody({ question, answer }: { question: Question; answer: Answer | undefined }) {
  if (!answer) return <p className="muted">Not answered.</p>;
  switch (answer.type) {
    case "choice":
      if (question.type !== "multiple_choice") break;
      return (
        <ul className="grade__options">
          {question.options.map((o) => {
            const chosen = answer.selected.includes(o.id);
            return (
              <li key={o.id} className={cx("grade__option", chosen && "grade__option--chosen")}>
                <Icon name={chosen ? (question.multiple ? "pass-filled" : "circle-filled") : "circle-large"} />
                <span className="grade__option-id mono">{o.id.toUpperCase()}</span>
                <Markdown source={o.text} className="grade__option-text" />
                {o.correct && <Tag tone="ok">Correct</Tag>}
              </li>
            );
          })}
        </ul>
      );
    case "boolean":
      return <p className="grade__text">{answer.value ? "True" : "False"}</p>;
    case "text":
      return answer.text.trim() ? (
        <>
          <p className="grade__text">{answer.text}</p>
          <p className="muted small">{answer.text.trim().split(/\s+/).length} words</p>
        </>
      ) : (
        <p className="muted">Left blank.</p>
      );
    case "code":
      return (
        <div className="grade__files">
          {answer.files.map((f) => (
            <CodeFile
              key={f.name}
              name={f.name}
              content={f.content}
              language={question.type === "code" ? question.language : ""}
            />
          ))}
        </div>
      );
  }
  return <p className="muted">This answer doesn't match the question.</p>;
}

function CodeFile({ name, content, language }: { name: string; content: string; language: string }) {
  const [html, setHtml] = useState<string | null>(null);
  const lang = useMemo(() => languageForFence(language), [language]);
  const themeVersion = useColorizeVersion();
  useEffect(() => {
    let stale = false;
    setHtml(null);
    if (lang && content) {
      void monaco.editor.colorize(content, lang, { tabSize: 4 }).then((h) => !stale && setHtml(h));
    }
    return () => {
      stale = true;
    };
  }, [content, lang, themeVersion]);
  const lines = content ? content.split("\n").length : 0;
  return (
    <figure className="grade__file">
      <figcaption className="grade__file-name">
        <Icon name="file-code" />
        <span className="mono">{name}</span>
        <span className="muted small">{lines === 1 ? "1 line" : `${lines} lines`}</span>
      </figcaption>
      {content ? (
        html ? (
          <pre className="grade__code" dangerouslySetInnerHTML={{ __html: html }} />
        ) : (
          <pre className="grade__code">{content}</pre>
        )
      ) : (
        <p className="muted grade__code">Empty file.</p>
      )}
    </figure>
  );
}

let runnerProblem: Promise<string | null> | null = null;

function TestRunner({
  sessionId,
  studentKey,
  questionId,
  onUse,
}: {
  sessionId: string;
  studentKey: string;
  questionId: string;
  onUse(points: number): void;
}) {
  const cacheKey = reportKey(sessionId, studentKey, questionId);
  const [report, setReport] = useState<TestReport | null>(testReports.get(cacheKey) ?? null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    runnerProblem ??= instructorApi.runnerStatus().catch((e) => String(e));
    let stale = false;
    void runnerProblem.then((p) => !stale && setProblem(p));
    return () => {
      stale = true;
    };
  }, []);

  const run = async () => {
    setRunning(true);
    setError(null);
    try {
      const r = await instructorApi.gradingRunTests(sessionId, studentKey, questionId);
      testReports.set(cacheKey, r);
      setReport(r);
    } catch (e) {
      setError(String(e));
      runnerProblem = null; // Docker may have been started since; check again next time.
    } finally {
      setRunning(false);
    }
  };

  const passed = report?.tests.filter((t) => t.status === "passed").length ?? 0;

  return (
    <section className="runner" aria-label="Tests">
      <header className="runner__head">
        <div>
          <h4 className="runner__title">Tests</h4>
          {report ? (
            <p className="muted small">
              {report.compile_error
                ? "Didn't compile, so no tests ran."
                : `${passed} of ${report.tests.length} passed · worth ${formatPoints(report.suggested_points)} of ${formatPoints(report.max_points)} points`}
            </p>
          ) : (
            <p className="muted small">
              {problem ?? "Compile this answer and run the question's tests in a sandbox. The result is a suggestion."}
            </p>
          )}
        </div>
        <div className="runner__actions">
          {report && !report.compile_error && (
            <Button size="sm" onClick={() => onUse(report.suggested_points)}>
              Use {formatPoints(report.suggested_points)} points
            </Button>
          )}
          {report?.compile_error && (
            <Button size="sm" onClick={() => onUse(0)}>
              Use 0 points
            </Button>
          )}
          <Button
            size="sm"
            variant={report ? "secondary" : "primary"}
            icon={running ? "loading" : "play"}
            disabled={running || problem !== null}
            onClick={() => void run()}
          >
            {running ? "Running…" : report ? "Run again" : "Run tests"}
          </Button>
        </div>
      </header>
      {running && !report && (
        <p className="muted small">The first run of a language downloads its compiler, which can take a few minutes.</p>
      )}
      {error && (
        <Banner tone="danger" title="Couldn't run the tests">
          {error}
        </Banner>
      )}
      {report?.compile_error && <pre className="runner__output runner__output--error">{report.compile_error}</pre>}
      {report && report.tests.length > 0 && (
        <ol className="runner__tests">
          {report.tests.map((t) => (
            <TestRow key={t.name} test={t} />
          ))}
        </ol>
      )}
    </section>
  );
}

const TEST_STATUS: Record<TestResult["status"], { icon: string; label: string; tone: "ok" | "danger" | "warn" }> = {
  passed: { icon: "pass", label: "Passed", tone: "ok" },
  wrong_output: { icon: "error", label: "Wrong output", tone: "danger" },
  crashed: { icon: "error", label: "Crashed", tone: "danger" },
  timed_out: { icon: "watch", label: "Too slow", tone: "warn" },
};

function TestRow({ test }: { test: TestResult }) {
  const [open, setOpen] = useState(test.status !== "passed");
  const s = TEST_STATUS[test.status];
  return (
    <li className={cx("runner__test", `runner__test--${s.tone}`)}>
      <button className="runner__test-head" onClick={() => setOpen(!open)} aria-expanded={open}>
        <Icon name={s.icon} className="runner__test-icon" />
        <span className="runner__test-name">{test.name}</span>
        {test.hidden && <Tag>Hidden</Tag>}
        <span className="runner__test-status">{s.label}</span>
        <span className="muted small mono">{test.time_ms} ms</span>
        <Icon name={open ? "chevron-up" : "chevron-down"} />
      </button>
      {open && (
        <div className="runner__io">
          <IoBlock label="Input" text={test.stdin} />
          <IoBlock label="Expected" text={test.expected} />
          <IoBlock label={test.truncated ? "Output (cut off)" : "Output"} text={test.stdout} />
          {test.stderr.trim() && <IoBlock label="Errors" text={test.stderr} wide />}
          {test.status === "crashed" && test.exit_code != null && (
            <p className="muted small">Exited with code {test.exit_code}.</p>
          )}
        </div>
      )}
    </li>
  );
}

function IoBlock({ label, text, wide }: { label: string; text: string; wide?: boolean }) {
  return (
    <div className={cx("runner__block", wide && "runner__block--wide")}>
      <div className="dk-kicker">{label}</div>
      <pre className="runner__output">{text || " "}</pre>
    </div>
  );
}

function GradeToolbar({
  grouped,
  groups,
  onGrouped,
  hideNames,
}: {
  grouped: boolean;
  groups: number;
  onGrouped(on: boolean): void;
  hideNames: boolean;
}) {
  const groupKeyHint = useChord("toggleGroups");
  return (
    <div className="grade__toolbar">
      <Segmented<"one" | "groups">
        label="Grade"
        value={grouped ? "groups" : "one"}
        onChange={(v) => onGrouped(v === "groups")}
        options={[
          { value: "one", label: "One student at a time", icon: "person" },
          { value: "groups", label: "Identical answers together", icon: "group-by-ref-type" },
        ]}
      />
      {grouped && (
        <span className="muted small">
          {groups === 1 ? "Everyone answered the same." : `${groups} different answers`}
        </span>
      )}
      <span className="grade__spacer" />
      {groupKeyHint && <span className="muted small">{groupKeyHint} switches</span>}
      <Button
        size="sm"
        variant="ghost"
        icon={hideNames ? "eye-closed" : "eye"}
        aria-pressed={hideNames}
        title="Blind grading: show “Student 1”, “Student 2”… instead of names"
        onClick={() => prefs.set({ hideNames: !hideNames })}
      >
        {hideNames ? "Names hidden" : "Hide names"}
      </Button>
    </div>
  );
}

/** The points every student in a group has, "mixed", or null if none have points. */
function groupPoints(g: AnswerGroup): number | "mixed" | null {
  const pts = g.entries.map(currentPoints);
  if (pts.every((p) => p === null)) return null;
  const first = pts[0];
  return pts.every((p) => p === first) ? first! : "mixed";
}

function GroupPanel({
  handle,
  question,
  group,
  index,
  count,
  nameOf,
  onApply,
  onOpenStudent,
  onStep,
}: {
  handle: RefObject<PanelHandle | null>;
  question: Question;
  group: AnswerGroup;
  index: number;
  count: number;
  nameOf(e: GradingEntry): string;
  onApply(targets: GradingEntry[], points: number, comment: string): Promise<void>;
  onOpenStudent(key: string): void;
  onStep(step: 1 | -1): void;
}) {
  const sample = group.entries[0]!;
  const shared = groupPoints(group);
  const [points, setPoints] = useState(typeof shared === "number" ? formatPoints(shared) : "");
  const [comment, setComment] = useState("");
  const [busy, setBusy] = useState(false);
  const pointsRef = useRef<HTMLInputElement>(null);
  const commentRef = useRef<HTMLTextAreaElement>(null);
  useImperativeHandle(handle, () => ({
    setPoints: (n) => {
      setPoints(formatPoints(n));
      pointsRef.current?.focus();
    },
    focusComment: () => commentRef.current?.focus(),
  }));
  useEffect(() => {
    pointsRef.current?.focus();
    pointsRef.current?.select();
  }, []);

  const value = points.trim() === "" ? null : Number(points);
  const invalid = value === null || !Number.isFinite(value) || value < 0 || value > question.points;
  const withoutPoints = group.entries.filter((e) => currentPoints(e) === null);
  // Your own grades are never replaced unless you say so; automatic ones count as "without".
  const byHand = group.entries.filter((e) => e.grade);

  const apply = async (targets: GradingEntry[]) => {
    if (invalid || value === null || targets.length === 0) return;
    setBusy(true);
    try {
      await onApply(targets, value, comment);
    } finally {
      setBusy(false);
    }
  };
  const ungradedTargets = group.entries.filter((e) => !e.grade);

  return (
    <section className="grade__panel" aria-label="A group of identical answers">
      <div className="grade__panel-head">
        <div>
          <h3 className="grade__who">
            {group.entries.length === 1 ? "1 student" : `${group.entries.length} students`} answered this
          </h3>
          <div className="muted small">
            {withoutPoints.length === 0 ? "All of them have points." : `${withoutPoints.length} without points yet.`}
            {byHand.length > 0 && ` ${byHand.length} graded by you.`}
          </div>
        </div>
        <div className="grade__nav">
          <span className="muted small">
            Answer {index + 1} of {count}
          </span>
          <Button
            size="sm"
            iconOnly
            icon="arrow-up"
            aria-label="Previous answer"
            disabled={index === 0}
            onClick={() => onStep(-1)}
          />
          <Button
            size="sm"
            iconOnly
            icon="arrow-down"
            aria-label="Next answer"
            disabled={index === count - 1}
            onClick={() => onStep(1)}
          />
        </div>
      </div>

      <div className="grade__answer dk-selectable">
        <AnswerBody question={question} answer={sample.answer} />
        <div className="grade__members">
          <div className="dk-kicker">Students</div>
          <ul>
            {group.entries.map((e) => {
              const pts = currentPoints(e);
              return (
                <li key={e.key}>
                  <button
                    className="link-button"
                    title="Grade this student on their own"
                    onClick={() => onOpenStudent(e.key)}
                  >
                    {nameOf(e)}
                  </button>
                  <span className={cx("mono small", pts === null && "muted")}>
                    {pts === null ? "–" : formatPoints(pts)}
                    {e.grade && <Icon name="edit" className="grade__hand" label="Graded by you" />}
                  </span>
                </li>
              );
            })}
          </ul>
        </div>
      </div>

      <form
        className="grade__form"
        onSubmit={(e) => {
          e.preventDefault();
          void apply(ungradedTargets.length > 0 ? ungradedTargets : group.entries);
        }}
      >
        {sample.auto.status === "graded" && (
          <p className="grade__auto small">
            <Icon name="symbol-event" />
            Graded automatically: {formatPoints(sample.auto.points)} of {formatPoints(sample.auto.max_points)}
            {sample.auto.detail ? ` (${sample.auto.detail})` : ""}.
          </p>
        )}
        <div className="grade__form-row">
          <label className="dk-field grade__points">
            <span className="dk-field__label">Points for each</span>
            <span className="grade__points-field">
              <input
                ref={pointsRef}
                data-keys="prevStudent nextStudent"
                className="dk-input mono"
                inputMode="decimal"
                value={points}
                placeholder="–"
                aria-invalid={points.trim() !== "" && invalid}
                onChange={(e) => setPoints(e.target.value)}
              />
              <span className="muted">/ {formatPoints(question.points)}</span>
            </span>
          </label>
          <div className="grade__quick">
            <Button size="sm" onClick={() => setPoints("0")}>
              0
            </Button>
            {question.points >= 2 && (
              <Button size="sm" onClick={() => setPoints(formatPoints(question.points / 2))}>
                Half
              </Button>
            )}
            <Button size="sm" onClick={() => setPoints(formatPoints(question.points))}>
              Full
            </Button>
          </div>
        </div>
        <label className="dk-field grade__comment">
          <span className="dk-field__label">Comment for each (optional)</span>
          <textarea
            ref={commentRef}
            className="dk-input"
            rows={2}
            value={comment}
            onChange={(e) => setComment(e.target.value)}
          />
        </label>
        <div className="grade__actions">
          <span className="grade__spacer" />
          {byHand.length > 0 && ungradedTargets.length > 0 && (
            <Button disabled={invalid || busy} onClick={() => void apply(group.entries)}>
              Give all {group.entries.length}, replacing your {byHand.length}
            </Button>
          )}
          <Button type="submit" variant="primary" disabled={invalid || busy}>
            {busy
              ? "Saving…"
              : ungradedTargets.length > 0
                ? `Give ${ungradedTargets.length === 1 ? "1 student" : `${ungradedTargets.length} students`} these points`
                : `Replace all ${group.entries.length}`}
          </Button>
        </div>
      </form>
    </section>
  );
}
