import { useEffect, useMemo, useRef } from "react";
import { marked } from "marked";
import DOMPurify from "dompurify";
import { cx } from "@deskcheck/ui";
import { languageForFence, monaco, useColorizeVersion } from "./editor/monaco";

/**
 * Prompts are written by the instructor, but they are still sanitized against
 * an explicit allow-list. Links and images are dropped: inside a locked-down
 * window, a link would navigate away from the exam and an image could load
 * from the network.
 */
const ALLOWED_TAGS = [
  "p",
  "br",
  "hr",
  "strong",
  "em",
  "del",
  "code",
  "pre",
  "kbd",
  "sub",
  "sup",
  "span",
  "ul",
  "ol",
  "li",
  "blockquote",
  "h1",
  "h2",
  "h3",
  "h4",
  "table",
  "thead",
  "tbody",
  "tr",
  "th",
  "td",
];

export function renderMarkdown(source: string): string {
  const raw = marked.parse(source, { async: false, gfm: true, breaks: false });
  return DOMPurify.sanitize(raw, {
    ALLOWED_TAGS,
    ALLOWED_ATTR: ["class"],
    KEEP_CONTENT: true,
  });
}

export function Markdown({ source, className }: { source: string; className?: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const html = useMemo(() => renderMarkdown(source), [source]);
  const themeVersion = useColorizeVersion();

  // Syntax-highlight fenced code blocks with the same tokenizers as the editor.
  useEffect(() => {
    const root = ref.current;
    if (!root) return;
    let cancelled = false;
    for (const code of root.querySelectorAll<HTMLElement>("pre > code")) {
      const fence = [...code.classList].find((c) => c.startsWith("language-"))?.slice("language-".length);
      const language = fence ? languageForFence(fence) : null;
      if (!language) continue;
      const text = code.textContent ?? "";
      monaco.editor.colorize(text.replace(/\n$/, ""), language, { tabSize: 4 }).then((colored) => {
        if (!cancelled) code.innerHTML = colored;
      });
    }
    return () => {
      cancelled = true;
    };
  }, [html, themeVersion]);

  return <div ref={ref} className={cx("dk-prose", className)} dangerouslySetInnerHTML={{ __html: html }} />;
}
