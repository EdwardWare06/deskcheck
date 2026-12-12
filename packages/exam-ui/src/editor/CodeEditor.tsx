import { useEffect, useRef } from "react";
import type { EditorFeatures, TextChange } from "@deskcheck/protocol";
import { monaco, monacoTheme } from "./monaco";
import { guardClipboard } from "../clipboard";
import { enableSnippets } from "./snippets";
import type { Diagnostic } from "./diagnostics";

/** An insertion this long that was not an internal paste is reported. */
export const LARGE_INSERTION_CHARS = 80;

export interface CodeEditorProps {
  /** Models are cached per (question, file), so switching questions keeps each
   * file's undo history, cursor and scroll position. */
  questionId: string;
  fileName: string;
  /** Monaco language id. */
  language: string;
  /** Used only when this file's model is first created. */
  initialContent: string;
  readOnly: boolean;
  features: EditorFeatures;
  theme: "light" | "dark";
  fontSize?: number;
  onChange(content: string, changes: TextChange[]): void;
  onPasteBlocked(chars: number): void;
  onLargeInsertion(chars: number): void;
  onCursor?(line: number, column: number): void;
  /** Ctrl/Cmd+Enter. */
  onRun?(): void;
  /** Move the cursor here (e.g. a compiler error was clicked); a new object each time. */
  reveal?: { line: number; column?: number };
}

const models = new Map<string, monaco.editor.ITextModel>();
const viewStates = new Map<string, monaco.editor.ICodeEditorViewState | null>();
/** The last run's diagnostics per file, applied when the file's model exists. */
const runDiagnostics = new Map<string, Diagnostic[]>();
const RUN_MARKERS = "deskcheck-run";

function applyRunMarkers(key: string, model: monaco.editor.ITextModel) {
  const markers = (runDiagnostics.get(key) ?? []).map((d) => {
    const line = Math.min(d.line, model.getLineCount());
    const word = d.column ? model.getWordAtPosition({ lineNumber: line, column: d.column }) : null;
    return {
      severity: d.severity === "error" ? monaco.MarkerSeverity.Error : monaco.MarkerSeverity.Warning,
      message: d.message,
      source: "Run",
      startLineNumber: line,
      startColumn: word?.startColumn ?? d.column ?? model.getLineFirstNonWhitespaceColumn(line) ?? 1,
      endLineNumber: line,
      endColumn: word?.endColumn ?? (d.column ? d.column + 1 : model.getLineMaxColumn(line)),
    };
  });
  monaco.editor.setModelMarkers(model, RUN_MARKERS, markers);
}

/**
 * Marks a run's errors in a question's files, replacing the previous run's.
 * Pass no diagnostics to clear them.
 */
export function markRunDiagnostics(questionId: string, fileNames: string[], diagnostics: Diagnostic[]): void {
  for (const name of fileNames) {
    const key = modelKey(questionId, name);
    runDiagnostics.set(
      key,
      diagnostics.filter((d) => d.file === name),
    );
    const model = models.get(key);
    if (model && !model.isDisposed()) applyRunMarkers(key, model);
  }
}

function modelKey(questionId: string, fileName: string): string {
  return `${questionId}/${fileName}`;
}

function getOrCreateModel(key: string, content: string, language: string): monaco.editor.ITextModel {
  let model = models.get(key);
  if (!model || model.isDisposed()) {
    model = monaco.editor.createModel(content, language, monaco.Uri.parse(`exam:///${key}`));
    model.setEOL(monaco.editor.EndOfLineSequence.LF);
    model.updateOptions({ tabSize: 4, insertSpaces: true });
    models.set(key, model);
    applyRunMarkers(key, model);
  }
  return model;
}

/** Current text of a cached file, if the student has opened it. */
export function currentModelText(questionId: string, fileName: string): string | undefined {
  return models.get(modelKey(questionId, fileName))?.getValue();
}

/** Free every model; call when an exam session ends. */
export function disposeExamModels(): void {
  for (const m of models.values()) m.dispose();
  models.clear();
  viewStates.clear();
  runDiagnostics.clear();
}

function featureOptions(f: EditorFeatures): monaco.editor.IEditorOptions & monaco.editor.IGlobalEditorOptions {
  const brackets = f.auto_close_brackets ? "languageDefined" : "never";
  return {
    autoClosingBrackets: brackets,
    autoClosingQuotes: brackets,
    autoClosingComments: brackets,
    autoSurround: f.auto_close_brackets ? "languageDefined" : "never",
    autoIndent: f.auto_indent ? "full" : "none",
    formatOnType: false,
    matchBrackets: f.bracket_matching ? "always" : "never",
    bracketPairColorization: { enabled: f.bracket_matching },
    guides: { bracketPairs: false, indentation: true },
    quickSuggestions: f.word_suggestions || f.snippets ? { other: true, comments: false, strings: false } : false,
    suggestOnTriggerCharacters: f.word_suggestions,
    wordBasedSuggestions: f.word_suggestions ? "currentDocument" : "off",
    snippetSuggestions: f.snippets ? "top" : "none",
    suggest: { showWords: f.word_suggestions, showSnippets: f.snippets, preview: false },
  };
}

function selectionText(editor: monaco.editor.ICodeEditor): string {
  const model = editor.getModel();
  const selections = editor.getSelections();
  if (!model || !selections) return "";
  const nonEmpty = selections.filter((s) => !s.isEmpty());
  if (nonEmpty.length > 0) {
    return nonEmpty.map((s) => model.getValueInRange(s)).join(model.getEOL());
  }
  // With an empty selection, Ctrl+C copies the whole line (as in VS Code).
  const line = selections[0]?.startLineNumber;
  return line ? model.getLineContent(line) + model.getEOL() : "";
}

export function CodeEditor(props: CodeEditorProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const editorRef = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);
  const keyRef = useRef<string | null>(null);
  const latest = useRef(props);
  latest.current = props;

  // Create the editor once.
  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;

    const editor = monaco.editor.create(container, {
      automaticLayout: true,
      fontFamily: '"JetBrains Mono", ui-monospace, "SF Mono", Menlo, Consolas, monospace',
      fontSize: latest.current.fontSize ?? 14,
      lineHeight: 1.55,
      fontLigatures: false,
      minimap: { enabled: false },
      scrollBeyondLastLine: false,
      padding: { top: 10, bottom: 10 },
      renderLineHighlight: "line",
      renderWhitespace: "selection",
      stickyScroll: { enabled: false },
      // No language intelligence beyond what the exam allows.
      hover: { enabled: "off" },
      parameterHints: { enabled: false },
      links: false,
      contextmenu: false,
      codeLens: false,
      lightbulb: { enabled: monaco.editor.ShowLightbulbIconMode.Off },
      inlineSuggest: { enabled: false },
      tabCompletion: "off",
      // Nothing from outside the exam can be dropped or pasted in.
      dropIntoEditor: { enabled: false },
      pasteAs: { enabled: false },
      mouseWheelZoom: true,
      fixedOverflowWidgets: true,
      readOnlyMessage: { value: "This file is provided with the question and can't be edited." },
      accessibilitySupport: "auto",
      ariaLabel: "Code editor",
      ...featureOptions(latest.current.features),
    });
    editorRef.current = editor;

    let internalPastePending = false;
    const unguard = guardClipboard(container, {
      onBlocked: (chars) => latest.current.onPasteBlocked(chars),
      onInternalPaste: () => {
        internalPastePending = true;
      },
      getCopyText: () => selectionText(editor),
    });

    const changeSub = editor.onDidChangeModelContent((e) => {
      const model = editor.getModel();
      if (!model) return;
      const fromPaste = internalPastePending;
      internalPastePending = false;
      const now = Date.now();
      const changes: TextChange[] = e.changes.map((c) => ({
        at: now,
        offset: c.rangeOffset,
        deleted: c.rangeLength,
        text: c.text,
        ...(fromPaste ? { source: "internal_paste" as const } : {}),
      }));
      if (!fromPaste && !e.isUndoing && !e.isRedoing && !e.isFlush) {
        const longest = e.changes.reduce((n, c) => Math.max(n, c.text.length), 0);
        if (longest >= LARGE_INSERTION_CHARS) latest.current.onLargeInsertion(longest);
      }
      latest.current.onChange(model.getValue(), changes);
    });

    const cursorSub = editor.onDidChangeCursorPosition((e) => {
      latest.current.onCursor?.(e.position.lineNumber, e.position.column);
    });

    editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter, () => latest.current.onRun?.());

    return () => {
      if (keyRef.current) viewStates.set(keyRef.current, editor.saveViewState());
      unguard();
      changeSub.dispose();
      cursorSub.dispose();
      editor.setModel(null);
      editor.dispose();
      editorRef.current = null;
      // A new editor (after a remount) must load the file again.
      keyRef.current = null;
    };
  }, []);

  // Switch to the file being shown.
  const { questionId, fileName, language, readOnly } = props;
  useEffect(() => {
    const editor = editorRef.current;
    if (!editor) return;
    const key = modelKey(questionId, fileName);
    if (keyRef.current === key) return;
    if (keyRef.current) viewStates.set(keyRef.current, editor.saveViewState());

    const model = getOrCreateModel(key, latest.current.initialContent, language);
    editor.setModel(model);
    const saved = viewStates.get(key);
    if (saved) editor.restoreViewState(saved);
    keyRef.current = key;

    const pos = editor.getPosition();
    if (pos) latest.current.onCursor?.(pos.lineNumber, pos.column);
    editor.focus();
  }, [questionId, fileName, language]);

  const { reveal } = props;
  useEffect(() => {
    const editor = editorRef.current;
    if (!editor || !reveal) return;
    const position = { lineNumber: reveal.line, column: reveal.column ?? 1 };
    editor.setPosition(position);
    editor.revealPositionInCenter(position);
    editor.focus();
  }, [reveal]);

  useEffect(() => {
    editorRef.current?.updateOptions({ readOnly, domReadOnly: readOnly });
  }, [readOnly, questionId, fileName]);

  const f = props.features;
  useEffect(() => {
    editorRef.current?.updateOptions(featureOptions(f));
    const model = editorRef.current?.getModel();
    if (model) enableSnippets(model, f.snippets);
  }, [f.auto_close_brackets, f.auto_indent, f.bracket_matching, f.word_suggestions, f.snippets, questionId, fileName]);

  useEffect(() => {
    monaco.editor.setTheme(monacoTheme(props.theme));
  }, [props.theme]);

  return <div ref={containerRef} className="dk-code-editor" />;
}
