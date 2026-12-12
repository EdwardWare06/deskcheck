import { useState, type ReactNode } from "react";
import type {
  ChoiceOption,
  CodeQuestion,
  Diagnostic,
  Language,
  Matcher,
  MultipleChoice,
  OutputCompare,
  Question,
  ShortAnswer,
  TestCase,
} from "@deskcheck/protocol";
import { Banner, Button, Checkbox, Icon, SelectField, Tag, TextAreaField, TextField, cx } from "@deskcheck/ui";
import { NumberField, PromptField } from "./fields";
import { MonacoField } from "./MonacoField";
import { QUESTION_TYPES, blankToUndefined, capitalize, formMessage, move, nextOptionId } from "./model";

type Props = {
  question: Question;
  index: number;
  onChange(q: Question): void;
  diagnostics: Diagnostic[];
  languages: ReadonlyArray<Language>;
  theme: "light" | "dark";
  /** Which pool the question is in; it needs the whole exam, so the editor provides it. */
  poolField?: ReactNode;
};

export function QuestionForm({ question: q, index, onChange, diagnostics, languages, theme, poolField }: Props) {
  const type = QUESTION_TYPES.find((t) => t.type === q.type);
  const errors = diagnostics.filter((d) => d.severity === "error");
  const warnings = diagnostics.filter((d) => d.severity === "warning");
  const say = (d: Diagnostic) => capitalize(describeIds(q, formMessage(d)));

  return (
    <div className="qform">
      <div className="qform__head">
        <h2 className="qform__title">Question {index + 1}</h2>
        {type && <Tag icon={type.icon}>{type.label}</Tag>}
      </div>

      {errors.length > 0 && (
        <Banner tone="danger" title={errors.length === 1 ? "Fix this before hosting" : "Fix these before hosting"}>
          <ul className="diag-list">
            {errors.map((d, i) => (
              <li key={i}>{say(d)}</li>
            ))}
          </ul>
        </Banner>
      )}
      {warnings.length > 0 && (
        <Banner tone="warn">
          <ul className="diag-list">
            {warnings.map((d, i) => (
              <li key={i}>{say(d)}</li>
            ))}
          </ul>
        </Banner>
      )}

      <div className="qform__row qform__row--title">
        <TextField
          label="Title"
          value={q.title ?? ""}
          placeholder={type?.label}
          hint="Optional. Shown in the question list."
          onChange={(e) => onChange({ ...q, title: blankToUndefined(e.target.value) })}
        />
        <NumberField
          label="Points"
          value={q.points}
          min={0}
          step={0.5}
          onChange={(v) => onChange({ ...q, points: v ?? 0 })}
        />
      </div>

      <PromptField
        label="Prompt"
        value={q.prompt}
        onChange={(prompt) => onChange({ ...q, prompt })}
        hint="Markdown. For code, use a fenced block with its language, like ```cpp, and it's highlighted for students."
        rows={q.type === "code" ? 8 : 6}
      />

      {q.type === "multiple_choice" && <ChoiceForm q={q} onChange={(mc) => onChange({ ...q, ...mc })} />}
      {q.type === "true_false" && (
        <fieldset className="qform__group">
          <legend>Correct answer</legend>
          <div className="radio-row">
            {[true, false].map((v) => (
              <label key={String(v)} className="radio-option">
                <input
                  type="radio"
                  name={`tf-${q.id}`}
                  checked={q.answer === v}
                  onChange={() => onChange({ ...q, answer: v })}
                />
                {v ? "True" : "False"}
              </label>
            ))}
          </div>
        </fieldset>
      )}
      {q.type === "short_answer" && <ShortForm q={q} onChange={(sa) => onChange({ ...q, ...sa })} />}
      {q.type === "long_answer" && (
        <div className="qform__row">
          <NumberField
            label="Minimum words"
            optional
            min={0}
            value={q.min_words}
            hint="Optional. Shown to the student as a target."
            onChange={(v) => onChange({ ...q, min_words: v })}
          />
          <NumberField
            label="Maximum words"
            optional
            min={0}
            value={q.max_words}
            hint="Optional."
            onChange={(v) => onChange({ ...q, max_words: v })}
          />
        </div>
      )}
      {q.type === "code" && (
        <CodeForm q={q} languages={languages} theme={theme} onChange={(c) => onChange({ ...q, ...c })} />
      )}

      {poolField}

      <details className="qform__advanced">
        <summary>Advanced</summary>
        <TextField
          label="Question ID"
          mono
          value={q.id}
          hint="Answers and results refer to this. It doesn't change once you've hosted the exam."
          onChange={(e) => onChange({ ...q, id: e.target.value.trim() })}
        />
      </details>
    </div>
  );
}

/** Messages name options and files by id; the form shows options by position. */
function describeIds(q: Question, message: string): string {
  if (q.type !== "multiple_choice") return message;
  return message.replace(/option `([^`]*)`/g, (whole, id: string) => {
    const i = q.options.findIndex((o) => o.id === id);
    return i < 0 ? whole : `option ${i + 1}`;
  });
}

// ---------------------------------------------------------------------------

function ChoiceForm({
  q,
  onChange,
}: {
  q: MultipleChoice & { id: string };
  onChange(mc: Partial<MultipleChoice>): void;
}) {
  const setOption = (i: number, patch: Partial<ChoiceOption>) => {
    let options = q.options.map((o, j) => (j === i ? { ...o, ...patch } : o));
    // Single-select: marking one correct unmarks the rest.
    if (patch.correct && !q.multiple) options = options.map((o, j) => ({ ...o, correct: j === i }));
    onChange({ options });
  };

  return (
    <fieldset className="qform__group">
      <legend>Options</legend>
      <p className="muted small qform__note">
        {q.multiple ? "Check every correct option." : "Select the correct option."}
      </p>
      <ol className="option-list">
        {q.options.map((o, i) => (
          <li key={o.id} className="option-row">
            <input
              type={q.multiple ? "checkbox" : "radio"}
              name={`correct-${q.id}`}
              checked={o.correct}
              aria-label={`Option ${i + 1} is correct`}
              onChange={(e) => setOption(i, { correct: e.target.checked })}
            />
            <input
              className="dk-input"
              value={o.text}
              placeholder={`Option ${i + 1}`}
              aria-label={`Option ${i + 1} text`}
              onChange={(e) => setOption(i, { text: e.target.value })}
            />
            <Button
              variant="ghost"
              size="sm"
              iconOnly
              icon="arrow-up"
              aria-label={`Move option ${i + 1} up`}
              disabled={i === 0}
              onClick={() => onChange({ options: move(q.options, i, i - 1) })}
            />
            <Button
              variant="ghost"
              size="sm"
              iconOnly
              icon="trash"
              aria-label={`Remove option ${i + 1}`}
              disabled={q.options.length <= 2}
              onClick={() => onChange({ options: q.options.filter((_, j) => j !== i) })}
            />
          </li>
        ))}
      </ol>
      <div>
        <Button
          size="sm"
          icon="add"
          onClick={() =>
            onChange({
              options: [...q.options, { id: nextOptionId(q.options.map((o) => o.id)), text: "", correct: false }],
            })
          }
        >
          Add option
        </Button>
      </div>
      <div className="qform__checks">
        <Checkbox
          label="Students can pick more than one"
          checked={q.multiple}
          onChange={(multiple) => {
            // Going back to single-select keeps only the first correct option.
            const first = q.options.findIndex((o) => o.correct);
            onChange({
              multiple,
              options: multiple ? q.options : q.options.map((o, j) => ({ ...o, correct: j === first })),
            });
          }}
        />
        <Checkbox
          label="Shuffle the options for each student"
          checked={q.shuffle}
          onChange={(shuffle) => onChange({ shuffle })}
        />
      </div>
      {q.multiple && (
        <SelectField
          label="Scoring"
          value={q.scoring}
          options={[
            { value: "all_or_nothing", label: "All or nothing: full points only for exactly the right set" },
            { value: "partial", label: "Partial credit: +1 per right choice, −1 per wrong one, never below zero" },
          ]}
          onChange={(e) => onChange({ scoring: e.target.value as MultipleChoice["scoring"] })}
        />
      )}
    </fieldset>
  );
}

// ---------------------------------------------------------------------------

const MATCHER_KINDS: ReadonlyArray<{ value: Matcher["kind"]; label: string }> = [
  { value: "exact", label: "Text" },
  { value: "regex", label: "Pattern (regex)" },
  { value: "numeric", label: "Number" },
];

function blankMatcher(kind: Matcher["kind"]): Matcher {
  switch (kind) {
    case "exact":
      return { kind, value: "" };
    case "regex":
      return { kind, pattern: "" };
    case "numeric":
      return { kind, value: 0, tolerance: 0 };
  }
}

function ShortForm({ q, onChange }: { q: ShortAnswer; onChange(sa: Partial<ShortAnswer>): void }) {
  const set = (i: number, m: Matcher) => onChange({ accept: q.accept.map((x, j) => (j === i ? m : x)) });
  return (
    <fieldset className="qform__group">
      <legend>Accepted answers</legend>
      <p className="muted small qform__note">
        {q.accept.length === 0
          ? "None yet, so you'll grade this question by hand. Add answers to grade it automatically."
          : "A student's answer is correct if it matches any of these. Extra spaces are ignored."}
      </p>
      {q.accept.map((m, i) => (
        <div key={i} className="matcher-row">
          <select
            className="dk-input dk-select matcher-row__kind"
            aria-label={`Answer ${i + 1} kind`}
            value={m.kind}
            onChange={(e) => set(i, blankMatcher(e.target.value as Matcher["kind"]))}
          >
            {MATCHER_KINDS.map((k) => (
              <option key={k.value} value={k.value}>
                {k.label}
              </option>
            ))}
          </select>
          {m.kind === "exact" && (
            <input
              className="dk-input"
              aria-label={`Answer ${i + 1}`}
              value={m.value}
              placeholder="O(n log n)"
              onChange={(e) => set(i, { ...m, value: e.target.value })}
            />
          )}
          {m.kind === "regex" && (
            <input
              className="dk-input dk-input--mono"
              aria-label={`Answer ${i + 1} pattern`}
              value={m.pattern}
              placeholder="^O\(n\s*log\s*n\)$"
              onChange={(e) => set(i, { ...m, pattern: e.target.value })}
            />
          )}
          {m.kind === "numeric" && (
            <span className="matcher-row__number">
              <input
                className="dk-input"
                inputMode="decimal"
                aria-label={`Answer ${i + 1} value`}
                defaultValue={m.value}
                onChange={(e) => {
                  const v = Number(e.target.value);
                  if (e.target.value.trim() !== "" && !Number.isNaN(v)) set(i, { ...m, value: v });
                }}
              />
              <span className="muted">±</span>
              <input
                className="dk-input"
                inputMode="decimal"
                aria-label={`Answer ${i + 1} tolerance`}
                defaultValue={m.tolerance}
                onChange={(e) => {
                  const v = Number(e.target.value);
                  if (e.target.value.trim() !== "" && !Number.isNaN(v)) set(i, { ...m, tolerance: v });
                }}
              />
            </span>
          )}
          <Button
            variant="ghost"
            size="sm"
            iconOnly
            icon="trash"
            aria-label={`Remove answer ${i + 1}`}
            onClick={() => onChange({ accept: q.accept.filter((_, j) => j !== i) })}
          />
        </div>
      ))}
      <div>
        <Button size="sm" icon="add" onClick={() => onChange({ accept: [...q.accept, blankMatcher("exact")] })}>
          Add answer
        </Button>
      </div>
      <Checkbox
        label="Case-sensitive"
        hint="Off: “Stack” and “stack” both match."
        checked={q.case_sensitive}
        onChange={(case_sensitive) => onChange({ case_sensitive })}
      />
    </fieldset>
  );
}

// ---------------------------------------------------------------------------

const COMPARE: ReadonlyArray<{ value: OutputCompare; label: string }> = [
  { value: "lines", label: "Line by line (ignores trailing spaces)" },
  { value: "tokens", label: "Words and numbers (ignores all spacing)" },
  { value: "exact", label: "Exactly" },
];

function CodeForm({
  q,
  languages,
  theme,
  onChange,
}: {
  q: CodeQuestion;
  languages: ReadonlyArray<Language>;
  theme: "light" | "dark";
  onChange(c: Partial<CodeQuestion>): void;
}) {
  const [fileIndex, setFileIndex] = useState(0);
  const lang = languages.find((l) => l.id === q.language);
  const current = q.files[Math.min(fileIndex, q.files.length - 1)];
  const currentIndex = Math.min(fileIndex, q.files.length - 1);

  const setFile = (i: number, patch: Partial<CodeQuestion["files"][number]>) =>
    onChange({ files: q.files.map((f, j) => (j === i ? { ...f, ...patch } : f)) });
  const setTest = (i: number, patch: Partial<TestCase>) =>
    onChange({ tests: q.tests.map((t, j) => (j === i ? { ...t, ...patch } : t)) });

  const changeLanguage = (id: string) => {
    const next = languages.find((l) => l.id === id);
    const only = q.files.length === 1 ? q.files[0] : undefined;
    // A single untouched starter file follows the language (main.py → Main.java).
    if (next && only && only.name === lang?.main_file && only.content.trim() === "") {
      onChange({ language: id, files: [{ ...only, name: next.main_file }] });
    } else {
      onChange({ language: id });
    }
  };

  return (
    <>
      <div className="qform__row qform__row--three">
        <SelectField
          label="Language"
          value={q.language}
          options={languages.map((l) => ({ value: l.id, label: l.name }))}
          onChange={(e) => changeLanguage(e.target.value)}
        />
        <NumberField
          label="Time limit"
          suffix="ms"
          min={100}
          max={30000}
          step={100}
          value={q.time_limit_ms}
          hint="Per run, including tests."
          onChange={(v) => onChange({ time_limit_ms: v ?? 2000 })}
        />
        <NumberField
          label="Memory limit"
          suffix="MB"
          min={16}
          max={4096}
          value={q.memory_limit_mb}
          onChange={(v) => onChange({ memory_limit_mb: v ?? 256 })}
        />
      </div>

      <fieldset className="qform__group">
        <legend>Starter files</legend>
        <p className="muted small qform__note">
          What students start with. Read-only files (a test harness, say) are visible but can't be edited.
        </p>
        <div className="file-tabs" role="tablist" aria-label="Starter files">
          {q.files.map((f, i) => (
            <button
              key={i}
              type="button"
              role="tab"
              aria-selected={i === currentIndex}
              className={cx("file-tab", i === currentIndex && "file-tab--on")}
              onClick={() => setFileIndex(i)}
            >
              {f.readonly && <Icon name="lock" label="Read-only" />}
              <span className="mono">{f.name || "untitled"}</span>
            </button>
          ))}
          <Button
            variant="ghost"
            size="sm"
            icon="add"
            onClick={() => {
              const ext = lang?.extension ?? "txt";
              let n = q.files.length + 1;
              while (q.files.some((f) => f.name === `file${n}.${ext}`)) n++;
              onChange({ files: [...q.files, { name: `file${n}.${ext}`, content: "", readonly: false }] });
              setFileIndex(q.files.length);
            }}
          >
            Add file
          </Button>
        </div>
        {current && (
          <>
            <div className="file-bar">
              <input
                className="dk-input dk-input--mono"
                aria-label="File name"
                value={current.name}
                onChange={(e) => setFile(currentIndex, { name: e.target.value.trim() })}
              />
              <Checkbox
                label="Read-only for students"
                checked={current.readonly}
                onChange={(readonly) => setFile(currentIndex, { readonly })}
              />
              <Button
                variant="ghost"
                size="sm"
                icon="trash"
                disabled={q.files.length <= 1}
                onClick={() => {
                  onChange({ files: q.files.filter((_, j) => j !== currentIndex) });
                  setFileIndex(Math.max(0, currentIndex - 1));
                }}
              >
                Remove file
              </Button>
            </div>
            <div className="code-box">
              <MonacoField
                key={currentIndex}
                label={`Starter code: ${current.name}`}
                language={lang?.monaco ?? "plaintext"}
                theme={theme}
                height={280}
                value={current.content}
                onChange={(content) => setFile(currentIndex, { content })}
              />
            </div>
          </>
        )}
      </fieldset>

      <fieldset className="qform__group">
        <legend>Running</legend>
        <Checkbox
          label="Students can run their code during the exam"
          hint="Their program runs on your computer, in an isolated container, with the limits above."
          checked={q.allow_run}
          onChange={(allow_run) => onChange({ allow_run })}
        />
        {q.allow_run && (
          <TextAreaField
            label="Default input"
            className="dk-input--mono"
            rows={3}
            value={q.stdin ?? ""}
            hint="Optional. Pre-filled in the student's Input box."
            onChange={(e) => onChange({ stdin: blankToUndefined(e.target.value) })}
          />
        )}
      </fieldset>

      <fieldset className="qform__group">
        <legend>Tests</legend>
        <p className="muted small qform__note">
          Each test feeds input to the program and compares its output. Visible tests are shown to students as examples;
          hidden tests only grade. Points are split by weight.
        </p>
        {q.tests.map((t, i) => (
          <div key={i} className="test-card">
            <div className="test-card__head">
              <input
                className="dk-input"
                aria-label={`Test ${i + 1} name`}
                value={t.name}
                onChange={(e) => setTest(i, { name: e.target.value })}
              />
              <Checkbox label="Hidden" checked={t.hidden} onChange={(hidden) => setTest(i, { hidden })} />
              <label className="inline-field">
                <span className="muted small">Weight</span>
                <input
                  className="dk-input test-card__weight"
                  inputMode="decimal"
                  defaultValue={t.weight}
                  aria-label={`Test ${i + 1} weight`}
                  onChange={(e) => {
                    const v = Number(e.target.value);
                    if (e.target.value.trim() !== "" && !Number.isNaN(v)) setTest(i, { weight: v });
                  }}
                />
              </label>
              <Button
                variant="ghost"
                size="sm"
                iconOnly
                icon="trash"
                aria-label={`Remove test ${i + 1}`}
                onClick={() => onChange({ tests: q.tests.filter((_, j) => j !== i) })}
              />
            </div>
            <div className="test-card__io">
              <TextAreaField
                label="Input"
                className="dk-input--mono"
                rows={3}
                value={t.stdin}
                onChange={(e) => setTest(i, { stdin: e.target.value })}
              />
              <TextAreaField
                label="Expected output"
                className="dk-input--mono"
                rows={3}
                value={t.expected}
                onChange={(e) => setTest(i, { expected: e.target.value })}
              />
            </div>
            <SelectField
              label="Compare"
              value={t.compare}
              options={COMPARE}
              onChange={(e) => setTest(i, { compare: e.target.value as OutputCompare })}
            />
          </div>
        ))}
        <div>
          <Button
            size="sm"
            icon="add"
            onClick={() =>
              onChange({
                tests: [
                  ...q.tests,
                  {
                    name: `Test ${q.tests.length + 1}`,
                    stdin: "",
                    expected: "",
                    hidden: q.tests.length > 0,
                    weight: 1,
                    compare: "lines",
                  },
                ],
              })
            }
          >
            Add test
          </Button>
        </div>
        <Banner tone="info">
          Tests are saved with the exam. Running and automatic grading of code come with the code runner, which isn't
          set up yet; until then, code questions are graded by hand.
        </Banner>
      </fieldset>
    </>
  );
}
