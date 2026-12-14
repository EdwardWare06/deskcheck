import { useEffect, useRef, useState, type ReactNode } from "react";
import type { AppInfo } from "@deskcheck/protocol";
import { Button, Checkbox, Icon, Segmented, cx, useTheme, type ThemePreference } from "@deskcheck/ui";
import { api as studentApi } from "../../student/tauri";
import { checkForUpdates, useUpdates } from "../../updates/updater";
import { DEFAULT_PREFS, ZOOM_STEPS, prefs, usePrefs, zoomLabel, zoomStep } from "../../settings/prefs";
import {
  COMMANDS,
  chordFor,
  chordOf,
  conflicts,
  formatChord,
  normalizeChord,
  type CommandId,
} from "../../settings/keys";
import { CanvasSettings } from "../canvas/CanvasSettings";
import { AccommodationsEditor } from "./AccommodationsEditor";
import "./settings.css";

const SECTIONS = [
  { id: "appearance", label: "Appearance and text", icon: "paintcan" },
  { id: "grading", label: "Grading", icon: "checklist" },
  { id: "keys", label: "Keyboard shortcuts", icon: "keyboard" },
  { id: "canvas", label: "Canvas", icon: "plug" },
  { id: "accommodations", label: "Extra time", icon: "watch" },
  { id: "about", label: "Updates", icon: "sync" },
] as const;

export function SettingsPage() {
  const [active, setActive] = useState<string>("appearance");
  const scroller = useRef<HTMLDivElement>(null);

  // Highlight the section being read.
  useEffect(() => {
    const root = scroller.current?.closest(".ishell__page") ?? null;
    const observer = new IntersectionObserver(
      (entries) => {
        const top = entries
          .filter((e) => e.isIntersecting)
          .sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top)[0];
        if (top) setActive(top.target.id.replace("settings-", ""));
      },
      { root, rootMargin: "0px 0px -60% 0px" },
    );
    scroller.current?.querySelectorAll("section[id]").forEach((s) => observer.observe(s));
    return () => observer.disconnect();
  }, []);

  return (
    <div className="settings" ref={scroller}>
      <nav className="settings__nav" aria-label="Settings sections">
        <h1 className="dk-page-title">Settings</h1>
        {SECTIONS.map((s) => (
          <button
            key={s.id}
            type="button"
            className={cx("sidebar__item", active === s.id && "sidebar__item--on")}
            onClick={() => document.getElementById(`settings-${s.id}`)?.scrollIntoView({ behavior: "smooth" })}
          >
            <Icon name={s.icon} />
            <span>{s.label}</span>
          </button>
        ))}
      </nav>
      <div className="settings__body">
        <Section id="appearance" title="Appearance and text">
          <Appearance />
        </Section>
        <Section id="grading" title="Grading">
          <GradingPrefs />
        </Section>
        <Section
          id="keys"
          title="Keyboard shortcuts"
          lede="Click a shortcut and press the keys you want instead. Backspace removes it; Escape cancels."
        >
          <Keybinds />
        </Section>
        <Section
          id="canvas"
          title="Canvas"
          lede="Connect your Canvas account to bring in class rosters and send exam grades straight to the gradebook."
        >
          <CanvasSettings />
        </Section>
        <Section
          id="accommodations"
          title="Extra time"
          lede="Students listed here get their extra time automatically when they join any exam you host. Only you see this list."
        >
          <AccommodationsEditor />
        </Section>
        <Section id="about" title="Updates">
          <About />
        </Section>
      </div>
    </div>
  );
}

function Section({ id, title, lede, children }: { id: string; title: string; lede?: string; children: ReactNode }) {
  return (
    <section id={`settings-${id}`} className="settings__section" aria-labelledby={`settings-${id}-title`}>
      <h2 id={`settings-${id}-title`} className="section-title">
        {title}
      </h2>
      {lede && <p className="muted settings__lede">{lede}</p>}
      <div className="dk-card settings__card">{children}</div>
    </section>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="settings__row">
      <div>
        <div className="settings__label">{label}</div>
        {hint && <div className="muted small">{hint}</div>}
      </div>
      <div className="settings__control">{children}</div>
    </div>
  );
}

function Appearance() {
  const [theme, setTheme] = useTheme();
  const p = usePrefs();
  return (
    <>
      <Row label="Theme">
        <Segmented<ThemePreference>
          label="Theme"
          value={theme}
          onChange={setTheme}
          options={[
            { value: "system", label: "Match system" },
            { value: "light", label: "Light" },
            { value: "dark", label: "Dark" },
          ]}
        />
      </Row>
      <Row
        label="Text size"
        hint={`Makes everything bigger or smaller, code included. ${formatChord(chordFor("zoomIn"))} and ${formatChord(chordFor("zoomOut"))} work anywhere, during exams too.`}
      >
        <div className="settings__zoom">
          <Button
            size="sm"
            iconOnly
            icon="zoom-out"
            aria-label="Smaller text"
            disabled={p.zoom <= ZOOM_STEPS[0]}
            onClick={() => prefs.set({ zoom: zoomStep(p.zoom, -1) })}
          />
          <span className="settings__zoom-value mono" aria-live="polite">
            {zoomLabel(p.zoom)}
          </span>
          <Button
            size="sm"
            iconOnly
            icon="zoom-in"
            aria-label="Bigger text"
            disabled={p.zoom >= ZOOM_STEPS[ZOOM_STEPS.length - 1]!}
            onClick={() => prefs.set({ zoom: zoomStep(p.zoom, 1) })}
          />
          <Button size="sm" variant="ghost" disabled={p.zoom === 1} onClick={() => prefs.set({ zoom: 1 })}>
            Reset
          </Button>
        </div>
      </Row>
      <div className="settings__checks">
        <Checkbox
          label="Higher contrast"
          hint="Darker text and borders, and thicker focus outlines."
          checked={p.highContrast}
          onChange={(highContrast) => prefs.set({ highContrast })}
        />
        <Checkbox
          label="Reduce motion"
          hint="Turns off animations and transitions."
          checked={p.reduceMotion}
          onChange={(reduceMotion) => prefs.set({ reduceMotion })}
        />
      </div>
    </>
  );
}

function GradingPrefs() {
  const p = usePrefs();
  return (
    <div className="settings__checks">
      <Checkbox
        label="Hide names while grading"
        hint="Students appear as “Student 1”, “Student 2”… so you grade the answer, not the person. Results and exports still use names."
        checked={p.hideNames}
        onChange={(hideNames) => prefs.set({ hideNames })}
      />
      <Checkbox
        label="Group identical answers"
        hint="Open each question with matching answers grouped, so you can grade them together. You can switch back to one student at a time on any question."
        checked={p.groupAnswers}
        onChange={(groupAnswers) => prefs.set({ groupAnswers })}
      />
    </div>
  );
}

function Keybinds() {
  const p = usePrefs();
  const clash = conflicts(p.keybinds);
  const groups = [...new Set(COMMANDS.map((c) => c.group))];
  const changed = Object.keys(p.keybinds).length > 0;

  const setChord = (id: CommandId, chord: string) => {
    const def = COMMANDS.find((c) => c.id === id)!;
    const next = { ...p.keybinds };
    if (normalizeChord(chord) === normalizeChord(def.default)) delete next[id];
    else next[id] = chord;
    prefs.set({ keybinds: next });
  };

  return (
    <div className="keys">
      {groups.map((g) => (
        <div key={g} className="keys__group">
          <div className="dk-kicker">{g}</div>
          <table className="keys__table">
            <tbody>
              {COMMANDS.filter((c) => c.group === g).map((c) => {
                const chord = chordFor(c.id, p.keybinds);
                const others = (clash.get(chord) ?? []).filter((x) => x !== c.id);
                return (
                  <tr key={c.id}>
                    <td>
                      {c.label}
                      {others.length > 0 && (
                        <div className="keys__clash small">
                          <Icon name="warning" /> Also used for{" "}
                          {others.map((o) => COMMANDS.find((x) => x.id === o)!.label.toLowerCase()).join(", ")}
                        </div>
                      )}
                    </td>
                    <td className="keys__chord">
                      <KeyCapture chord={chord} onChange={(ch) => setChord(c.id, ch)} />
                    </td>
                    <td className="keys__reset">
                      {c.id in p.keybinds && (
                        <Button
                          size="sm"
                          variant="ghost"
                          iconOnly
                          icon="discard"
                          aria-label={`Reset ${c.label.toLowerCase()} to ${formatChord(c.default) || "none"}`}
                          title={`Back to ${formatChord(c.default) || "none"}`}
                          onClick={() => setChord(c.id, c.default)}
                        />
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      ))}
      <div className="keys__foot">
        <span className="muted small">
          Arrow-key shortcuts for students work while you're grading or looking at a session, unless you're typing a
          comment.
        </span>
        <Button size="sm" disabled={!changed} onClick={() => prefs.set({ keybinds: DEFAULT_PREFS.keybinds })}>
          Reset all
        </Button>
      </div>
    </div>
  );
}

function KeyCapture({ chord, onChange }: { chord: string; onChange(chord: string): void }) {
  const [recording, setRecording] = useState(false);
  return (
    <button
      type="button"
      className={cx("keys__capture", recording && "keys__capture--on")}
      data-recording={recording || undefined}
      aria-label={recording ? "Press the new shortcut" : `Shortcut: ${formatChord(chord) || "none"}. Click to change.`}
      onClick={() => setRecording(true)}
      onBlur={() => setRecording(false)}
      onKeyDown={(e) => {
        if (!recording) return;
        e.preventDefault();
        e.stopPropagation();
        if (e.key === "Escape") return setRecording(false);
        if (e.key === "Backspace" || e.key === "Delete") {
          onChange("");
          return setRecording(false);
        }
        const next = chordOf(e.nativeEvent);
        if (!next) return; // a modifier on its own: keep waiting
        onChange(next);
        setRecording(false);
      }}
    >
      {recording ? (
        "Press keys…"
      ) : chord ? (
        <kbd className="dk-kbd">{formatChord(chord)}</kbd>
      ) : (
        <span className="muted">None</span>
      )}
    </button>
  );
}

function About() {
  const updates = useUpdates();
  const [info, setInfo] = useState<AppInfo | null>(null);
  useEffect(() => {
    studentApi.appInfo().then(setInfo, () => {});
  }, []);
  const checking = updates.state.kind === "checking" || updates.state.kind === "downloading";
  const status =
    updates.state.kind === "up-to-date"
      ? "You have the newest version."
      : updates.state.kind === "available" || updates.state.kind === "ready"
        ? `Version ${updates.state.version} is available.`
        : updates.state.kind === "failed"
          ? updates.state.message
          : "Deskcheck checks once each time it opens, never during an exam.";
  return (
    <Row label={info ? `Deskcheck ${info.version}` : "Deskcheck"} hint={status}>
      <Button
        size="sm"
        icon="sync"
        disabled={updates.busy || checking}
        title={updates.busy ? "Not available while an exam is live or a preview is open" : undefined}
        onClick={() => void checkForUpdates(true)}
      >
        Check for updates
      </Button>
    </Row>
  );
}
