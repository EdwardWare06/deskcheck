import { useState } from "react";
import type { Answer, StudentQuestion, TextChange } from "@deskcheck/protocol";
import { Button, Tag } from "@deskcheck/ui";
import type { ExamController } from "./controller";
import { Markdown } from "./Markdown";
import { Splitter } from "./Splitter";
import { CodeWorkspace } from "./questions/CodeWorkspace";
import { ChoiceAnswer, LongTextAnswer, ShortTextAnswer, TrueFalseAnswer } from "./questions/ObjectiveQuestions";

export const TYPE_LABELS: Record<StudentQuestion["type"], string> = {
  multiple_choice: "Multiple choice",
  true_false: "True or false",
  short_answer: "Short answer",
  long_answer: "Written response",
  code: "Code",
};

export function pointsLabel(points: number): string {
  return `${points} ${points === 1 ? "pt" : "pts"}`;
}

interface Props {
  question: StudentQuestion;
  number: number;
  total: number;
  answer: Answer | undefined;
  controller: ExamController;
  theme: "light" | "dark";
  disabled: boolean;
  markedForReview: boolean;
  onToggleReview(): void;
  onPrev?(): void;
  onNext?(): void;
  onCursor(line: number, column: number): void;
}

export function QuestionView(props: Props) {
  const { question: q, controller } = props;
  const set = (a: Answer) => controller.setAnswer(q.id, a);
  const onPasteBlocked = (chars: number) => controller.reportIntegrity({ type: "external_paste_blocked", chars });
  // A written answer is journaled like a code file with no name.
  const recordTextEdits = (changes: TextChange[]) => controller.recordEdits(q.id, "", changes);

  const header = (
    <header className="dk-question__header">
      <div className="dk-question__eyebrow">
        <span>
          Question {props.number} of {props.total}
        </span>
        <span aria-hidden>·</span>
        <span>{TYPE_LABELS[q.type]}</span>
        <span aria-hidden>·</span>
        <span>{pointsLabel(q.points)}</span>
        {props.markedForReview && (
          <Tag tone="warn" icon="bookmark">
            Marked for review
          </Tag>
        )}
      </div>
      {q.title && <h1 className="dk-question__title">{q.title}</h1>}
    </header>
  );

  const footer = (
    <footer className="dk-question__footer">
      <Button variant="ghost" icon="arrow-left" disabled={!props.onPrev} onClick={props.onPrev}>
        Previous
      </Button>
      <Button variant="ghost" icon="bookmark" aria-pressed={props.markedForReview} onClick={props.onToggleReview}>
        {props.markedForReview ? "Unmark" : "Mark for review"}
      </Button>
      <Button variant="secondary" disabled={!props.onNext} onClick={props.onNext}>
        Next <i className="codicon codicon-arrow-right" aria-hidden />
      </Button>
    </footer>
  );

  if (q.type === "code") {
    return (
      <CodeQuestionLayout header={header} footer={footer} prompt={q.prompt}>
        <CodeWorkspace
          // Remount per question so each keeps its own run state and input.
          key={q.id}
          questionId={q.id}
          languageName={q.language_name}
          monacoLanguage={q.monaco_language}
          files={q.files}
          answer={props.answer}
          features={q.editor}
          allowRun={q.allow_run}
          defaultStdin={q.stdin}
          examples={q.examples}
          timeLimitMs={q.time_limit_ms}
          theme={props.theme}
          disabled={props.disabled}
          onAnswer={set}
          onEdits={(file, changes) => controller.recordEdits(q.id, file, changes)}
          onRun={(files, stdin) => controller.run(q.id, files, stdin)}
          onPasteBlocked={onPasteBlocked}
          onLargeInsertion={(chars) =>
            controller.reportIntegrity({ type: "large_insertion", question_id: q.id, chars })
          }
          onCursor={props.onCursor}
        />
      </CodeQuestionLayout>
    );
  }

  return (
    <div className="dk-question dk-question--single">
      <div className="dk-question__scroll">
        <div className="dk-question__column">
          {header}
          <Markdown source={q.prompt} className="dk-question__prompt" />
          <div className="dk-question__answer">
            {q.type === "multiple_choice" && (
              <ChoiceAnswer
                questionId={q.id}
                options={q.options}
                multiple={q.multiple}
                answer={props.answer}
                onChange={set}
                disabled={props.disabled}
              />
            )}
            {q.type === "true_false" && (
              <TrueFalseAnswer questionId={q.id} answer={props.answer} onChange={set} disabled={props.disabled} />
            )}
            {q.type === "short_answer" && (
              <ShortTextAnswer
                key={q.id}
                answer={props.answer}
                onChange={set}
                onEdits={recordTextEdits}
                onPasteBlocked={onPasteBlocked}
                disabled={props.disabled}
              />
            )}
            {q.type === "long_answer" && (
              <LongTextAnswer
                key={q.id}
                answer={props.answer}
                minWords={q.min_words}
                maxWords={q.max_words}
                onChange={set}
                onEdits={recordTextEdits}
                onPasteBlocked={onPasteBlocked}
                disabled={props.disabled}
              />
            )}
          </div>
          {footer}
        </div>
      </div>
    </div>
  );
}

function CodeQuestionLayout({
  header,
  footer,
  prompt,
  children,
}: {
  header: React.ReactNode;
  footer: React.ReactNode;
  prompt: string;
  children: React.ReactNode;
}) {
  const [split, setSplit] = useState(0.36);
  return (
    <div className="dk-question dk-question--code" style={{ gridTemplateColumns: `${split}fr auto ${1 - split}fr` }}>
      <div className="dk-question__scroll dk-question__brief">
        <div className="dk-question__column">
          {header}
          <Markdown source={prompt} className="dk-question__prompt" />
          {footer}
        </div>
      </div>
      <Splitter direction="horizontal" value={split} onChange={setSplit} min={0.22} max={0.6} label="Resize question" />
      {children}
    </div>
  );
}
