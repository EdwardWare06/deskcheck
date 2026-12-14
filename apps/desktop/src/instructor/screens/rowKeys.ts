import type { RefObject } from "react";
import { useKeybinds } from "../../settings/keys";

/**
 * Once a student is selected in a table, the previous/next-student keys move
 * the selection through the rows as they're shown (sorted, filtered). Rows
 * mark themselves with `data-row-key`.
 */
export function useRowStepping(
  scope: RefObject<HTMLElement | null>,
  selected: string | null,
  onSelect: (key: string) => void,
) {
  const step = (d: 1 | -1) => {
    const rows = [...(scope.current?.querySelectorAll<HTMLElement>("[data-row-key]") ?? [])];
    if (rows.length === 0) return;
    const i = rows.findIndex((r) => r.dataset.rowKey === selected);
    const next = rows[i < 0 ? 0 : Math.min(rows.length - 1, Math.max(0, i + d))]!;
    onSelect(next.dataset.rowKey!);
    next.scrollIntoView({ block: "nearest" });
  };
  useKeybinds({ prevStudent: () => step(-1), nextStudent: () => step(1) }, { scope, enabled: selected !== null });
}
