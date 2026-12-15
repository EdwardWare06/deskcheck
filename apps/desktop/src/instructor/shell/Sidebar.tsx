import { Icon, cx } from "@deskcheck/ui";
import { UpdatePrompt } from "../../updates/UpdatePrompt";
import { useUpdates } from "../../updates/updater";
import { prefs, usePrefs } from "../../settings/prefs";
import { useChord } from "../../settings/keys";
import { examsResource, sessionsResource, useResource } from "../data";
import { useWorkspace, type Page } from "../workspace";

const NAV: ReadonlyArray<{ page: Page; label: string; icon: string }> = [
  { page: "home", label: "Home", icon: "home" },
  { page: "exams", label: "Exams", icon: "file-code" },
  { page: "sessions", label: "Sessions", icon: "history" },
];

export function Sidebar({ page, onSwitchRole }: { page: Page | null; onSwitchRole(): void }) {
  const w = useWorkspace();
  const exams = useResource(examsResource);
  const sessions = useResource(sessionsResource);
  const { sidebarCollapsed: collapsed } = usePrefs();
  const updates = useUpdates();
  const newKey = useChord("newExam");
  const settingsKey = useChord("settings");
  const sidebarKey = useChord("sidebar");
  const counts: Partial<Record<Page, number>> = {
    exams: exams.data?.length,
    sessions: sessions.data?.length,
  };
  const updateWaiting = updates.state.kind === "available" || updates.state.kind === "ready";
  /** A tooltip with the shortcut, e.g. "Settings (⌘,)". */
  const tip = (label: string, key?: string) => (key ? `${label} (${key})` : label);

  return (
    <nav className={cx("sidebar", collapsed && "sidebar--collapsed")} aria-label="Instructor">
      <div className="sidebar__brand">
        <img src="/icon.svg" alt="" width={22} height={22} />
        <span className="sidebar__name dk-display">Deskcheck</span>
      </div>

      <button
        type="button"
        className="sidebar__new"
        onClick={w.newExam}
        title={tip("New exam", newKey)}
        aria-label="New exam"
      >
        <Icon name="add" />
        <span className="sidebar__label">New exam</span>
      </button>

      <ul className="sidebar__nav">
        {NAV.map((n) => (
          <li key={n.page}>
            <button
              type="button"
              className={cx("sidebar__item", page === n.page && "sidebar__item--on")}
              aria-current={page === n.page ? "page" : undefined}
              title={collapsed ? n.label : undefined}
              onClick={() => w.go(n.page)}
            >
              <Icon name={n.icon} />
              <span className="sidebar__label">{n.label}</span>
              {counts[n.page] !== undefined && counts[n.page]! > 0 && (
                <span className="sidebar__count">{counts[n.page]}</span>
              )}
            </button>
          </li>
        ))}
      </ul>

      {w.live && (
        <button
          type="button"
          className="sidebar__live"
          onClick={w.openLive}
          title={collapsed ? `${w.live.phase === "ended" ? "Ended" : "Live now"}: ${w.live.title}` : undefined}
        >
          <span className={w.live.phase === "ended" ? "live-dot live-dot--ended" : "live-dot"} aria-hidden />
          <span className="sidebar__live-text sidebar__label">
            <span className="dk-kicker">{w.live.phase === "ended" ? "Ended · close to finish" : "Live now"}</span>
            <span className="sidebar__live-title">{w.live.title}</span>
          </span>
          {w.live.attention > 0 && <span className="sidebar__badge">{w.live.attention}</span>}
        </button>
      )}

      <div className="sidebar__spacer" />

      {!collapsed && <UpdatePrompt placement="inline" />}
      <div className="sidebar__foot">
        <button
          type="button"
          className={cx("sidebar__item", page === "settings" && "sidebar__item--on")}
          aria-current={page === "settings" ? "page" : undefined}
          title={tip("Settings", settingsKey)}
          onClick={() => w.go("settings")}
        >
          <Icon name="settings-gear" />
          <span className="sidebar__label">Settings</span>
          {collapsed && updateWaiting && <span className="sidebar__dot" aria-label="An update is available" />}
        </button>
        <button
          type="button"
          className="sidebar__item"
          title={collapsed ? "Switch to student mode" : undefined}
          onClick={onSwitchRole}
        >
          <Icon name="arrow-swap" />
          <span className="sidebar__label">Switch to student</span>
        </button>
        <button
          type="button"
          className="sidebar__item"
          title={tip(collapsed ? "Expand the sidebar" : "Collapse the sidebar", sidebarKey)}
          aria-expanded={!collapsed}
          onClick={() => prefs.set({ sidebarCollapsed: !collapsed })}
        >
          <Icon name={collapsed ? "layout-sidebar-left-off" : "layout-sidebar-left"} />
          <span className="sidebar__label">Collapse</span>
        </button>
      </div>
    </nav>
  );
}
