import { useState } from "react";
import { Button, Icon, Segmented, cx, useTheme, type ThemePreference } from "@deskcheck/ui";
import { UpdatePrompt } from "../../updates/UpdatePrompt";
import { checkForUpdates, useUpdates } from "../../updates/updater";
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
  const [appearanceOpen, setAppearanceOpen] = useState(false);
  const counts: Partial<Record<Page, number>> = {
    exams: exams.data?.length,
    sessions: sessions.data?.length,
  };

  return (
    <nav className="sidebar" aria-label="Instructor">
      <div className="sidebar__brand">
        <img src="/icon.svg" alt="" width={22} height={22} />
        <span className="sidebar__name dk-display">Deskcheck</span>
      </div>

      <button type="button" className="sidebar__new" onClick={w.newExam} title="New exam (Ctrl+N)">
        <Icon name="add" />
        New exam
      </button>

      <ul className="sidebar__nav">
        {NAV.map((n) => (
          <li key={n.page}>
            <button
              type="button"
              className={cx("sidebar__item", page === n.page && "sidebar__item--on")}
              aria-current={page === n.page ? "page" : undefined}
              onClick={() => w.go(n.page)}
            >
              <Icon name={n.icon} />
              <span>{n.label}</span>
              {counts[n.page] !== undefined && counts[n.page]! > 0 && (
                <span className="sidebar__count">{counts[n.page]}</span>
              )}
            </button>
          </li>
        ))}
      </ul>

      {w.live && (
        <button type="button" className="sidebar__live" onClick={w.openLive}>
          <span className="live-dot" aria-hidden />
          <span className="sidebar__live-text">
            <span className="dk-kicker">Live now</span>
            <span className="sidebar__live-title">{w.live.title}</span>
          </span>
          {w.live.attention > 0 && <span className="sidebar__badge">{w.live.attention}</span>}
        </button>
      )}

      <div className="sidebar__spacer" />

      <UpdatePrompt placement="inline" />
      {appearanceOpen && <AppearancePanel />}
      <div className="sidebar__foot">
        <button
          type="button"
          className={cx("sidebar__item", appearanceOpen && "sidebar__item--on")}
          aria-expanded={appearanceOpen}
          onClick={() => setAppearanceOpen(!appearanceOpen)}
        >
          <Icon name="paintcan" />
          <span>Appearance</span>
        </button>
        <button type="button" className="sidebar__item" onClick={onSwitchRole}>
          <Icon name="arrow-swap" />
          <span>Switch to student</span>
        </button>
      </div>
    </nav>
  );
}

export function AppearancePanel() {
  const [theme, setTheme] = useTheme();
  const updates = useUpdates();
  const checking = updates.state.kind === "checking" || updates.state.kind === "downloading";
  return (
    <div className="appearance">
      <span className="dk-kicker">Theme</span>
      <Segmented<ThemePreference>
        label="Theme"
        value={theme}
        onChange={setTheme}
        options={[
          { value: "system", label: "Auto" },
          { value: "light", label: "Light" },
          { value: "dark", label: "Dark" },
        ]}
      />
      <span className="dk-kicker">Updates</span>
      <Button
        size="sm"
        icon="sync"
        disabled={updates.busy || checking}
        title={updates.busy ? "Not available while an exam is live or a preview is open" : undefined}
        onClick={() => void checkForUpdates(true)}
      >
        Check for updates
      </Button>
    </div>
  );
}
