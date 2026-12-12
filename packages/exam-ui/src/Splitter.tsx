import { useCallback, useRef, type KeyboardEvent, type PointerEvent } from "react";
import { cx } from "@deskcheck/ui";

/**
 * A drag handle between two panes. `value` is the size of the first pane as a
 * fraction of the container (0..1). Keyboard: arrow keys move it by 2%.
 */
export function Splitter({
  direction,
  value,
  onChange,
  min = 0.15,
  max = 0.85,
  label,
}: {
  direction: "horizontal" | "vertical";
  value: number;
  onChange(value: number): void;
  min?: number;
  max?: number;
  label: string;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const clamp = useCallback((v: number) => Math.min(max, Math.max(min, v)), [min, max]);

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    const handle = ref.current;
    const container = handle?.parentElement;
    if (!handle || !container) return;
    e.preventDefault();
    handle.setPointerCapture(e.pointerId);
    const rect = container.getBoundingClientRect();
    const move = (ev: globalThis.PointerEvent) => {
      const v =
        direction === "horizontal" ? (ev.clientX - rect.left) / rect.width : (ev.clientY - rect.top) / rect.height;
      onChange(clamp(v));
    };
    const up = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      handle.removeEventListener("pointercancel", up);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
    handle.addEventListener("pointercancel", up);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const back = direction === "horizontal" ? "ArrowLeft" : "ArrowUp";
    const fwd = direction === "horizontal" ? "ArrowRight" : "ArrowDown";
    if (e.key === back) onChange(clamp(value - 0.02));
    else if (e.key === fwd) onChange(clamp(value + 0.02));
    else return;
    e.preventDefault();
  };

  return (
    <div
      ref={ref}
      className={cx("dk-splitter", `dk-splitter--${direction}`)}
      role="separator"
      aria-orientation={direction === "horizontal" ? "vertical" : "horizontal"}
      aria-label={label}
      aria-valuenow={Math.round(value * 100)}
      aria-valuemin={Math.round(min * 100)}
      aria-valuemax={Math.round(max * 100)}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onKeyDown={onKeyDown}
    />
  );
}
