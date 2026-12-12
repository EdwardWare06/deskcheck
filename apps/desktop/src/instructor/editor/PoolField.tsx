import { useId } from "react";
import type { Diagnostic, Exam, Question } from "@deskcheck/protocol";
import { Banner, TextField, pluralize } from "@deskcheck/ui";
import { NumberField } from "./fields";
import { capitalize, formMessage } from "./model";
import "../pools.css";

/**
 * Which pool a question is in, and how many of that pool's questions each
 * student gets. The count belongs to the pool, so changing it here changes it
 * for every question in the pool.
 */
export function PoolField({
  exam,
  question: q,
  diagnostics,
  onPoolChange,
  onPickChange,
}: {
  exam: Exam;
  question: Question;
  /** About this question's pool. */
  diagnostics: Diagnostic[];
  onPoolChange(pool: string | undefined): void;
  onPickChange(pick: number): void;
}) {
  const listId = useId();
  const pool = q.pool === undefined ? undefined : exam.pools.find((p) => p.id === q.pool);
  const size = q.pool === undefined ? 0 : exam.questions.filter((x) => x.pool === q.pool).length;
  const errors = diagnostics.filter((d) => d.severity === "error");
  const warnings = diagnostics.filter((d) => d.severity === "warning");

  return (
    <fieldset className="qform__group pool-field">
      <legend>Question pool</legend>
      <p className="muted small qform__note">
        Questions in the same pool are interchangeable: each student gets only some of them, picked for that student and
        kept if they reconnect. The others aren't sent to them.
      </p>
      <div className="qform__row">
        <TextField
          label="Pool"
          mono
          list={listId}
          placeholder="Not in a pool"
          value={q.pool ?? ""}
          hint={
            exam.pools.length > 0
              ? "Type a new name, or pick an existing pool."
              : "Give the pool a name, then use the same name on the other questions."
          }
          onChange={(e) => onPoolChange(e.target.value.trim() || undefined)}
        />
        {pool && (
          <NumberField
            label="Questions per student"
            min={1}
            max={size}
            step={1}
            value={pool.pick}
            hint={`Of the ${pluralize(size, "question")} in this pool.`}
            onChange={(v) => onPickChange(Math.max(0, Math.round(v ?? 1)))}
          />
        )}
      </div>
      <datalist id={listId}>
        {exam.pools.map((p) => (
          <option key={p.id} value={p.id} />
        ))}
      </datalist>
      {errors.length > 0 && (
        <Banner tone="danger">
          <ul className="diag-list">
            {errors.map((d, i) => (
              <li key={i}>{capitalize(formMessage(d))}</li>
            ))}
          </ul>
        </Banner>
      )}
      {warnings.length > 0 && (
        <Banner tone="warn">
          <ul className="diag-list">
            {warnings.map((d, i) => (
              <li key={i}>{capitalize(formMessage(d))}</li>
            ))}
          </ul>
        </Banner>
      )}
    </fieldset>
  );
}
