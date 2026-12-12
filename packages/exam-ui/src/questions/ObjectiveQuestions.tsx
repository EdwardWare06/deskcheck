import { useEffect, useId, useRef } from "react";
import type { Answer, StudentOption, TextChange } from "@deskcheck/protocol";
import { Button, cx } from "@deskcheck/ui";
import { guardClipboard } from "../clipboard";

const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";

export function ChoiceAnswer({
  questionId,
  options,
  multiple,
  answer,
  onChange,
  disabled,
}: {
  questionId: string;
  options: StudentOption[];
  multiple: boolean;
  answer: Answer | undefined;
  onChange(answer: Answer): void;
  disabled?: boolean;
}) {
  const selected = answer?.type === "choice" ? answer.selected : [];
  const name = `choice-${questionId}`;

  const toggle = (id: string) => {
    if (multiple) {
      const next = selected.includes(id) ? selected.filter((s) => s !== id) : [...selected, id];
      // Keep the stored order stable (option order), not click order.
      onChange({ type: "choice", selected: options.map((o) => o.id).filter((o) => next.includes(o)) });
    } else {
      onChange({ type: "choice", selected: [id] });
    }
  };

  return (
    <fieldset className="dk-choices" disabled={disabled}>
      <legend className="dk-choices__legend">{multiple ? "Select all that apply." : "Select one answer."}</legend>
      {options.map((o, i) => {
        const checked = selected.includes(o.id);
        return (
          <label key={o.id} className={cx("dk-choice", checked && "dk-choice--checked")}>
            <input type={multiple ? "checkbox" : "radio"} name={name} checked={checked} onChange={() => toggle(o.id)} />
            <span className="dk-choice__letter" aria-hidden>
              {LETTERS[i] ?? i + 1}
            </span>
            <span className="dk-choice__text dk-selectable">{o.text}</span>
          </label>
        );
      })}
      {!multiple && selected.length > 0 && (
        <div className="dk-choices__actions">
          <Button variant="ghost" size="sm" onClick={() => onChange({ type: "choice", selected: [] })}>
            Clear selection
          </Button>
        </div>
      )}
    </fieldset>
  );
}

export function TrueFalseAnswer({
  questionId,
  answer,
  onChange,
  disabled,
}: {
  questionId: string;
  answer: Answer | undefined;
  onChange(answer: Answer): void;
  disabled?: boolean;
}) {
  const value = answer?.type === "boolean" ? answer.value : undefined;
  return (
    <fieldset className="dk-choices dk-choices--inline" disabled={disabled}>
      <legend className="dk-choices__legend">Select one answer.</legend>
      {[true, false].map((v) => (
        <label key={String(v)} className={cx("dk-choice", value === v && "dk-choice--checked")}>
          <input
            type="radio"
            name={`tf-${questionId}`}
            checked={value === v}
            onChange={() => onChange({ type: "boolean", value: v })}
          />
          <span className="dk-choice__text">{v ? "True" : "False"}</span>
        </label>
      ))}
    </fieldset>
  );
}

function isHighSurrogate(code: number): boolean {
  return code >= 0xd800 && code < 0xdc00;
}

function isLowSurrogate(code: number): boolean {
  return code >= 0xdc00 && code < 0xe000;
}

/**
 * The edit that turns `before` into `after`, as one replacement of whatever
 * lies between their common start and common end. A text box reports only its
 * new value, so this recovers what the code editor reports directly. Never
 * cuts a character in two, so the inserted text is always valid on its own.
 */
export function textEdit(before: string, after: string, at: number): TextChange | null {
  if (before === after) return null;
  let prefix = 0;
  const shorter = Math.min(before.length, after.length);
  while (prefix < shorter && before.charCodeAt(prefix) === after.charCodeAt(prefix)) prefix++;
  if (prefix > 0 && isHighSurrogate(after.charCodeAt(prefix - 1))) prefix--;
  let suffix = 0;
  while (
    suffix < shorter - prefix &&
    before.charCodeAt(before.length - 1 - suffix) === after.charCodeAt(after.length - 1 - suffix)
  ) {
    suffix++;
  }
  if (suffix > 0 && isLowSurrogate(after.charCodeAt(after.length - suffix))) suffix--;
  return {
    at,
    offset: prefix,
    deleted: before.length - prefix - suffix,
    text: after.slice(prefix, after.length - suffix),
  };
}

/**
 * Refuses pastes from outside the exam, and turns each change of a text box's
 * value into a `TextChange` for the instructor's replay.
 */
function useTextBox(onBlocked: (chars: number) => void, onEdits: ((changes: TextChange[]) => void) | undefined) {
  const ref = useRef<HTMLDivElement>(null);
  const latest = useRef(onBlocked);
  latest.current = onBlocked;
  const internalPaste = useRef(false);
  useEffect(() => {
    if (!ref.current) return;
    return guardClipboard(ref.current, {
      onBlocked: (n) => latest.current(n),
      onInternalPaste: () => {
        internalPaste.current = true;
      },
    });
  }, []);
  const recordEdit = (before: string, after: string) => {
    const fromPaste = internalPaste.current;
    internalPaste.current = false;
    const change = textEdit(before, after, Date.now());
    if (change && onEdits) onEdits([fromPaste ? { ...change, source: "internal_paste" } : change]);
  };
  return { ref, recordEdit };
}

/** Text inputs: no spell check or autocorrect, which would be help the exam did
 * not grant. */
const NO_ASSIST = {
  spellCheck: false,
  autoCorrect: "off",
  autoCapitalize: "off",
  autoComplete: "off",
} as const;

export function ShortTextAnswer({
  answer,
  onChange,
  onEdits,
  onPasteBlocked,
  disabled,
}: {
  answer: Answer | undefined;
  onChange(answer: Answer): void;
  /** Each change to the text, for the instructor's replay. */
  onEdits?(changes: TextChange[]): void;
  onPasteBlocked(chars: number): void;
  disabled?: boolean;
}) {
  const { ref, recordEdit } = useTextBox(onPasteBlocked, onEdits);
  const id = useId();
  const text = answer?.type === "text" ? answer.text : "";
  return (
    <div ref={ref} className="dk-short-answer">
      <label htmlFor={id} className="dk-field__label">
        Your answer
      </label>
      <input
        id={id}
        className="dk-input dk-input--answer"
        value={text}
        disabled={disabled}
        onChange={(e) => {
          recordEdit(text, e.target.value);
          onChange({ type: "text", text: e.target.value });
        }}
        {...NO_ASSIST}
      />
    </div>
  );
}

export function countWords(text: string): number {
  const trimmed = text.trim();
  return trimmed ? trimmed.split(/\s+/).length : 0;
}

export function LongTextAnswer({
  answer,
  minWords,
  maxWords,
  onChange,
  onEdits,
  onPasteBlocked,
  disabled,
}: {
  answer: Answer | undefined;
  minWords?: number;
  maxWords?: number;
  onChange(answer: Answer): void;
  /** Each change to the text, for the instructor's replay. */
  onEdits?(changes: TextChange[]): void;
  onPasteBlocked(chars: number): void;
  disabled?: boolean;
}) {
  const { ref, recordEdit } = useTextBox(onPasteBlocked, onEdits);
  const id = useId();
  const countId = useId();
  const text = answer?.type === "text" ? answer.text : "";
  const words = countWords(text);
  const under = minWords !== undefined && words < minWords;
  const over = maxWords !== undefined && words > maxWords;

  let range = "";
  if (minWords !== undefined && maxWords !== undefined) range = ` · ${minWords}–${maxWords} expected`;
  else if (minWords !== undefined) range = ` · at least ${minWords}`;
  else if (maxWords !== undefined) range = ` · at most ${maxWords}`;

  return (
    <div ref={ref} className="dk-long-answer">
      <label htmlFor={id} className="dk-field__label">
        Your answer
      </label>
      <textarea
        id={id}
        className="dk-input dk-input--essay"
        value={text}
        disabled={disabled}
        aria-describedby={countId}
        onChange={(e) => {
          recordEdit(text, e.target.value);
          onChange({ type: "text", text: e.target.value });
        }}
        {...NO_ASSIST}
      />
      <div id={countId} className={cx("dk-word-count", (over || (under && words > 0)) && "dk-word-count--warn")}>
        {words} {words === 1 ? "word" : "words"}
        {range}
      </div>
    </div>
  );
}
