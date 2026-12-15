import { useRef } from "react";
import { Icon, cx, formatCountdown } from "@deskcheck/ui";
import { useCountdown, type LiveStatus } from "../workspace";

export type TabInfo = {
  key: string;
  kind: "live" | "exam" | "preview" | "session" | "grade";
  title: string;
  subtitle?: string;
  state?: "saving" | "problems";
  live?: LiveStatus | null;
};

const ICON: Record<TabInfo["kind"], string> = {
  live: "broadcast",
  exam: "file-code",
  preview: "eye",
  session: "graph",
  grade: "checklist",
};

export function TabBar({
  tabs,
  active,
  onSelect,
  onClose,
}: {
  tabs: TabInfo[];
  active: string | null;
  onSelect(key: string): void;
  onClose(key: string): void;
}) {
  const list = useRef<HTMLDivElement>(null);
  return (
    <div
      className="tabbar"
      role="tablist"
      aria-label="Open items"
      ref={list}
      onWheel={(e) => {
        if (list.current && e.deltaY !== 0) list.current.scrollLeft += e.deltaY;
      }}
    >
      {tabs.map((t) => (
        <div
          key={t.key}
          className={cx("tab", t.key === active && "tab--on", t.kind === "live" && "tab--live")}
          role="tab"
          aria-selected={t.key === active}
          tabIndex={0}
          title={t.subtitle ? `${t.title} (${t.subtitle})` : t.title}
          onClick={() => onSelect(t.key)}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") onSelect(t.key);
          }}
          onAuxClick={(e) => {
            if (e.button === 1) onClose(t.key);
          }}
        >
          {t.kind === "live" ? (
            <span className={t.live?.phase === "ended" ? "live-dot live-dot--ended" : "live-dot"} aria-hidden />
          ) : (
            <Icon name={ICON[t.kind]} className="tab__icon" />
          )}
          <span className="tab__title">{t.title}</span>
          {t.subtitle && <span className="tab__subtitle">{t.subtitle}</span>}
          {t.kind === "live" && t.live && <LiveTabMeta live={t.live} />}
          {t.kind === "live" ? (
            <Icon name="pinned" className="tab__pin" label="Pinned while hosting" />
          ) : (
            <span className="tab__end">
              {t.state === "saving" && <span className="tab__dot" aria-label="Saving" />}
              {t.state === "problems" && <Icon name="error" className="tab__problem" label="Has problems" />}
              <button
                type="button"
                className="tab__close"
                aria-label={`Close ${t.title}`}
                onClick={(e) => {
                  e.stopPropagation();
                  onClose(t.key);
                }}
              >
                <Icon name="close" />
              </button>
            </span>
          )}
        </div>
      ))}
    </div>
  );
}

function LiveTabMeta({ live }: { live: LiveStatus }) {
  const clock = useCountdown(live.remainingMs, live.reportedAt, live.phase === "running");
  return (
    <span className="tab__live-meta">
      {live.phase === "lobby"
        ? `${live.students} waiting`
        : live.phase === "ended"
          ? "Ended"
          : clock !== undefined
            ? formatCountdown(clock)
            : null}
      {live.attention > 0 && <span className="tab__badge">{live.attention}</span>}
    </span>
  );
}
