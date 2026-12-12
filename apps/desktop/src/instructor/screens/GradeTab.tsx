import { useCallback, useEffect, useMemo, useRef, useState } from "react";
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
import { Banner, Button, EmptyState, Icon, Progress, Tag, cx, toast } from "@deskcheck/ui";
import { instructorApi } from "../api";
import { gradesChanged } from "../data";
import { formatPoints, pointsLabel } from "../workspace";
import { STATUS } from "./status";
import { RunAllTests } from "./RunAllTests";
import { reportKey, testReports } from "./testReports";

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
    if (shownQuestion.current !== questionId) setSheet(null);
    shownQuestion.current = questionId;
    instructorApi.gradingSheet(sessionId, questionId).then(
      (s) => {
        if (stale) return;
        setSheet(s);
        setStudentKey(
          (current) =>
            (
              s.entries.find((e) => e.key === current) ??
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

  const save = async (entry: GradingEntry, points: number | null, comment: string, advance: boolean) => {
    if (!sheet) return;
    try {
      await instructorApi.gradeSet({
        session_id: sessionId,
        student_key: entry.key,
        question_id: sheet.question.id,
        points,
        comment: comment || null,
      });
      const grade = points === null ? undefined : { points, comment: comment.trim() || undefined, at: Date.now() };
      const entries = sheet.entries.map((e) => (e.key === entry.key ? { ...e, grade } : e));
      setSheet({ ...sheet, entries });
      void loadProgress();
      gradesChanged();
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
    <div className="grade">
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
          <div className="grade__body">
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
                        {e.name}
                        <span className="muted small mono">{e.student_id}</span>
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
            {entry && (
              <GradePanel
                key={`${sheet.question.id}:${entry.key}:${reloads}`}
                sessionId={sessionId}
                question={sheet.question}
                entry={entry}
                index={sheet.entries.indexOf(entry)}
                count={sheet.entries.length}
                onSave={(points, comment, advance) => void save(entry, points, comment, advance)}
                onStep={(step) => {
                  const next = sheet.entries[sheet.entries.indexOf(entry) + step];
                  if (next) setStudentKey(next.key);
                }}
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
  sessionId,
  question,
  entry,
  index,
  count,
  onSave,
  onStep,
}: {
  sessionId: string;
  question: Question;
  entry: GradingEntry;
  index: number;
  count: number;
  onSave(points: number | null, comment: string, advance: boolean): void;
  onStep(step: number): void;
}) {
  const initial = currentPoints(entry);
  const [points, setPoints] = useState(initial === null ? "" : formatPoints(initial));
  const [comment, setComment] = useState(entry.grade?.comment ?? "");
  const pointsRef = useRef<HTMLInputElement>(null);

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
    <section className="grade__panel" aria-label={`${entry.name}'s answer`}>
      <div className="grade__panel-head">
        <div>
          <h3 className="grade__who">{entry.name}</h3>
          <div className="muted small">
            <span className="mono">{entry.student_id}</span> · {STATUS[entry.status].label}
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
            disabled={index === 0}
            onClick={() => onStep(-1)}
          />
          <Button
            size="sm"
            iconOnly
            icon="arrow-down"
            aria-label="Next student"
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
          <span className="muted small">Enter saves and moves on</span>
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
