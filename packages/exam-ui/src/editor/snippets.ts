/**
 * Small, conventional snippets (loops, conditionals, a main function). They
 * only appear when the exam turns snippets on: Monaco providers are global per
 * language, so we track which models are allowed to see them.
 */
import { monaco } from "./monaco";

type Snippet = { label: string; detail: string; body: string };

const C_LIKE: Snippet[] = [
  { label: "for", detail: "for loop", body: "for (int ${1:i} = 0; ${1:i} < ${2:n}; ${1:i}++) {\n\t$0\n}" },
  { label: "while", detail: "while loop", body: "while (${1:condition}) {\n\t$0\n}" },
  { label: "if", detail: "if statement", body: "if (${1:condition}) {\n\t$0\n}" },
  { label: "ifelse", detail: "if / else", body: "if (${1:condition}) {\n\t$2\n} else {\n\t$0\n}" },
];

const SNIPPETS: Record<string, Snippet[]> = {
  c: [...C_LIKE, { label: "main", detail: "main function", body: "int main(void) {\n\t$0\n\treturn 0;\n}" }],
  cpp: [
    ...C_LIKE,
    { label: "main", detail: "main function", body: "int main() {\n\t$0\n\treturn 0;\n}" },
    { label: "forr", detail: "range-based for", body: "for (const auto& ${1:x} : ${2:items}) {\n\t$0\n}" },
  ],
  java: [
    ...C_LIKE,
    { label: "main", detail: "main method", body: "public static void main(String[] args) {\n\t$0\n}" },
    { label: "foreach", detail: "enhanced for", body: "for (${1:int} ${2:x} : ${3:items}) {\n\t$0\n}" },
  ],
  csharp: [
    ...C_LIKE,
    { label: "foreach", detail: "foreach loop", body: "foreach (var ${1:x} in ${2:items})\n{\n\t$0\n}" },
  ],
  python: [
    { label: "for", detail: "for loop", body: "for ${1:i} in range(${2:n}):\n\t$0" },
    { label: "while", detail: "while loop", body: "while ${1:condition}:\n\t$0" },
    { label: "if", detail: "if statement", body: "if ${1:condition}:\n\t$0" },
    { label: "def", detail: "function", body: "def ${1:name}(${2}):\n\t$0" },
    { label: "main", detail: "main guard", body: 'if __name__ == "__main__":\n\t${0:main()}' },
  ],
  rust: [
    { label: "for", detail: "for loop", body: "for ${1:i} in ${2:0..n} {\n\t$0\n}" },
    { label: "while", detail: "while loop", body: "while ${1:condition} {\n\t$0\n}" },
    { label: "if", detail: "if expression", body: "if ${1:condition} {\n\t$0\n}" },
    { label: "fn", detail: "function", body: "fn ${1:name}(${2}) {\n\t$0\n}" },
  ],
  go: [
    { label: "for", detail: "for loop", body: "for ${1:i} := 0; ${1:i} < ${2:n}; ${1:i}++ {\n\t$0\n}" },
    { label: "if", detail: "if statement", body: "if ${1:condition} {\n\t$0\n}" },
    { label: "func", detail: "function", body: "func ${1:name}(${2}) {\n\t$0\n}" },
  ],
  kotlin: [
    { label: "for", detail: "for loop", body: "for (${1:i} in ${2:0 until n}) {\n\t$0\n}" },
    { label: "if", detail: "if expression", body: "if (${1:condition}) {\n\t$0\n}" },
    { label: "fun", detail: "function", body: "fun ${1:name}(${2}) {\n\t$0\n}" },
  ],
  javascript: [
    ...C_LIKE.map((s) => (s.label === "for" ? { ...s, body: s.body.replace("int ", "let ") } : s)),
    { label: "function", detail: "function", body: "function ${1:name}(${2}) {\n\t$0\n}" },
  ],
  typescript: [
    ...C_LIKE.map((s) => (s.label === "for" ? { ...s, body: s.body.replace("int ", "let ") } : s)),
    { label: "function", detail: "function", body: "function ${1:name}(${2}): ${3:void} {\n\t$0\n}" },
  ],
};

const enabledModels = new WeakSet<monaco.editor.ITextModel>();
let registered = false;

function registerProviders(): void {
  if (registered) return;
  registered = true;
  for (const [language, snippets] of Object.entries(SNIPPETS)) {
    monaco.languages.registerCompletionItemProvider(language, {
      provideCompletionItems(model, position) {
        if (!enabledModels.has(model)) return { suggestions: [] };
        const word = model.getWordUntilPosition(position);
        const range = new monaco.Range(position.lineNumber, word.startColumn, position.lineNumber, word.endColumn);
        return {
          suggestions: snippets.map((s) => ({
            label: s.label,
            detail: s.detail,
            kind: monaco.languages.CompletionItemKind.Snippet,
            insertText: s.body,
            insertTextRules: monaco.languages.CompletionItemInsertTextRule.InsertAsSnippet,
            range,
          })),
        };
      },
    });
  }
}

export function enableSnippets(model: monaco.editor.ITextModel, enabled: boolean): void {
  if (enabled) {
    registerProviders();
    enabledModels.add(model);
  } else {
    enabledModels.delete(model);
  }
}
