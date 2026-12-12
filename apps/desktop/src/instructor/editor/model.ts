import type { Diagnostic, Exam, Language, Question } from "@deskcheck/protocol";

export type QuestionType = Question["type"];

export const QUESTION_TYPES: ReadonlyArray<{ type: QuestionType; label: string; icon: string; hint: string }> = [
  { type: "multiple_choice", label: "Multiple choice", icon: "list-selection", hint: "One or more correct options" },
  { type: "true_false", label: "True or false", icon: "pass", hint: "A single statement" },
  {
    type: "short_answer",
    label: "Short answer",
    icon: "symbol-string",
    hint: "A word, number or phrase, graded automatically",
  },
  { type: "long_answer", label: "Written answer", icon: "note", hint: "Paragraphs, graded by you" },
  { type: "code", label: "Code", icon: "code", hint: "Write a program in the editor, with tests" },
];

export function nextQuestionId(exam: Exam): string {
  const used = new Set(exam.questions.map((q) => q.id));
  let n = exam.questions.length + 1;
  while (used.has(`q${n}`)) n++;
  return `q${n}`;
}

export function nextOptionId(used: ReadonlyArray<string>): string {
  for (let round = 0; ; round++) {
    for (const letter of "abcdefghijklmnopqrstuvwxyz") {
      const id = round === 0 ? letter : `${letter}${round + 1}`;
      if (!used.includes(id)) return id;
    }
  }
}

export function newQuestion(type: QuestionType, exam: Exam, languages: ReadonlyArray<Language>): Question {
  const base = { id: nextQuestionId(exam), prompt: "", points: type === "code" ? 5 : 1 };
  switch (type) {
    case "multiple_choice":
      return {
        ...base,
        type,
        options: [
          { id: "a", text: "", correct: true },
          { id: "b", text: "", correct: false },
          { id: "c", text: "", correct: false },
          { id: "d", text: "", correct: false },
        ],
        multiple: false,
        shuffle: true,
        scoring: "all_or_nothing",
      };
    case "true_false":
      return { ...base, type, answer: true };
    case "short_answer":
      return { ...base, type, accept: [], case_sensitive: false };
    case "long_answer":
      return { ...base, type };
    case "code": {
      const lang = languages.find((l) => l.id === "python") ?? languages[0];
      return {
        ...base,
        type,
        language: lang?.id ?? "python",
        files: [{ name: lang?.main_file ?? "main.py", content: "", readonly: false }],
        allow_run: true,
        tests: [],
        time_limit_ms: 2000,
        memory_limit_mb: 256,
      };
    }
  }
}

/** Index of the question a diagnostic is about, from paths like `questions[2] ("q3").options`. */
export function diagnosticQuestion(d: Diagnostic): number | null {
  const m = /^questions\[(\d+)\]/.exec(d.path);
  return m ? Number(m[1]) : null;
}

export function questionDiagnostics(all: ReadonlyArray<Diagnostic>, index: number): Diagnostic[] {
  return all.filter((d) => diagnosticQuestion(d) === index);
}

export function examDiagnostics(all: ReadonlyArray<Diagnostic>): Diagnostic[] {
  return all.filter((d) => diagnosticQuestion(d) === null);
}

/**
 * Validation messages are written for people editing the TOML file by hand.
 * In the form, say the same thing in the form's words.
 */
export function formMessage(d: Diagnostic): string {
  return d.message
    .replace("no option is marked `correct = true`", "no option is marked as correct")
    .replace(/accept_regex `([^`]*)`/, "the pattern `$1`")
    .replace("accept_number needs", "a number answer needs")
    .replace("time_limit_ms must be", "the time limit (ms) must be")
    .replace("memory_limit_mb must be", "the memory limit (MB) must be")
    .replace("min_words is larger than max_words", "the minimum word count is larger than the maximum");
}

export function blankToUndefined(s: string): string | undefined {
  return s.trim() === "" ? undefined : s;
}

/** Move item `from` to position `to`, returning a new array. */
export function move<T>(items: ReadonlyArray<T>, from: number, to: number): T[] {
  const out = [...items];
  const [item] = out.splice(from, 1);
  if (item !== undefined) out.splice(Math.max(0, Math.min(out.length, to)), 0, item);
  return out;
}
