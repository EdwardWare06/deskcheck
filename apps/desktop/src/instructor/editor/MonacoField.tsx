import { useEffect, useRef } from "react";
import { monaco, monacoTheme } from "@deskcheck/exam-ui";

/**
 * A plain Monaco editor bound to a string, for the instructor's own editing
 * (starter code, exam source). None of the exam's restrictions apply here.
 */
export function MonacoField({
  value,
  onChange,
  language,
  theme,
  height,
  label,
  readOnly,
}: {
  value: string;
  onChange(value: string): void;
  language: string;
  theme: "light" | "dark";
  /** CSS height; omit to fill the parent. */
  height?: number | string;
  label: string;
  readOnly?: boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  const editor = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);
  const latest = useRef(onChange);
  latest.current = onChange;
  // Set while applying `value` from props, so it isn't echoed back as an edit.
  const applying = useRef(false);

  useEffect(() => {
    if (!host.current) return;
    const ed = monaco.editor.create(host.current, {
      value,
      language,
      automaticLayout: true,
      fontFamily: '"JetBrains Mono", ui-monospace, "SF Mono", Menlo, Consolas, monospace',
      fontSize: 13,
      lineHeight: 1.5,
      minimap: { enabled: false },
      scrollBeyondLastLine: false,
      padding: { top: 8, bottom: 8 },
      renderLineHighlight: "line",
      stickyScroll: { enabled: false },
      tabSize: 4,
      readOnly,
      ariaLabel: label,
    });
    editor.current = ed;
    const sub = ed.onDidChangeModelContent(() => {
      if (!applying.current) latest.current(ed.getValue());
    });
    return () => {
      sub.dispose();
      ed.dispose();
      editor.current = null;
    };
    // Created once; later prop changes are applied below.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const ed = editor.current;
    if (ed && ed.getValue() !== value) {
      applying.current = true;
      ed.setValue(value);
      applying.current = false;
    }
  }, [value]);

  useEffect(() => {
    const model = editor.current?.getModel();
    if (model) monaco.editor.setModelLanguage(model, language);
  }, [language]);

  useEffect(() => {
    monaco.editor.setTheme(monacoTheme(theme));
  }, [theme]);

  useEffect(() => {
    editor.current?.updateOptions({ readOnly });
  }, [readOnly]);

  return <div ref={host} className="monaco-field" style={{ height: height ?? "100%" }} />;
}
