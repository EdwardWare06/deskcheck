import { useCallback, useEffect, useRef, useState } from "react";
import type { Exam, ExamDocument, Language, Question } from "@deskcheck/protocol";
import { Banner, Button, Dialog, Icon, Progress, cx, pluralize } from "@deskcheck/ui";
import { instructorApi } from "../api";
import { pointsLabel } from "../workspace";
import { MonacoField } from "./MonacoField";
import { PoolField } from "./PoolField";
import { QuestionForm } from "./QuestionForm";
import { SettingsForm } from "./SettingsForm";
import {
  QUESTION_TYPES,
  examDiagnostics,
  move,
  newQuestion,
  nextQuestionId,
  poolDiagnostics,
  questionDiagnostics,
  questionsPerStudent,
  removeQuestion,
  replaceQuestion,
  setPoolPick,
  studentPoints,
  type QuestionType,
} from "./model";

type Tab = "questions" | "settings" | "source";
type SaveState = { kind: "saved" } | { kind: "saving" } | { kind: "failed"; message: string };

const SAVE_DELAY_MS = 500;

/** What the tab strip shows about an open editor. */
export type EditorStatus = { title: string; saving: boolean; errors: number };

export function ExamEditor({
  id,
  theme,
  hostBlocked,
  onStatus,
  onSaved,
  onPreview,
  onHost,
}: {
  id: string;
  theme: "light" | "dark";
  /** Why hosting is unavailable right now (another exam is live). */
  hostBlocked?: string;
  onStatus(status: EditorStatus): void;
  /** The exam file changed on disk. */
  onSaved(): void;
  onPreview(exam: Exam): void;
  onHost(id: string): void;
}) {
  const [doc, setDoc] = useState<ExamDocument | null>(null);
  const [exam, setExam] = useState<Exam | null>(null);
  const [languages, setLanguages] = useState<Language[]>([]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("questions");
  const [selected, setSelected] = useState(0);
  const [save, setSave] = useState<SaveState>({ kind: "saved" });
  const [source, setSource] = useState("");
  const [confirmDelete, setConfirmDelete] = useState<number | null>(null);

  // Saving: the latest unsaved exam (form) or source text, written one at a time.
  const pending = useRef<{ kind: "exam"; exam: Exam } | { kind: "source"; source: string } | null>(null);
  const timer = useRef<number | null>(null);
  const inFlight = useRef<Promise<void> | null>(null);

  const flush = useCallback(async (): Promise<void> => {
    if (timer.current !== null) {
      window.clearTimeout(timer.current);
      timer.current = null;
    }
    if (inFlight.current) await inFlight.current;
    const next = pending.current;
    if (!next) return;
    pending.current = null;
    setSave({ kind: "saving" });
    inFlight.current = (async () => {
      try {
        const result =
          next.kind === "exam"
            ? await instructorApi.librarySave(id, next.exam)
            : await instructorApi.librarySaveSource(id, next.source);
        setDoc(result);
        onSaved();
        // Source edits that make a complete exam update the form.
        if (next.kind === "source" && result.exam && result.complete) setExam(result.exam);
        setSave(pending.current ? { kind: "saving" } : { kind: "saved" });
      } catch (e) {
        setSave({ kind: "failed", message: String(e) });
      } finally {
        inFlight.current = null;
      }
    })();
    await inFlight.current;
    if (pending.current) await flush();
  }, [id, onSaved]);

  const schedule = useCallback(
    (item: NonNullable<typeof pending.current>) => {
      pending.current = item;
      setSave({ kind: "saving" });
      if (timer.current !== null) window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => void flush(), SAVE_DELAY_MS);
    },
    [flush],
  );

  useEffect(() => {
    let cancelled = false;
    Promise.all([instructorApi.libraryRead(id), instructorApi.languages()]).then(
      ([d, langs]) => {
        if (cancelled) return;
        setDoc(d);
        setExam(d.exam);
        setSource(d.source);
        setLanguages(langs);
        // A file the form can't fully show opens in the source view.
        if (!d.exam || !d.complete) setTab("source");
      },
      (e) => !cancelled && setLoadError(String(e)),
    );
    return () => {
      cancelled = true;
    };
  }, [id]);

  // Leaving the screen saves whatever is pending.
  useEffect(() => () => void flush(), [flush]);

  const statusErrors = doc
    ? doc.diagnostics.filter((d) => d.severity === "error").length + (doc.file_error ? 1 : 0)
    : 0;
  const statusTitle = exam?.title ?? doc?.exam?.title ?? "";
  useEffect(() => {
    onStatus({ title: statusTitle, saving: save.kind === "saving", errors: statusErrors });
  }, [onStatus, statusTitle, save.kind, statusErrors]);

  const edit = (next: Exam) => {
    setExam(next);
    schedule({ kind: "exam", exam: next });
  };

  const switchTab = async (next: Tab) => {
    if (next === tab) return;
    await flush();
    if (next === "source") setSource(pendingSourceAfterSave());
    setTab(next);
  };
  // After a flush, `doc` may not have re-rendered yet; read the freshest copy.
  const latestDoc = useRef(doc);
  latestDoc.current = doc;
  const pendingSourceAfterSave = () => latestDoc.current?.source ?? source;

  const leave = async (then: () => void) => {
    await flush();
    then();
  };

  if (loadError) {
    return (
      <div className="page-narrow">
        <Banner tone="danger" title="Couldn't open the exam">
          {loadError}
        </Banner>
      </div>
    );
  }
  if (!doc) return <Progress label="Opening the exam" />;

  const diagnostics = doc.diagnostics;
  const errorCount = diagnostics.filter((d) => d.severity === "error").length + (doc.file_error ? 1 : 0);
  const formUsable = exam !== null && doc.complete;
  const blocked = errorCount > 0 || save.kind !== "saved";
  const totalPoints = exam ? studentPoints(exam) : 0;
  const perStudent = exam ? questionsPerStudent(exam) : 0;
  const blockedReason =
    errorCount > 0 ? `Fix ${pluralize(errorCount, "problem")} first` : save.kind === "saving" ? "Saving…" : undefined;

  const addQuestion = (type: QuestionType) => {
    if (!exam) return;
    const q = newQuestion(type, exam, languages);
    const at = exam.questions.length === 0 ? 0 : Math.min(selected + 1, exam.questions.length);
    const questions = [...exam.questions];
    questions.splice(at, 0, q);
    edit({ ...exam, questions });
    setSelected(at);
    setTab("questions");
  };

  const question = exam?.questions[selected];

  return (
    <div className="editor">
      <header className="editor__bar">
        <div className="editor__title">
          <span className="editor__name dk-display">{exam?.title || "Untitled exam"}</span>
          {exam && (
            <span className="editor__meta muted small">
              {exam.course && <>{exam.course} · </>}
              {pluralize(exam.questions.length, "question")}
              {perStudent < exam.questions.length && <>, {perStudent} per student</>} · {pointsLabel(totalPoints)} ·{" "}
              {exam.duration_minutes} min
            </span>
          )}
          <SaveStatus state={save} />
        </div>
        <div className="editor__actions">
          <Button
            size="sm"
            icon="eye"
            disabled={blocked || !exam}
            title={blockedReason ?? "Take the exam as a student would, without locking this computer"}
            onClick={() => exam && leave(() => onPreview(exam))}
          >
            Preview as student
          </Button>
          <Button
            variant="primary"
            size="sm"
            icon="broadcast"
            disabled={blocked || !!hostBlocked}
            title={blockedReason ?? hostBlocked ?? "Host this exam for your class"}
            onClick={() => leave(() => onHost(id))}
          >
            Host
          </Button>
        </div>
      </header>

      <div className="editor__tabs" role="tablist" aria-label="Editor views">
        {(
          [
            ["questions", "Questions"],
            ["settings", "Settings"],
            ["source", "Source"],
          ] as const
        ).map(([t, label]) => (
          <button
            key={t}
            type="button"
            role="tab"
            aria-selected={tab === t}
            className={cx("editor__tab", tab === t && "editor__tab--on")}
            disabled={t !== "source" && !formUsable}
            onClick={() => void switchTab(t)}
          >
            {label}
          </button>
        ))}
        <span className="editor__problems">
          {errorCount > 0 ? (
            <span className="danger">
              <Icon name="error" /> {pluralize(errorCount, "problem")} to fix before hosting
            </span>
          ) : (
            <span className="muted">
              <Icon name="pass" /> Ready to host
            </span>
          )}
        </span>
      </div>

      {tab === "source" && (
        <div className="editor__source">
          {(doc.file_error || !doc.complete) && (
            <Banner tone="danger" title={doc.file_error ? "The file can't be read" : "Part of the file can't be read"}>
              {doc.file_error ??
                diagnostics
                  .filter((d) => d.severity === "error")
                  .slice(0, 3)
                  .map((d) => `${d.path}: ${d.message}`)
                  .join(" · ")}
              <div className="small muted">The form views open again once this is fixed.</div>
            </Banner>
          )}
          <p className="muted small editor__source-note">
            The exam file itself, the same one you'd export. Changes here save automatically and appear in the form.
          </p>
          <div className="editor__source-editor">
            <MonacoField
              label="Exam file source"
              language="ini"
              theme={theme}
              value={source}
              onChange={(text) => {
                setSource(text);
                schedule({ kind: "source", source: text });
              }}
            />
          </div>
        </div>
      )}

      {tab === "settings" && exam && formUsable && (
        <div className="editor__scroll">
          <SettingsForm exam={exam} onChange={edit} diagnostics={examDiagnostics(diagnostics)} />
        </div>
      )}

      {tab === "questions" && exam && formUsable && (
        <div className="editor__body">
          <nav className="qlist" aria-label="Questions">
            <ol className="qlist__items">
              {exam.questions.map((q, i) => {
                const ds = [...questionDiagnostics(diagnostics, i), ...poolDiagnostics(diagnostics, q.pool)];
                const hasError = ds.some((d) => d.severity === "error");
                const type = QUESTION_TYPES.find((t) => t.type === q.type);
                return (
                  <li key={i}>
                    <button
                      type="button"
                      className={cx("qlist__item", i === selected && "qlist__item--on")}
                      aria-current={i === selected ? "true" : undefined}
                      onClick={() => setSelected(i)}
                    >
                      <span className="qlist__num">{i + 1}</span>
                      <span className="qlist__label">
                        <span className="qlist__title">{q.title || firstLine(q.prompt) || type?.label}</span>
                        <span className="qlist__meta">
                          {type?.label} · {pluralize(q.points, "pt")}
                          {q.pool && <span className="pool-tag"> · Pool {q.pool}</span>}
                        </span>
                      </span>
                      {hasError && <Icon name="error" label="Has problems" className="danger" />}
                    </button>
                  </li>
                );
              })}
            </ol>
            {question && (
              <div className="qlist__tools">
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="arrow-up"
                  aria-label="Move question up"
                  disabled={selected === 0}
                  onClick={() => {
                    edit({ ...exam, questions: move(exam.questions, selected, selected - 1) });
                    setSelected(selected - 1);
                  }}
                />
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="arrow-down"
                  aria-label="Move question down"
                  disabled={selected === exam.questions.length - 1}
                  onClick={() => {
                    edit({ ...exam, questions: move(exam.questions, selected, selected + 1) });
                    setSelected(selected + 1);
                  }}
                />
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="copy"
                  aria-label="Duplicate question"
                  onClick={() => {
                    const copy: Question = { ...structuredClone(question), id: nextQuestionId(exam) };
                    const questions = [...exam.questions];
                    questions.splice(selected + 1, 0, copy);
                    edit({ ...exam, questions });
                    setSelected(selected + 1);
                  }}
                />
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="trash"
                  aria-label="Delete question"
                  onClick={() => setConfirmDelete(selected)}
                />
              </div>
            )}
            <AddQuestion onAdd={addQuestion} />
          </nav>

          <div className="editor__scroll">
            {question ? (
              <QuestionForm
                key={`${selected}:${question.type}`}
                question={question}
                index={selected}
                languages={languages}
                theme={theme}
                diagnostics={questionDiagnostics(diagnostics, selected)}
                onChange={(q) => edit(replaceQuestion(exam, selected, q))}
                poolField={
                  <PoolField
                    exam={exam}
                    question={question}
                    diagnostics={poolDiagnostics(diagnostics, question.pool)}
                    onPoolChange={(pool) => edit(replaceQuestion(exam, selected, { ...question, pool }))}
                    onPickChange={(pick) => question.pool && edit(setPoolPick(exam, question.pool, pick))}
                  />
                }
              />
            ) : (
              <div className="editor__empty">
                <h2 className="qform__title">Add the first question</h2>
                <div className="type-grid">
                  {QUESTION_TYPES.map((t) => (
                    <button key={t.type} type="button" className="type-option" onClick={() => addQuestion(t.type)}>
                      <Icon name={t.icon} />
                      <span className="type-option__label">{t.label}</span>
                      <span className="muted small">{t.hint}</span>
                    </button>
                  ))}
                </div>
              </div>
            )}
          </div>
        </div>
      )}

      <Dialog
        open={confirmDelete !== null}
        title="Delete this question?"
        onClose={() => setConfirmDelete(null)}
        footer={
          <>
            <Button onClick={() => setConfirmDelete(null)}>Cancel</Button>
            <Button
              variant="danger"
              onClick={() => {
                if (exam && confirmDelete !== null) {
                  edit(removeQuestion(exam, confirmDelete));
                  setSelected(Math.max(0, confirmDelete - 1));
                }
                setConfirmDelete(null);
              }}
            >
              Delete
            </Button>
          </>
        }
      >
        <p>
          Question {confirmDelete !== null ? confirmDelete + 1 : ""} and its answer key will be removed from the exam.
        </p>
      </Dialog>
    </div>
  );
}

function firstLine(markdown: string): string {
  const line = markdown
    .split("\n")
    .map((l) => l.replace(/^[#>*\-\s`]+/, "").trim())
    .find((l) => l.length > 0);
  return line ? (line.length > 60 ? `${line.slice(0, 57)}…` : line) : "";
}

function SaveStatus({ state }: { state: SaveState }) {
  switch (state.kind) {
    case "saving":
      return <span className="muted small">Saving…</span>;
    case "saved":
      return (
        <span className="muted small">
          <Icon name="check" /> Saved
        </span>
      );
    case "failed":
      return (
        <span className="danger small" title={state.message}>
          <Icon name="error" /> Not saved: {state.message}
        </span>
      );
  }
}

function AddQuestion({ onAdd }: { onAdd(type: QuestionType): void }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("mousedown", close);
    document.addEventListener("keydown", esc);
    return () => {
      document.removeEventListener("mousedown", close);
      document.removeEventListener("keydown", esc);
    };
  }, [open]);

  return (
    <div className="add-question" ref={ref}>
      <Button size="sm" icon="add" block aria-expanded={open} aria-haspopup="menu" onClick={() => setOpen(!open)}>
        Add question
      </Button>
      {open && (
        <div className="menu" role="menu">
          {QUESTION_TYPES.map((t) => (
            <button
              key={t.type}
              type="button"
              role="menuitem"
              className="menu__item"
              onClick={() => {
                setOpen(false);
                onAdd(t.type);
              }}
            >
              <Icon name={t.icon} />
              <span>
                <span className="menu__label">{t.label}</span>
                <span className="menu__hint">{t.hint}</span>
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
