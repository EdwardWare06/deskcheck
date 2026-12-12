/**
 * Monaco, assembled from parts.
 *
 * `editor.api` is the bare editor. We add the editing features a student is
 * allowed and the syntax tokenizers for supported languages, and nothing else:
 * no TypeScript/JSON language services (which would provide IntelliSense and
 * error checking), no command palette, no hover, no go-to-definition.
 */
import { useSyncExternalStore } from "react";
import * as monaco from "monaco-editor/editor/editor.api";

// Editing features
import "monaco-editor/features/bracketMatching/register";
import "monaco-editor/features/caretOperations/register";
import "monaco-editor/features/clipboard/register";
import "monaco-editor/features/comment/register";
import "monaco-editor/features/cursorUndo/register";
import "monaco-editor/features/find/register";
import "monaco-editor/features/folding/register";
import "monaco-editor/features/fontZoom/register";
import "monaco-editor/features/indentation/register";
import "monaco-editor/features/linesOperations/register";
import "monaco-editor/features/multicursor/register";
import "monaco-editor/features/smartSelect/register";
import "monaco-editor/features/snippet/register";
import "monaco-editor/features/suggest/register";
import "monaco-editor/features/wordHighlighter/register";
import "monaco-editor/features/wordOperations/register";

// Syntax highlighting only (Monarch tokenizers)
import "monaco-editor/languages/definitions/cpp/register";
import "monaco-editor/languages/definitions/csharp/register";
import "monaco-editor/languages/definitions/go/register";
import "monaco-editor/languages/definitions/java/register";
import "monaco-editor/languages/definitions/javascript/register";
import "monaco-editor/languages/definitions/kotlin/register";
import "monaco-editor/languages/definitions/python/register";
import "monaco-editor/languages/definitions/rust/register";
import "monaco-editor/languages/definitions/typescript/register";
// For the instructor's editor: exam files (TOML, close enough to ini) and prompts.
import "monaco-editor/languages/definitions/ini/register";
import "monaco-editor/languages/definitions/markdown/register";

import EditorWorker from "monaco-editor/editor/editor.worker?worker";

declare global {
  interface Window {
    MonacoEnvironment?: monaco.Environment;
  }
}

window.MonacoEnvironment = {
  getWorker: () => new EditorWorker(),
};

// Themes that sit on the app's own surface colors (see @deskcheck/ui tokens).
monaco.editor.defineTheme("deskcheck-light", {
  base: "vs",
  inherit: true,
  // Muted versions of the stock colors (pure #0000ff keywords are harsh on the
  // soft light surface).
  rules: [
    { token: "keyword", foreground: "2f5c99" },
    { token: "type", foreground: "2a7282" },
    { token: "type.identifier", foreground: "2a7282" },
    { token: "string", foreground: "9a4a2e" },
    { token: "number", foreground: "2b7558" },
    { token: "comment", foreground: "6b7a6b", fontStyle: "italic" },
    { token: "annotation", foreground: "7a6230" },
    { token: "delimiter", foreground: "4a4f57" },
    { token: "operator", foreground: "4a4f57" },
  ],
  colors: {
    "editor.background": "#f8f9fa",
    "editor.foreground": "#272b31",
    "editor.lineHighlightBackground": "#eef0f3",
    "editor.lineHighlightBorder": "#00000000",
    "editor.selectionBackground": "#d3dfee",
    "editorLineNumber.foreground": "#a3a8b0",
    "editorLineNumber.activeForeground": "#3d4148",
    "editorIndentGuide.background1": "#e3e5e9",
    "editorGutter.background": "#f8f9fa",
    "editorWidget.background": "#f2f3f5",
    "editorWidget.border": "#c4c9d0",
  },
});

monaco.editor.defineTheme("deskcheck-dark", {
  base: "vs-dark",
  inherit: true,
  rules: [],
  colors: {
    "editor.background": "#1f1f1f",
    "editor.lineHighlightBackground": "#262626",
    "editor.lineHighlightBorder": "#00000000",
    "editorLineNumber.foreground": "#6e6e6e",
    "editorLineNumber.activeForeground": "#cccccc",
    "editorIndentGuide.background1": "#2e2e2e",
    "editorGutter.background": "#1f1f1f",
    "editorWidget.background": "#252526",
    "editorWidget.border": "#3c3c3c",
  },
});

export function monacoTheme(theme: "light" | "dark"): string {
  return theme === "dark" ? "deskcheck-dark" : "deskcheck-light";
}

// Match the app now and whenever its theme changes (see the appearance store in
// @deskcheck/ui). Setting it up front matters for colorize(), which uses the
// current theme even when no editor is open.
const followAppTheme = () =>
  monaco.editor.setTheme(monacoTheme(document.documentElement.dataset.theme === "dark" ? "dark" : "light"));
followAppTheme();
window.addEventListener("dk-appearance", followAppTheme);

/**
 * Bumps whenever the editor theme changes. HTML from `colorize()` refers to the
 * theme's color table at the time, so anything colorized must be redone.
 */
let themeVersion = 0;
const themeListeners = new Set<() => void>();
window.addEventListener("dk-appearance", () => {
  themeVersion++;
  themeListeners.forEach((l) => l());
});

export function useColorizeVersion(): number {
  return useSyncExternalStore(
    (l) => {
      themeListeners.add(l);
      return () => themeListeners.delete(l);
    },
    () => themeVersion,
  );
}

/** Fence names people write in Markdown, mapped to Monaco language ids. */
const FENCE_ALIASES: Record<string, string> = {
  c: "c",
  h: "c",
  cpp: "cpp",
  "c++": "cpp",
  cc: "cpp",
  hpp: "cpp",
  cs: "csharp",
  csharp: "csharp",
  "c#": "csharp",
  java: "java",
  py: "python",
  python: "python",
  python3: "python",
  rs: "rust",
  rust: "rust",
  go: "go",
  golang: "go",
  js: "javascript",
  javascript: "javascript",
  ts: "typescript",
  typescript: "typescript",
  kt: "kotlin",
  kotlin: "kotlin",
};

export function languageForFence(fence: string): string | null {
  return FENCE_ALIASES[fence.toLowerCase()] ?? null;
}

export { monaco };
