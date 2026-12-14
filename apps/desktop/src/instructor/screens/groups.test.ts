import { describe, expect, it } from "vitest";
import type { Answer, GradingEntry, Question } from "@deskcheck/protocol";
import { anonymousNames, groupAnswers, groupKey } from "./groups";

const short = { type: "short_answer", id: "q", prompt: "", points: 1, accept: [] } as unknown as Question;
const code = { type: "code", id: "c", prompt: "", points: 5 } as unknown as Question;

const entry = (key: string, answer?: Answer): GradingEntry =>
  ({
    key,
    name: key,
    student_id: key,
    status: "submitted",
    answer,
    auto: { status: "needs_review" },
  }) as unknown as GradingEntry;

describe("grouping identical answers", () => {
  it("treats short answers alike regardless of case and spacing", () => {
    expect(groupKey(short, { type: "text", text: "  Hello   World" })).toBe(
      groupKey(short, { type: "text", text: "hello world " }),
    );
    expect(groupKey(short, { type: "text", text: "  " })).toBe("blank");
    expect(groupKey(short, undefined)).toBe("blank");
  });

  it("keeps indentation in code but ignores trailing spaces", () => {
    const a: Answer = { type: "code", files: [{ name: "a.py", content: "if x:\n    y()  \n" }] };
    const b: Answer = { type: "code", files: [{ name: "a.py", content: "if x:\n    y()" }] };
    const c: Answer = { type: "code", files: [{ name: "a.py", content: "if x:\n  y()" }] };
    expect(groupKey(code, a)).toBe(groupKey(code, b));
    expect(groupKey(code, a)).not.toBe(groupKey(code, c));
  });

  it("orders choices so A+B equals B+A, and puts the biggest group first", () => {
    const mc = { type: "multiple_choice", options: [] } as unknown as Question;
    const groups = groupAnswers(mc, [
      entry("1", { type: "choice", selected: ["b"] }),
      entry("2", { type: "choice", selected: ["a", "b"] }),
      entry("3", { type: "choice", selected: ["b", "a"] }),
    ]);
    expect(groups.map((g) => g.entries.map((e) => e.key))).toEqual([["2", "3"], ["1"]]);
  });
});

describe("blind grading", () => {
  it("numbers students by key, not by order", () => {
    const names = anonymousNames(["c9", "a1", "b5"]);
    expect(names.get("a1")).toBe("Student 1");
    expect(names.get("c9")).toBe("Student 3");
  });
});
