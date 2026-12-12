import { describe, expect, it } from "vitest";
import { parseDiagnostics } from "./diagnostics";

describe("parseDiagnostics", () => {
  it("reads GCC and Clang errors, skipping notes and other files", () => {
    const output = [
      "/work/main.cpp: In function 'int main()':",
      "/work/main.cpp:5:14: error: expected ';' before 'return'",
      "/work/main.cpp:3:7: warning: unused variable 'x' [-Wunused-variable]",
      "/work/main.cpp:2:1: note: declared here",
      "/usr/include/c++/14/iostream:40:3: error: something in a system header",
    ].join("\n");
    expect(parseDiagnostics(output, ["main.cpp"])).toEqual([
      { file: "main.cpp", line: 5, column: 14, severity: "error", message: "expected ';' before 'return'" },
      {
        file: "main.cpp",
        line: 3,
        column: 7,
        severity: "warning",
        message: "unused variable 'x' [-Wunused-variable]",
      },
    ]);
  });

  it("reads javac, which has no column", () => {
    const output = "ListReverser.java:4: error: cannot find symbol\n        return hed;\n               ^\n1 error";
    expect(parseDiagnostics(output, ["ListReverser.java", "Main.java"])).toEqual([
      { file: "ListReverser.java", line: 4, column: undefined, severity: "error", message: "cannot find symbol" },
    ]);
  });

  it("tells similar file names apart", () => {
    const output = "MainTest.java:2: error: ';' expected";
    expect(parseDiagnostics(output, ["Main.java", "MainTest.java"])[0]?.file).toBe("MainTest.java");
  });

  it("reads Go, which has no severity word", () => {
    expect(parseDiagnostics("./main.go:7:2: undefined: fmt.Printn", ["main.go"])).toEqual([
      { file: "main.go", line: 7, column: 2, severity: "error", message: "undefined: fmt.Printn" },
    ]);
  });

  it("reads rustc, where the location follows the message", () => {
    const output = ["error[E0308]: mismatched types", " --> main.rs:3:18", "  |", '3 |     let x: i32 = "no";'].join(
      "\n",
    );
    expect(parseDiagnostics(output, ["main.rs"])).toEqual([
      { file: "main.rs", line: 3, column: 18, severity: "error", message: "mismatched types" },
    ]);
  });

  it("reads C# compilers", () => {
    expect(parseDiagnostics("Program.cs(5,10): error CS1002: ; expected", ["Program.cs"])).toEqual([
      { file: "Program.cs", line: 5, column: 10, severity: "error", message: "; expected" },
    ]);
  });

  it("marks the innermost Python frame in the student's code", () => {
    const output = [
      "Traceback (most recent call last):",
      '  File "/work/main.py", line 9, in <module>',
      "    print(average([]))",
      '  File "/work/main.py", line 3, in average',
      "    return sum(xs) / len(xs)",
      "ZeroDivisionError: division by zero",
    ].join("\n");
    expect(parseDiagnostics(output, ["main.py"])).toEqual([
      { file: "main.py", line: 3, severity: "error", message: "ZeroDivisionError: division by zero" },
    ]);
  });

  it("reads Python syntax errors", () => {
    const output = "  File \"/work/main.py\", line 2\n    def f(\n         ^\nSyntaxError: '(' was never closed";
    expect(parseDiagnostics(output, ["main.py"])).toEqual([
      { file: "main.py", line: 2, severity: "error", message: "SyntaxError: '(' was never closed" },
    ]);
  });

  it("reads Node stack traces", () => {
    const output = [
      "/work/main.js:4",
      "  return xs.lenght.toFixed();",
      "TypeError: Cannot read properties of undefined (reading 'toFixed')",
      "    at average (/work/main.js:4:19)",
      "    at Object.<anonymous> (/work/main.js:7:13)",
    ].join("\n");
    expect(parseDiagnostics(output, ["main.js"])).toEqual([
      {
        file: "main.js",
        line: 4,
        column: 19,
        severity: "error",
        message: "TypeError: Cannot read properties of undefined (reading 'toFixed')",
      },
    ]);
  });

  it("finds nothing in ordinary output", () => {
    expect(parseDiagnostics("4 3 2 1\n", ["Main.java"])).toEqual([]);
    expect(parseDiagnostics("", ["Main.java"])).toEqual([]);
  });
});
