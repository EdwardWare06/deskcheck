/**
 * Finds the errors in compiler and interpreter output that point at the
 * student's own files, so they can be marked in the editor after Run.
 *
 * Only Run produces these: the editor has no live checking, so students see
 * red squiggles only when they choose to compile. Paths are matched by file
 * name, because the runner compiles in its own directory (`/work/Main.java`).
 * Lines that point anywhere else (system headers, the standard library) are
 * ignored.
 */

export interface Diagnostic {
  file: string;
  /** 1-based. */
  line: number;
  /** 1-based, when the tool reports one. */
  column?: number;
  severity: "error" | "warning";
  message: string;
}

/** Enough to be useful; a cascade of hundreds helps nobody. */
const MAX_DIAGNOSTICS = 50;

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Parses `output` for diagnostics about `files` (file names, no directories). */
export function parseDiagnostics(output: string, files: string[]): Diagnostic[] {
  if (!output || files.length === 0) return [];
  // Longest first, so `Main.java` doesn't shadow `MainTest.java`.
  const names = [...files].sort((a, b) => b.length - a.length).map(escape);
  const file = `(?:[^\\s"'()]*[\\\\/])?(${names.join("|")})`;
  const found: Diagnostic[] = [];
  const add = (d: Diagnostic) => {
    const message = d.message.trim();
    if (!message || !Number.isFinite(d.line) || d.line < 1) return;
    const duplicate = found.some((f) => f.file === d.file && f.line === d.line && f.message === message);
    if (!duplicate && found.length < MAX_DIAGNOSTICS) found.push({ ...d, message });
  };
  const severity = (word: string | undefined): Diagnostic["severity"] =>
    word && /warning/i.test(word) ? "warning" : "error";
  const text = output.replace(/\r\n/g, "\n");
  /** A capture group, or "" when it didn't take part. */
  const g = (m: RegExpMatchArray, i: number) => m[i] ?? "";
  const col = (m: RegExpMatchArray, i: number) => (m[i] ? +m[i] : undefined);

  // rustc: the message comes first, the location on a later "-->" line.
  const rust = new RegExp(`^(error|warning)(?:\\[\\w+\\])?: (.+)\\n(?:.*\\n)*?\\s*--> ${file}:(\\d+):(\\d+)`, "gm");
  for (const m of text.matchAll(rust)) {
    add({ file: g(m, 3), line: +g(m, 4), column: col(m, 5), severity: severity(m[1]), message: g(m, 2) });
  }

  // C# compilers: Program.cs(5,10): error CS1002: ; expected
  const csharp = new RegExp(`^${file}\\((\\d+),(\\d+)\\): (error|warning) \\w+: (.+)$`, "gm");
  for (const m of text.matchAll(csharp)) {
    add({ file: g(m, 1), line: +g(m, 2), column: col(m, 3), severity: severity(m[4]), message: g(m, 5) });
  }

  // GCC, Clang, javac, Go, Kotlin: main.cpp:5:10: error: expected ';'
  // (javac has no column; Go has no "error:" word.)
  const classic = new RegExp(`^${file}:(\\d+)(?::(\\d+))?: (?:(fatal error|error|warning|note): )?(.+)$`, "gm");
  for (const m of text.matchAll(classic)) {
    if (m[4] === "note") continue;
    add({ file: g(m, 1), line: +g(m, 2), column: col(m, 3), severity: severity(m[4]), message: g(m, 5) });
  }

  // Python: the innermost frame in the student's files, and the exception.
  const frames = [...text.matchAll(new RegExp(`File "${file}", line (\\d+)`, "g"))];
  const exception = text
    .split("\n")
    .reverse()
    .find((l) => /^[A-Za-z_][\w.]*(Error|Exception|Interrupt|Exit)\b/.test(l.trim()));
  const innermost = frames.at(-1);
  if (innermost && exception) {
    add({ file: g(innermost, 1), line: +g(innermost, 2), severity: "error", message: exception.trim() });
  }

  // Node: the first stack frame in the student's files, and the error line.
  const nodeError = text.split("\n").find((l) => /^\w*Error\b.*:/.test(l.trim()));
  const nodeFrame = text.match(new RegExp(`\\(${file}:(\\d+):(\\d+)\\)|at ${file}:(\\d+):(\\d+)`));
  if (nodeError && nodeFrame && !innermost) {
    const at = nodeFrame[1] ? 1 : 4;
    add({
      file: g(nodeFrame, at),
      line: +g(nodeFrame, at + 1),
      column: col(nodeFrame, at + 2),
      severity: "error",
      message: nodeError.trim(),
    });
  }

  return found;
}
