import { useState } from "react";
import type { Diagnostic, EditorFeatures, Exam, IntegrityPolicy } from "@deskcheck/protocol";
import { Banner, Checkbox, TextAreaField, TextField } from "@deskcheck/ui";
import { NumberField, PromptField } from "./fields";
import { blankToUndefined, diagnosticPool, formMessage } from "./model";

export function SettingsForm({
  exam,
  onChange,
  diagnostics,
}: {
  exam: Exam;
  onChange(exam: Exam): void;
  diagnostics: Diagnostic[];
}) {
  const s = exam.settings;
  const setEditor = (patch: Partial<EditorFeatures>) =>
    onChange({ ...exam, settings: { ...s, editor: { ...s.editor, ...patch } } });
  const setIntegrity = (patch: Partial<IntegrityPolicy>) =>
    onChange({ ...exam, settings: { ...s, integrity: { ...s.integrity, ...patch } } });
  const errors = diagnostics.filter((d) => d.severity === "error");

  return (
    <div className="qform qform--centered">
      <h2 className="qform__title">Exam settings</h2>
      {errors.length > 0 && (
        <Banner tone="danger" title="Fix before hosting">
          <ul className="diag-list">
            {errors.map((d, i) => {
              const pool = diagnosticPool(d);
              return (
                <li key={i}>
                  {pool !== null && <>Pool “{pool}”: </>}
                  {formMessage(d)}
                </li>
              );
            })}
          </ul>
        </Banner>
      )}

      <div className="qform__row qform__row--title">
        <TextField label="Title" value={exam.title} onChange={(e) => onChange({ ...exam, title: e.target.value })} />
        <NumberField
          label="Time"
          suffix="minutes"
          min={1}
          max={1440}
          value={exam.duration_minutes}
          onChange={(v) => onChange({ ...exam, duration_minutes: Math.round(v ?? 50) })}
        />
      </div>
      <TextField
        label="Course"
        value={exam.course ?? ""}
        placeholder="CSC 132"
        hint="Optional. Shown next to the title."
        onChange={(e) => onChange({ ...exam, course: blankToUndefined(e.target.value) })}
      />
      <PromptField
        label="Instructions"
        value={exam.instructions ?? ""}
        rows={5}
        hint="Optional. Students read these in the waiting room before the exam starts, and can reopen them during it."
        onChange={(v) => onChange({ ...exam, instructions: blankToUndefined(v) })}
      />
      <Checkbox
        label="Shuffle question order for each student"
        hint="Each student gets their own order, the same every time they reconnect."
        checked={s.shuffle_questions}
        onChange={(shuffle_questions) => onChange({ ...exam, settings: { ...s, shuffle_questions } })}
      />

      <fieldset className="qform__group">
        <legend>Editor help</legend>
        <p className="muted small qform__note">
          What the code editor does for students. Code completion and AI are never available.
        </p>
        <Checkbox
          label="Close brackets and quotes automatically"
          checked={s.editor.auto_close_brackets}
          onChange={(auto_close_brackets) => setEditor({ auto_close_brackets })}
        />
        <Checkbox
          label="Indent automatically"
          checked={s.editor.auto_indent}
          onChange={(auto_indent) => setEditor({ auto_indent })}
        />
        <Checkbox
          label="Highlight matching brackets"
          checked={s.editor.bracket_matching}
          onChange={(bracket_matching) => setEditor({ bracket_matching })}
        />
        <Checkbox
          label="Suggest words already in the file"
          hint="Plain word completion, no knowledge of the language."
          checked={s.editor.word_suggestions}
          onChange={(word_suggestions) => setEditor({ word_suggestions })}
        />
        <Checkbox
          label="Offer snippets"
          hint="Templates for common structures, such as a for loop."
          checked={s.editor.snippets}
          onChange={(snippets) => setEditor({ snippets })}
        />
      </fieldset>

      <fieldset className="qform__group">
        <legend>Leaving the exam</legend>
        <p className="muted small qform__note">
          Nothing is ever penalized automatically. These settings decide how prominently events show on your dashboard.
        </p>
        <div className="qform__row">
          <NumberField
            label="Ignore brief focus loss under"
            suffix="seconds"
            min={0}
            step={0.5}
            value={s.integrity.grace_ms / 1000}
            hint="A notification popping up, for example."
            onChange={(v) => setIntegrity({ grace_ms: Math.round((v ?? 2) * 1000) })}
          />
          <NumberField
            label="Flag absences longer than"
            suffix="seconds"
            min={1}
            value={s.integrity.flag_after_ms / 1000}
            onChange={(v) => setIntegrity({ flag_after_ms: Math.round((v ?? 10) * 1000) })}
          />
        </div>
        <Checkbox
          label="Pause a student's exam when something is flagged"
          hint="Their clock stops and they see “Waiting for the proctor” until you release them from the dashboard. They get the time back."
          checked={s.integrity.hold_on_flag}
          onChange={(hold_on_flag) => setIntegrity({ hold_on_flag })}
        />
        <BlockedAppsField
          value={s.integrity.blocked_apps}
          onChange={(blocked_apps) => setIntegrity({ blocked_apps })}
        />
      </fieldset>
    </div>
  );
}

/** One app per line. The text is kept as typed; only non-empty lines are saved. */
function BlockedAppsField({ value, onChange }: { value: string[]; onChange(apps: string[]): void }) {
  const [text, setText] = useState(value.join("\n"));
  return (
    <TextAreaField
      label="Also block these apps"
      rows={3}
      value={text}
      hint="One per line, as the app is named on the computer (e.g. Discord). Common chat, screen-sharing, remote-control and AI apps (Zoom, Discord, TeamViewer, ChatGPT and others) are always on the list."
      onChange={(e) => {
        setText(e.target.value);
        onChange(
          e.target.value
            .split("\n")
            .map((l) => l.trim())
            .filter((l) => l !== ""),
        );
      }}
    />
  );
}
