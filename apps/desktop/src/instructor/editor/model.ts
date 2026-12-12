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

/** The pool a diagnostic is about, from paths like `pools.recursion`. */
export function diagnosticPool(d: Diagnostic): string | null {
  return d.path.startsWith("pools.") ? d.path.slice("pools.".length) : null;
}

export function poolDiagnostics(all: ReadonlyArray<Diagnostic>, pool: string | undefined): Diagnostic[] {
  return pool === undefined ? [] : all.filter((d) => diagnosticPool(d) === pool);
}

// ---------------------------------------------------------------------------
// Question pools. The form keeps `exam.pools` in step with the questions: a
// pool exists while a question is in it. (The file can say more; the Source
// tab edits it directly.)
// ---------------------------------------------------------------------------

/**
 * Replace question `index`, creating its pool if it names a new one and
 * dropping the pool it left if nothing else is in it. A pool renamed by
 * typing keeps its `pick`.
 */
export function replaceQuestion(exam: Exam, index: number, q: Question): Exam {
  const left = exam.questions[index]?.pool;
  const questions = exam.questions.map((x, i) => (i === index ? q : x));
  let pools = exam.pools;
  const leftEmpty = left !== undefined && left !== q.pool && !questions.some((x) => x.pool === left);
  if (q.pool !== undefined && !pools.some((p) => p.id === q.pool)) {
    const pick = (leftEmpty && pools.find((p) => p.id === left)?.pick) || 1;
    pools = [...pools, { id: q.pool, pick }];
  }
  if (leftEmpty) pools = pools.filter((p) => p.id !== left);
  return { ...exam, questions, pools };
}

/** Remove question `index`, and its pool if it was the last one in it. */
export function removeQuestion(exam: Exam, index: number): Exam {
  const left = exam.questions[index]?.pool;
  const questions = exam.questions.filter((_, i) => i !== index);
  const pools =
    left !== undefined && !questions.some((q) => q.pool === left)
      ? exam.pools.filter((p) => p.id !== left)
      : exam.pools;
  return { ...exam, questions, pools };
}

export function setPoolPick(exam: Exam, pool: string, pick: number): Exam {
  return { ...exam, pools: exam.pools.map((p) => (p.id === pool ? { ...p, pick } : p)) };
}

/** Whether a question is given to only some students (its pool exists). */
function isPooled(exam: Exam, q: Question): boolean {
  return q.pool !== undefined && exam.pools.some((p) => p.id === q.pool);
}

/** How many questions each student gets. Mirrors `Exam::questions_per_student` in Rust. */
export function questionsPerStudent(exam: Exam): number {
  const unpooled = exam.questions.filter((q) => !isPooled(exam, q)).length;
  return exam.pools.reduce(
    (n, p) => n + Math.min(p.pick, exam.questions.filter((q) => q.pool === p.id).length),
    unpooled,
  );
}

/**
 * The points a student's exam is worth; each pool counts at its highest
 * value if its questions differ. Mirrors `Exam::total_points` in Rust.
 */
export function studentPoints(exam: Exam): number {
  const unpooled = exam.questions.filter((q) => !isPooled(exam, q)).reduce((n, q) => n + q.points, 0);
  return exam.pools.reduce((n, p) => {
    const points = exam.questions.filter((q) => q.pool === p.id).map((q) => q.points);
    return n + Math.max(0, ...points) * Math.min(p.pick, points.length);
  }, unpooled);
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
    .replace("min_words is larger than max_words", "the minimum word count is larger than the maximum")
    .replace(/^picks (\d+ questions?),/, "each student is to get $1,")
    .replace("pick must be at least 1", "each student must get at least one question from the pool")
    .replace(/; add `pool = "[^"]*"` to its questions$/, "");
}

export function capitalize(s: string): string {
  return s.charAt(0).toUpperCase() + s.slice(1);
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
