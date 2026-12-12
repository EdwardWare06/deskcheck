import { useCallback, useEffect, useState, useSyncExternalStore, type ReactNode } from "react";
import type { StudentQuestion } from "@deskcheck/protocol";
import { Banner, Button, Dialog, Icon, cx, formatAgo, formatCountdown } from "@deskcheck/ui";
import { codeDiffersFromStarter, isAnswered, remainingMs, type ExamController, type ExamViewState } from "./controller";
import { QuestionView, TYPE_LABELS, pointsLabel } from "./QuestionView";
import { SubmitDialog } from "./SubmitDialog";
import { Timer } from "./Timer";
import { Markdown } from "./Markdown";

export interface ExamShellProps {
  controller: ExamController;
  theme: "light" | "dark";
  onToggleTheme?(): void;
  /** Shown next to the exam title, e.g. a "Practice" tag. */
  badge?: ReactNode;
  /** Replaces the exam once it has been submitted. */
  renderSubmitted(state: ExamViewState): ReactNode;
}

export function useExamState(controller: ExamController): ExamViewState {
  return useSyncExternalStore(controller.subscribe, controller.getState);
}

export function ExamShell({ controller, theme, onToggleTheme, badge, renderSubmitted }: ExamShellProps) {
  const state = useExamState(controller);
  const { exam } = state;
  const [currentId, setCurrentId] = useState(() => exam.questions[0]?.id ?? "");
  const [marked, setMarked] = useState<ReadonlySet<string>>(new Set());
  const [submitOpen, setSubmitOpen] = useState(false);
  const [askOpen, setAskOpen] = useState(false);
  const [cursor, setCursor] = useState<{ line: number; column: number } | null>(null);
  const [dismissedAnnouncement, setDismissedAnnouncement] = useState<number | null>(null);

  const index = Math.max(
    0,
    exam.questions.findIndex((q) => q.id === currentId),
  );
  const question = exam.questions[index];

  const goTo = useCallback(
    (id: string) => {
      setCurrentId(id);
      setCursor(null);
      controller.navigate(id);
    },
    [controller],
  );

  // Tell the controller which question is open first, too.
  useEffect(() => {
    if (question) controller.navigate(question.id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const answered = useCallback(
    (q: StudentQuestion) => {
      const a = state.answers[q.id];
      if (q.type === "code") return codeDiffersFromStarter(a, q.files);
      return isAnswered(a);
    },
    [state.answers],
  );
  const answeredCount = exam.questions.filter(answered).length;

  const remaining = useCallback(() => remainingMs(controller.getState()), [controller]);
  const timeUp = state.phase.state === "running" && (remainingMs(state) ?? 1) <= 0;
  const paused = state.phase.state === "paused";
  const locked = paused || timeUp || state.phase.state === "ended";

  const latestAnnouncement = state.announcements.at(-1);
  const showAnnouncement = latestAnnouncement && latestAnnouncement.at !== dismissedAnnouncement;

  if (state.receipt || state.phase.state === "submitted") {
    return <>{renderSubmitted(state)}</>;
  }

  return (
    <div className="dk-exam" data-paused={paused || undefined}>
      <header className="dk-titlebar">
        <div className="dk-titlebar__title">
          {exam.course && <span className="dk-titlebar__course">{exam.course}</span>}
          <span className="dk-titlebar__name">{exam.title}</span>
          {badge}
        </div>
        <div className="dk-titlebar__actions">
          <SaveIndicator state={state} />
          <Timer remaining={remaining} />
          {controller.askProctor && (
            <Button variant="ghost" size="sm" icon="comment" onClick={() => setAskOpen(true)} disabled={locked}>
              Ask your instructor
            </Button>
          )}
          {onToggleTheme && (
            <Button
              variant="ghost"
              size="sm"
              iconOnly
              icon="color-mode"
              aria-label={theme === "dark" ? "Switch to light theme" : "Switch to dark theme"}
              title="Toggle light/dark"
              onClick={onToggleTheme}
            />
          )}
          <Button variant="primary" size="sm" onClick={() => setSubmitOpen(true)} disabled={locked}>
            Submit
          </Button>
        </div>
      </header>

      <nav className="dk-nav" aria-label="Questions">
        <div className="dk-nav__header">
          <span>Questions</span>
          <span className="dk-nav__progress">
            {answeredCount}/{exam.questions.length}
          </span>
        </div>
        <ol className="dk-nav__list">
          {exam.questions.map((q, i) => {
            const done = answered(q);
            const isMarked = marked.has(q.id);
            return (
              <li key={q.id}>
                <button
                  className={cx("dk-nav__item", q.id === question?.id && "dk-nav__item--current")}
                  aria-current={q.id === question?.id ? "step" : undefined}
                  onClick={() => goTo(q.id)}
                >
                  <span className="dk-nav__number">{i + 1}</span>
                  <span className="dk-nav__label">
                    <span className="dk-nav__title">{q.title ?? TYPE_LABELS[q.type]}</span>
                    <span className="dk-nav__meta">
                      {q.title ? `${TYPE_LABELS[q.type]} · ` : ""}
                      {pointsLabel(q.points)}
                    </span>
                  </span>
                  <span className="dk-nav__status">
                    {isMarked && <Icon name="bookmark" label="Marked for review" className="dk-nav__marked" />}
                    {done ? (
                      <Icon name="pass-filled" label="Answered" className="dk-nav__done" />
                    ) : (
                      <Icon name="circle-large-outline" label="Not answered" className="dk-nav__todo" />
                    )}
                  </span>
                </button>
              </li>
            );
          })}
        </ol>
        {exam.instructions && <InstructionsDisclosure source={exam.instructions} />}
      </nav>

      <main className="dk-main">
        {state.notice && (
          <div className="dk-notice">
            <Banner
              tone={state.notice.level === "warning" ? "warn" : "info"}
              actions={
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="close"
                  aria-label="Dismiss"
                  onClick={() => controller.dismissNotice()}
                />
              }
            >
              {state.notice.message}
            </Banner>
          </div>
        )}
        {showAnnouncement && (
          <div className="dk-notice">
            <Banner
              tone="info"
              title="Announcement from your instructor"
              actions={
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="close"
                  aria-label="Dismiss announcement"
                  onClick={() => setDismissedAnnouncement(latestAnnouncement.at)}
                />
              }
            >
              {latestAnnouncement.text}
            </Banner>
          </div>
        )}
        {question && (
          <QuestionView
            key={question.id}
            question={question}
            number={index + 1}
            total={exam.questions.length}
            answer={state.answers[question.id]}
            controller={controller}
            theme={theme}
            disabled={locked}
            markedForReview={marked.has(question.id)}
            onToggleReview={() =>
              setMarked((prev) => {
                const next = new Set(prev);
                if (next.has(question.id)) next.delete(question.id);
                else next.add(question.id);
                return next;
              })
            }
            onPrev={index > 0 ? () => goTo(exam.questions[index - 1]!.id) : undefined}
            onNext={index < exam.questions.length - 1 ? () => goTo(exam.questions[index + 1]!.id) : undefined}
            onCursor={(line, column) => setCursor({ line, column })}
          />
        )}
        {paused && <PausedOverlay state={state} />}
        {timeUp && !paused && (
          <div className="dk-overlay" role="alertdialog" aria-label="Time is up">
            <div className="dk-overlay__card">
              <Icon name="clock" />
              <h2>Time is up</h2>
              <p>Your answers are being submitted.</p>
            </div>
          </div>
        )}
      </main>

      <footer className="dk-statusbar">
        <ConnectionStatus state={state} />
        {state.lockdown && (
          <span className={cx("dk-statusbar__item", !state.lockdown.active && "dk-statusbar__item--warn")}>
            <Icon name={state.lockdown.active ? "lock" : "unlock"} />
            {state.lockdown.label}
          </span>
        )}
        <span className="dk-statusbar__spacer" />
        {question?.type === "code" && cursor && (
          <span className="dk-statusbar__item">
            Ln {cursor.line}, Col {cursor.column}
          </span>
        )}
        {question?.type === "code" && <span className="dk-statusbar__item">{question.language_name}</span>}
        <span className="dk-statusbar__item">
          {answeredCount} of {exam.questions.length} answered
        </span>
      </footer>

      {controller.askProctor && (
        <AskDialog open={askOpen} onClose={() => setAskOpen(false)} onSend={(text) => controller.askProctor?.(text)} />
      )}
      <SubmitDialog
        open={submitOpen}
        questions={exam.questions}
        answered={(id) => {
          const q = exam.questions.find((x) => x.id === id);
          return q ? answered(q) : false;
        }}
        marked={marked}
        onGoTo={goTo}
        onClose={() => setSubmitOpen(false)}
        onSubmit={() => controller.submit()}
      />
    </div>
  );
}

function InstructionsDisclosure({ source }: { source: string }) {
  return (
    <details className="dk-nav__instructions">
      <summary>
        <Icon name="info" /> Instructions
      </summary>
      <Markdown source={source} className="dk-nav__instructions-body" />
    </details>
  );
}

function SaveIndicator({ state }: { state: ExamViewState }) {
  // Re-render every few seconds so "Saved 12 s ago" stays current.
  const [, force] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => force((n) => n + 1), 5_000);
    return () => window.clearInterval(id);
  }, []);

  if (state.connection === "local") return null;
  if (state.unsaved > 0) {
    return (
      <span className="dk-save" title={`${state.unsaved} change(s) waiting to be saved`}>
        <Icon name="sync" /> Saving…
      </span>
    );
  }
  return (
    <span className="dk-save" title="All of your work has been saved by your instructor's computer">
      <Icon name="check" /> Saved{state.lastSavedAt ? ` ${formatAgo(Date.now() - state.lastSavedAt)}` : ""}
    </span>
  );
}

function ConnectionStatus({ state }: { state: ExamViewState }) {
  const map = {
    local: { icon: "beaker", text: "Practice mode: nothing leaves this computer", tone: "" },
    online: { icon: "radio-tower", text: "Connected", tone: "" },
    reconnecting: { icon: "sync", text: "Reconnecting… your work is saved on this computer", tone: "warn" },
    offline: { icon: "debug-disconnect", text: "Offline: your work is saved on this computer", tone: "warn" },
  } as const;
  const s = map[state.connection];
  return (
    <span className={cx("dk-statusbar__item", s.tone && `dk-statusbar__item--${s.tone}`)} role="status">
      <Icon name={s.icon} />
      {s.text}
    </span>
  );
}

function PausedOverlay({ state }: { state: ExamViewState }) {
  if (state.phase.state !== "paused") return null;
  const hold = state.phase.reason === "proctor_hold";
  return (
    <div className="dk-overlay" role="alertdialog" aria-label="Exam paused">
      <div className="dk-overlay__card">
        <Icon name="debug-pause" />
        <h2>{hold ? "Your exam is paused" : "Your instructor paused the exam"}</h2>
        <p>
          {hold
            ? "Your answers are saved and your clock is stopped. Please stay seated; your instructor will continue your exam shortly."
            : "Your answers are saved and the clock is stopped. The exam will continue when your instructor resumes it."}
        </p>
        <p className="dk-overlay__meta">{formatCountdown(state.phase.remaining_ms)} remaining</p>
      </div>
    </div>
  );
}

/** A private question to the instructor. The reply shows at the top of the exam. */
function AskDialog({ open, onClose, onSend }: { open: boolean; onClose(): void; onSend(text: string): void }) {
  const [text, setText] = useState("");
  useEffect(() => {
    if (open) setText("");
  }, [open]);
  const send = () => {
    const t = text.trim();
    if (!t) return;
    onSend(t);
    onClose();
  };
  return (
    <Dialog
      open={open}
      title="Ask your instructor"
      onClose={onClose}
      width={480}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" icon="send" disabled={!text.trim()} onClick={send}>
            Send
          </Button>
        </>
      }
    >
      <textarea
        className="dk-input"
        aria-label="Your question"
        rows={4}
        autoFocus
        value={text}
        placeholder="Is question 3 supposed to say ≤ instead of <?"
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) send();
        }}
      />
      <p className="dk-field__hint">Only your instructor sees this. Their reply appears at the top of your screen.</p>
    </Dialog>
  );
}
