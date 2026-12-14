import { useCallback, useEffect, useState } from "react";
import type { AppInfo, PracticeResults, ResumeInfo } from "@deskcheck/protocol";
import { ExamShell, disposeExamModels } from "@deskcheck/exam-ui";
import { MenuButton, Tag, useTheme, type ThemePreference } from "@deskcheck/ui";
import { PracticeController } from "./controllers/PracticeController";
import { Home, type JoinRequest } from "./screens/Home";
import { PracticeIntro } from "./screens/PracticeIntro";
import { PracticeResultsScreen } from "./screens/PracticeResults";
import { LiveExam } from "./screens/LiveExam";
import { api } from "./tauri";
import { UpdatePrompt } from "../updates/UpdatePrompt";
import { checkForUpdates, useUpdateChecks } from "../updates/updater";
import { prefs, usePrefs, zoomLabel, zoomStep } from "../settings/prefs";
import { useChord } from "../settings/keys";

type Screen =
  | { kind: "home"; error?: string }
  | { kind: "practice-intro"; error?: string; busy?: boolean }
  | { kind: "practice"; controller: PracticeController; startedAt: number }
  | { kind: "practice-results"; results: PracticeResults; startedAt: number }
  | { kind: "live"; request: JoinRequest };

export function StudentApp({ onSwitchRole }: { onSwitchRole(): void }) {
  const [screen, setScreen] = useState<Screen>({ kind: "home" });
  const [themePref, setThemePref, theme] = useTheme();
  const p = usePrefs();
  const zoomInKey = useChord("zoomIn");
  const zoomOutKey = useChord("zoomOut");
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [resume, setResume] = useState<ResumeInfo | null>(null);

  // Updates are only offered from the screens around an exam, never during
  // one, and not while an interrupted exam is waiting to be resumed.
  useUpdateChecks(screen.kind === "practice" || screen.kind === "live" || resume !== null);

  useEffect(() => {
    api.appInfo().then(setInfo, () => {});
  }, []);

  // An exam that was in progress when the app last closed.
  useEffect(() => {
    if (screen.kind === "home") api.liveResumeInfo().then(setResume, () => setResume(null));
  }, [screen.kind]);

  const leaveLive = useCallback((error?: string) => {
    disposeExamModels();
    setScreen({ kind: "home", error });
  }, []);

  const toggleTheme = useCallback(() => setThemePref(theme === "dark" ? "light" : "dark"), [theme, setThemePref]);

  const startPractice = async (lock: boolean) => {
    setScreen({ kind: "practice-intro", busy: true });
    try {
      const exam = await api.practiceStart();
      const lockdown = await api.examBegin(lock);
      const startedAt = Date.now();
      const controller = new PracticeController(exam, lockdown, (results) => {
        disposeExamModels();
        setScreen({ kind: "practice-results", results, startedAt });
      });
      setScreen({ kind: "practice", controller, startedAt });
    } catch (e) {
      await api.examEnd().catch(() => {});
      setScreen({ kind: "practice-intro", error: String(e) });
    }
  };

  switch (screen.kind) {
    case "practice":
      return (
        <ExamShell
          controller={screen.controller}
          theme={theme}
          onToggleTheme={toggleTheme}
          badge={<Tag tone="accent">Practice</Tag>}
          renderSubmitted={() => <div className="center-message">Grading…</div>}
        />
      );
    case "live":
      return <LiveExam request={screen.request} theme={theme} onToggleTheme={toggleTheme} onLeave={leaveLive} />;
    default:
      break;
  }

  return (
    <div className="app-page">
      <header className="app-bar">
        <div className="brand">
          <img src="/icon.svg" alt="" width={20} height={20} />
          <span>Deskcheck</span>
        </div>
        <MenuButton
          label="Settings"
          icon="settings-gear"
          items={[
            ...(["system", "light", "dark"] as const).map((t: ThemePreference) => ({
              label: t === "system" ? "Match system theme" : t === "light" ? "Light theme" : "Dark theme",
              icon: themePref === t ? "check" : "blank",
              onSelect: () => setThemePref(t),
            })),
            "separator" as const,
            {
              label: "Bigger text",
              icon: "zoom-in",
              hint: `${zoomLabel(p.zoom)} now · ${zoomInKey}`,
              onSelect: () => prefs.set({ zoom: zoomStep(p.zoom, 1) }),
            },
            {
              label: "Smaller text",
              icon: "zoom-out",
              hint: zoomOutKey,
              onSelect: () => prefs.set({ zoom: zoomStep(p.zoom, -1) }),
            },
            {
              label: "Higher contrast",
              icon: p.highContrast ? "check" : "blank",
              onSelect: () => prefs.set({ highContrast: !p.highContrast }),
            },
            "separator" as const,
            {
              label: "Check for updates",
              icon: "sync",
              disabled: screen.kind !== "home",
              onSelect: () => void checkForUpdates(true),
            },
            {
              label: "Switch to instructor mode",
              icon: "mortar-board",
              hint: "For teachers: write and host exams on this computer",
              disabled: screen.kind !== "home",
              onSelect: onSwitchRole,
            },
          ]}
        />
      </header>
      <main className="app-content">
        {screen.kind === "home" && (
          <Home
            error={screen.error}
            resume={resume}
            onJoin={(request) => setScreen({ kind: "live", request })}
            onForget={() => {
              setResume(null);
              void api.liveLeave();
            }}
            onPractice={() => setScreen({ kind: "practice-intro" })}
          />
        )}
        {screen.kind === "practice-intro" && (
          <PracticeIntro
            error={screen.error}
            busy={screen.busy}
            onBack={() => setScreen({ kind: "home" })}
            onStart={startPractice}
          />
        )}
        {screen.kind === "practice-results" && (
          <PracticeResultsScreen
            results={screen.results}
            startedAt={screen.startedAt}
            onHome={() => setScreen({ kind: "home" })}
            onAgain={() => setScreen({ kind: "practice-intro" })}
          />
        )}
      </main>
      <footer className="app-footer muted small">
        <span>{info ? `Deskcheck ${info.version} · ${info.platform.os_version}` : " "}</span>
      </footer>
      <UpdatePrompt />
    </div>
  );
}
