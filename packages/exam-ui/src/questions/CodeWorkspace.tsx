import { useCallback, useMemo, useRef, useState } from "react";
import type {
  Answer,
  EditorFeatures,
  ExampleTest,
  FileContent,
  RunResult,
  SourceFile,
  TextChange,
} from "@deskcheck/protocol";
import { Button, Icon, Kbd, cx } from "@deskcheck/ui";
import { CodeEditor, markRunDiagnostics } from "../editor/CodeEditor";
import { parseDiagnostics, type Diagnostic } from "../editor/diagnostics";
import "./problems.css";
import { Splitter } from "../Splitter";

export interface CodeWorkspaceProps {
  questionId: string;
  languageName: string;
  monacoLanguage: string;
  files: SourceFile[];
  answer: Answer | undefined;
  features: EditorFeatures;
  allowRun: boolean;
  defaultStdin?: string;
  examples: ExampleTest[];
  timeLimitMs: number;
  theme: "light" | "dark";
  disabled?: boolean;
  onAnswer(answer: Answer): void;
  onEdits(file: string, changes: TextChange[]): void;
  onRun(files: FileContent[], stdin: string): Promise<RunResult>;
  onPasteBlocked(chars: number): void;
  onLargeInsertion(chars: number): void;
  onCursor(line: number, column: number): void;
}

type RunState =
  | { status: "idle" }
  | { status: "running"; startedAt: number }
  | { status: "done"; result: RunResult; stdin: string; at: number; diagnostics: Diagnostic[] }
  | { status: "error"; message: string };

const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);

export function CodeWorkspace(props: CodeWorkspaceProps) {
  const { questionId, files, answer } = props;
  const [activeFile, setActiveFile] = useState(files[0]?.name ?? "");
  const [panelSize, setPanelSize] = useState(0.68);
  const [panelTab, setPanelTab] = useState<"input" | "output">("input");
  const [stdin, setStdin] = useState(props.defaultStdin ?? props.examples[0]?.stdin ?? "");
  const [run, setRun] = useState<RunState>({ status: "idle" });
  const [reveal, setReveal] = useState<{ line: number; column?: number }>();

  // Current contents of every editable file. Starts from the saved answer (if
  // any) and falls back to the starter code.
  const contents = useRef<Map<string, string> | null>(null);
  if (contents.current === null) {
    const saved = answer?.type === "code" ? answer.files : [];
    contents.current = new Map(files.map((f) => [f.name, saved.find((s) => s.name === f.name)?.content ?? f.content]));
  }

  const file = files.find((f) => f.name === activeFile) ?? files[0];

  const emitAnswer = useCallback(() => {
    const map = contents.current!;
    props.onAnswer({
      type: "code",
      files: files.filter((f) => !f.readonly).map((f) => ({ name: f.name, content: map.get(f.name) ?? "" })),
    });
  }, [files, props.onAnswer]);

  const doRun = useCallback(async () => {
    if (!props.allowRun || run.status === "running") return;
    const map = contents.current!;
    const all: FileContent[] = files.map((f) => ({ name: f.name, content: map.get(f.name) ?? f.content }));
    const names = files.map((f) => f.name);
    markRunDiagnostics(questionId, names, []);
    setRun({ status: "running", startedAt: Date.now() });
    setPanelTab("output");
    try {
      const result = await props.onRun(all, stdin);
      const diagnostics = parseDiagnostics(problemOutput(result), names);
      markRunDiagnostics(questionId, names, diagnostics);
      setRun({ status: "done", result, stdin, at: Date.now(), diagnostics });
    } catch (e) {
      setRun({ status: "error", message: e instanceof Error ? e.message : String(e) });
    }
  }, [files, questionId, props.allowRun, props.onRun, run.status, stdin]);

  const showProblem = useCallback((d: Diagnostic) => {
    setActiveFile(d.file);
    setReveal({ line: d.line, column: d.column });
  }, []);

  if (!file) return null;

  return (
    <div className="dk-workspace" style={{ gridTemplateRows: `${panelSize}fr auto ${1 - panelSize}fr` }}>
      <div className="dk-workspace__editor">
        <div className="dk-tabs" role="tablist" aria-label="Files">
          {files.map((f) => (
            <button
              key={f.name}
              role="tab"
              aria-selected={f.name === file.name}
              className={cx("dk-tab", f.name === file.name && "dk-tab--active")}
              onClick={() => setActiveFile(f.name)}
              title={f.readonly ? `${f.name} (read-only)` : f.name}
            >
              <Icon name={f.readonly ? "lock" : "file-code"} />
              <span>{f.name}</span>
            </button>
          ))}
          <div className="dk-tabs__spacer" />
          <span className="dk-tabs__lang">{props.languageName}</span>
          {props.allowRun && (
            <Button
              variant="primary"
              size="sm"
              icon={run.status === "running" ? "loading" : "play"}
              className={run.status === "running" ? "dk-spin-icon" : undefined}
              disabled={run.status === "running" || props.disabled}
              onClick={doRun}
              title={`Run (${isMac ? "⌘" : "Ctrl"}+Enter)`}
            >
              Run
            </Button>
          )}
        </div>
        <CodeEditor
          questionId={questionId}
          fileName={file.name}
          language={props.monacoLanguage}
          initialContent={contents.current.get(file.name) ?? file.content}
          readOnly={file.readonly || !!props.disabled}
          features={props.features}
          theme={props.theme}
          onChange={(content, changes) => {
            contents.current!.set(file.name, content);
            props.onEdits(file.name, changes);
            emitAnswer();
          }}
          onPasteBlocked={props.onPasteBlocked}
          onLargeInsertion={props.onLargeInsertion}
          onCursor={props.onCursor}
          onRun={doRun}
          reveal={reveal}
        />
      </div>

      <Splitter
        direction="vertical"
        value={panelSize}
        onChange={setPanelSize}
        min={0.25}
        max={0.9}
        label="Resize output panel"
      />

      <div className="dk-panel">
        <div className="dk-panel__tabs" role="tablist" aria-label="Run panel">
          <button
            role="tab"
            aria-selected={panelTab === "input"}
            className={cx("dk-panel__tab", panelTab === "input" && "dk-panel__tab--active")}
            onClick={() => setPanelTab("input")}
          >
            Input
          </button>
          <button
            role="tab"
            aria-selected={panelTab === "output"}
            className={cx("dk-panel__tab", panelTab === "output" && "dk-panel__tab--active")}
            onClick={() => setPanelTab("output")}
          >
            Output
            {run.status === "done" && <RunBadge result={run.result} />}
          </button>
          <div className="dk-tabs__spacer" />
          {!props.allowRun && <span className="dk-panel__note">Running code is turned off for this question</span>}
        </div>
        <div className="dk-panel__body">
          {panelTab === "input" ? (
            <InputTab
              stdin={stdin}
              onStdin={setStdin}
              examples={props.examples}
              allowRun={props.allowRun}
              runHint={
                <>
                  <Kbd>{isMac ? "⌘" : "Ctrl"}</Kbd> <Kbd>Enter</Kbd> runs your code with this input.
                </>
              }
            />
          ) : (
            <OutputTab run={run} examples={props.examples} timeLimitMs={props.timeLimitMs} onProblem={showProblem} />
          )}
        </div>
      </div>
    </div>
  );
}

function RunBadge({ result }: { result: RunResult }) {
  const ok = result.status === "finished" && result.exit_code === 0;
  return <span className={cx("dk-dot", ok ? "dk-dot--ok" : "dk-dot--danger")} aria-hidden />;
}

function InputTab({
  stdin,
  onStdin,
  examples,
  allowRun,
  runHint,
}: {
  stdin: string;
  onStdin(s: string): void;
  examples: ExampleTest[];
  allowRun: boolean;
  runHint: React.ReactNode;
}) {
  return (
    <div className="dk-input-tab">
      <div className="dk-input-tab__stdin">
        <label className="dk-panel__label" htmlFor="dk-stdin">
          Standard input
        </label>
        <textarea
          id="dk-stdin"
          className="dk-stdin"
          value={stdin}
          onChange={(e) => onStdin(e.target.value)}
          spellCheck={false}
          disabled={!allowRun}
        />
        {allowRun && <div className="dk-panel__hint">{runHint}</div>}
      </div>
      {examples.length > 0 && (
        <div className="dk-examples">
          <div className="dk-panel__label">Examples</div>
          {examples.map((ex) => (
            <div key={ex.name} className="dk-example">
              <div className="dk-example__head">
                <span>{ex.name}</span>
                {allowRun && (
                  <Button variant="ghost" size="sm" onClick={() => onStdin(ex.stdin)}>
                    Use as input
                  </Button>
                )}
              </div>
              <div className="dk-example__io">
                <div>
                  <div className="dk-example__caption">Input</div>
                  <pre className="dk-selectable">{ex.stdin || " "}</pre>
                </div>
                <div>
                  <div className="dk-example__caption">Expected output</div>
                  <pre className="dk-selectable">{ex.expected || " "}</pre>
                </div>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

/** Same rule as the host's default `lines` comparison. */
function sameOutput(expected: string, actual: string): boolean {
  const norm = (s: string) => {
    const lines = s
      .replace(/\r\n/g, "\n")
      .split("\n")
      .map((l) => l.trimEnd());
    while (lines.length && lines[lines.length - 1] === "") lines.pop();
    return lines.join("\n");
  };
  return norm(expected) === norm(actual);
}

/** The text a run's errors are read from: the compiler's output, or a crash's stderr. */
function problemOutput(result: RunResult): string {
  if (result.status === "compile_error") return result.output;
  if (result.status === "finished" && result.exit_code !== 0) return result.stderr;
  return "";
}

/** A run's errors, each a link to its line in the editor. */
function ProblemList({ problems, onProblem }: { problems: Diagnostic[]; onProblem(d: Diagnostic): void }) {
  if (problems.length === 0) return null;
  return (
    <ul className="dk-problems" aria-label="Problems">
      {problems.map((d, i) => (
        <li key={i}>
          <button type="button" className="dk-problems__item" onClick={() => onProblem(d)}>
            <Icon name={d.severity === "error" ? "error" : "warning"} className={`dk-problems__icon--${d.severity}`} />
            <span className="dk-problems__where">
              {d.file}:{d.line}
            </span>
            <span className="dk-problems__message">{d.message}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

function OutputTab({
  run,
  examples,
  timeLimitMs,
  onProblem,
}: {
  run: RunState;
  examples: ExampleTest[];
  timeLimitMs: number;
  onProblem(d: Diagnostic): void;
}) {
  const matchingExample = useMemo(
    () => (run.status === "done" ? examples.find((e) => e.stdin === run.stdin) : undefined),
    [run, examples],
  );

  switch (run.status) {
    case "idle":
      return <div className="dk-output-empty">Run your code to see its output here.</div>;
    case "running":
      return (
        <div className="dk-output-empty">
          <Icon name="loading" className="dk-spin" /> Compiling and running…
        </div>
      );
    case "error":
      return <div className="dk-output-status dk-output-status--danger">Couldn't run: {run.message}</div>;
  }

  const r = run.result;
  switch (r.status) {
    case "unavailable":
      return <div className="dk-output-status">{r.reason}</div>;
    case "busy":
      return <div className="dk-output-status">Your previous run is still going. Try again in a moment.</div>;
    case "compile_error":
      return (
        <div className="dk-output">
          <div className="dk-output-status dk-output-status--danger">
            <Icon name="error" /> Compilation failed
          </div>
          <ProblemList problems={run.diagnostics} onProblem={onProblem} />
          <pre className="dk-output__text dk-output__text--error dk-selectable">{r.output}</pre>
        </div>
      );
    case "timed_out":
      return (
        <div className="dk-output">
          <div className="dk-output-status dk-output-status--danger">
            <Icon name="watch" /> Stopped after {r.limit_ms / 1000} s (time limit). Check for an infinite loop.
          </div>
          {r.stdout && <pre className="dk-output__text dk-selectable">{r.stdout}</pre>}
        </div>
      );
    case "finished": {
      const verdict =
        matchingExample && r.exit_code === 0
          ? sameOutput(matchingExample.expected, r.stdout)
            ? { tone: "ok", text: `Matches the expected output for “${matchingExample.name}”` }
            : { tone: "warn", text: `Differs from the expected output for “${matchingExample.name}”` }
          : null;
      return (
        <div className="dk-output">
          <div className={cx("dk-output-status", r.exit_code !== 0 && "dk-output-status--danger")}>
            <Icon name={r.exit_code === 0 ? "pass" : "error"} />
            Exited with code {r.exit_code} · {r.duration_ms} ms
            {r.duration_ms > timeLimitMs * 0.8 && r.exit_code === 0 && " · close to the time limit"}
          </div>
          {verdict && (
            <div className={cx("dk-output-verdict", `dk-output-verdict--${verdict.tone}`)}>
              <Icon name={verdict.tone === "ok" ? "check" : "diff"} /> {verdict.text}
            </div>
          )}
          <pre className="dk-output__text dk-selectable">
            {r.stdout || <span className="dk-faint">(no output)</span>}
          </pre>
          <ProblemList problems={run.diagnostics} onProblem={onProblem} />
          {r.stderr && <pre className="dk-output__text dk-output__text--stderr dk-selectable">{r.stderr}</pre>}
          {r.truncated && <div className="dk-panel__hint">Output was cut off at the size limit.</div>}
        </div>
      );
    }
  }
}
