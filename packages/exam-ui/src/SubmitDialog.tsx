import { useState } from "react";
import type { StudentQuestion } from "@deskcheck/protocol";
import { Banner, Button, Dialog, Icon, Progress } from "@deskcheck/ui";

export function SubmitDialog({
  open,
  questions,
  answered,
  marked,
  onGoTo,
  onClose,
  onSubmit,
}: {
  open: boolean;
  questions: StudentQuestion[];
  answered: (id: string) => boolean;
  marked: ReadonlySet<string>;
  onGoTo(id: string): void;
  onClose(): void;
  onSubmit(): Promise<void>;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const unanswered = questions.filter((q) => !answered(q.id));
  const review = questions.filter((q) => marked.has(q.id));
  const number = (id: string) => questions.findIndex((q) => q.id === id) + 1;

  const submit = async () => {
    setBusy(true);
    setError(null);
    try {
      await onSubmit();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };

  const list = (items: StudentQuestion[]) => (
    <ul className="dk-submit__list">
      {items.map((q) => (
        <li key={q.id}>
          <button
            className="dk-link-button"
            onClick={() => {
              onGoTo(q.id);
              onClose();
            }}
          >
            Question {number(q.id)}
            {q.title ? `: ${q.title}` : ""}
          </button>
        </li>
      ))}
    </ul>
  );

  return (
    <Dialog
      open={open}
      title="Submit exam?"
      onClose={onClose}
      dismissable={!busy}
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            Keep working
          </Button>
          <Button variant="primary" onClick={submit} disabled={busy}>
            {busy ? "Submitting…" : "Submit exam"}
          </Button>
        </>
      }
    >
      <div className="dk-submit">
        <p>
          You answered <strong>{questions.length - unanswered.length}</strong> of {questions.length} questions. You
          can't change your answers after submitting.
        </p>
        {unanswered.length > 0 && (
          <section>
            <h3 className="dk-submit__heading">
              <Icon name="circle-large-outline" /> Not answered
            </h3>
            {list(unanswered)}
          </section>
        )}
        {review.length > 0 && (
          <section>
            <h3 className="dk-submit__heading">
              <Icon name="bookmark" /> Marked for review
            </h3>
            {list(review)}
          </section>
        )}
        {busy && <Progress label="Submitting" />}
        {error && (
          <Banner tone="danger" title="Your exam was not submitted">
            {error} Your answers are still saved. Try again, or raise your hand.
          </Banner>
        )}
      </div>
    </Dialog>
  );
}
