import { useEffect, useId, useState } from "react";
import { Markdown } from "@deskcheck/exam-ui";
import { TextField, cx } from "@deskcheck/ui";

function parse(text: string): number {
  return text.trim() === "" ? Number.NaN : Number(text);
}

/**
 * A number input that lets the text be briefly invalid while typing ("", "1.")
 * and reports a number only when there is one.
 */
export function NumberField({
  label,
  value,
  onChange,
  hint,
  min,
  max,
  step,
  optional,
  suffix,
}: {
  label: string;
  value: number | undefined;
  onChange(value: number | undefined): void;
  hint?: string;
  min?: number;
  max?: number;
  step?: number;
  /** Empty means "not set". */
  optional?: boolean;
  suffix?: string;
}) {
  const [text, setText] = useState(value === undefined ? "" : String(value));
  useEffect(() => {
    const shown = parse(text);
    if (!(Number.isNaN(shown) && value === undefined) && shown !== value) {
      setText(value === undefined ? "" : String(value));
    }
    // Only an outside change of `value` should rewrite the text.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value]);

  const n = parse(text);
  const error = text.trim() === "" ? (optional ? null : "Enter a number.") : Number.isNaN(n) ? "Enter a number." : null;

  return (
    <TextField
      label={suffix ? `${label} (${suffix})` : label}
      inputMode="decimal"
      value={text}
      min={min}
      max={max}
      step={step}
      hint={hint}
      error={error}
      onChange={(e) => {
        const t = e.target.value;
        setText(t);
        if (t.trim() === "" && optional) onChange(undefined);
        else if (!Number.isNaN(parse(t))) onChange(parse(t));
      }}
    />
  );
}

/** The question prompt: Markdown, with a preview of what students will see. */
export function PromptField({
  label,
  value,
  onChange,
  hint,
  rows = 6,
}: {
  label: string;
  value: string;
  onChange(value: string): void;
  hint?: string;
  rows?: number;
}) {
  const [preview, setPreview] = useState(false);
  const id = useId();
  return (
    <div className="dk-field">
      <div className="prompt-field__head">
        <label className="dk-field__label" htmlFor={id}>
          {label}
        </label>
        <div className="seg" role="tablist" aria-label={`${label} view`}>
          <button
            type="button"
            role="tab"
            aria-selected={!preview}
            className={cx("seg__item", !preview && "seg__item--on")}
            onClick={() => setPreview(false)}
          >
            Write
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={preview}
            className={cx("seg__item", preview && "seg__item--on")}
            onClick={() => setPreview(true)}
          >
            Preview
          </button>
        </div>
      </div>
      {preview ? (
        <div className="prompt-field__preview">
          {value.trim() ? <Markdown source={value} /> : <p className="muted">Nothing to preview yet.</p>}
        </div>
      ) : (
        <textarea
          id={id}
          className="dk-input dk-input--mono prompt-field__input"
          rows={rows}
          value={value}
          spellCheck
          onChange={(e) => onChange(e.target.value)}
        />
      )}
      {hint && <div className="dk-field__hint">{hint}</div>}
    </div>
  );
}
