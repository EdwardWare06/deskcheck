import type { Answer, GradingEntry, Question } from "@deskcheck/protocol";

/** Answers that are the same for grading purposes. */
export type AnswerGroup = {
  key: string;
  entries: GradingEntry[];
  /** A short description for the list: "B", "True", the text, "Main.java, 12 lines". */
  preview: string;
};

const squash = (s: string) => s.trim().split(/\s+/).join(" ");

/**
 * The same key means the same answer. Short answers ignore case and spacing;
 * long answers ignore spacing; code ignores trailing spaces and blank lines at
 * the ends, but not indentation or anything else.
 */
export function groupKey(question: Question, answer: Answer | undefined): string {
  if (!answer) return "blank";
  switch (answer.type) {
    case "choice":
      return answer.selected.length ? `choice:${[...answer.selected].sort().join(",")}` : "blank";
    case "boolean":
      return `bool:${answer.value}`;
    case "text": {
      const t = question.type === "short_answer" ? squash(answer.text).toLowerCase() : squash(answer.text);
      return t ? `text:${t}` : "blank";
    }
    case "code": {
      const files = answer.files.map((f) => `${f.name}\u0000${f.content.replace(/[ \t]+$/gm, "").trim()}`);
      return `code:${files.sort().join("\u0001")}`;
    }
  }
}

function preview(question: Question, answer: Answer | undefined): string {
  if (!answer) return "No answer";
  switch (answer.type) {
    case "choice":
      if (answer.selected.length === 0) return "No answer";
      return answer.selected
        .map((id) => {
          const o = question.type === "multiple_choice" ? question.options.find((x) => x.id === id) : undefined;
          return o ? `${id.toUpperCase()}. ${o.text}` : id.toUpperCase();
        })
        .join(" + ");
    case "boolean":
      return answer.value ? "True" : "False";
    case "text":
      return squash(answer.text) || "Left blank";
    case "code": {
      const lines = answer.files.reduce((n, f) => n + (f.content ? f.content.split("\n").length : 0), 0);
      const first =
        answer.files
          .find((f) => f.content.trim())
          ?.content.trim()
          .split("\n")[0] ?? "";
      return lines ? `${lines} lines · ${first}` : "Empty";
    }
  }
}

/** Groups, biggest first; ties keep the class order. */
export function groupAnswers(question: Question, entries: GradingEntry[]): AnswerGroup[] {
  const map = new Map<string, AnswerGroup>();
  for (const e of entries) {
    const k = groupKey(question, e.answer);
    const g = map.get(k);
    if (g) g.entries.push(e);
    else map.set(k, { key: k, entries: [e], preview: preview(question, e.answer) });
  }
  return [...map.values()].sort((a, b) => b.entries.length - a.entries.length);
}

/**
 * Stable stand-in names for blind grading. Numbered by the student's random
 * key, not by join order or name, so the number says nothing about who it is.
 */
export function anonymousNames(keys: string[]): Map<string, string> {
  return new Map([...keys].sort().map((k, i) => [k, `Student ${i + 1}`]));
}
