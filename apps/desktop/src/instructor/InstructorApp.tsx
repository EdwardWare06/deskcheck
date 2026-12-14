import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Exam, SessionRecord, SessionSnapshot } from "@deskcheck/protocol";
import { Button, Dialog, Progress, TextField, Toaster, toast, useTheme } from "@deskcheck/ui";
import { api as studentApi } from "../student/tauri";
import { instructorApi } from "./api";
import { examsChanged, examsResource, sessionsChanged, useResource } from "./data";
import { pickExamFile } from "./dialogs";
import { ExamEditor, type EditorStatus } from "./editor/ExamEditor";
import { HomePage } from "./pages/HomePage";
import { ExamsPage } from "./pages/ExamsPage";
import { SessionsPage } from "./pages/SessionsPage";
import { HostDialog } from "./screens/HostDialog";
import { GradeTab } from "./screens/GradeTab";
import { PastSession } from "./screens/PastSession";
import { PreviewTab } from "./screens/PreviewTab";
import { Session } from "./screens/Session";
import { Sidebar } from "./shell/Sidebar";
import { StatusBar } from "./shell/StatusBar";
import { TabBar, type TabInfo } from "./shell/TabBar";
import { WorkspaceContext, type LiveStatus, type Page, type Workspace } from "./workspace";
import { useUpdateChecks } from "../updates/updater";
import { prefs } from "../settings/prefs";
import { useKeybinds } from "../settings/keys";
import { SettingsPage } from "./pages/SettingsPage";
import { CommandPalette } from "./shell/CommandPalette";
import "./instructor.css";

type Tab =
  | { kind: "live"; key: "live" }
  | { kind: "exam"; key: string; id: string }
  | { kind: "preview"; key: "preview"; exam: Exam; nonce: number }
  | { kind: "session"; key: string; record: SessionRecord }
  | { kind: "grade"; key: string; sessionId: string; title: string; question?: string; nonce: number };

type View = { kind: "page"; page: Page } | { kind: "tab"; key: string };

type Live = { sessionId: string; initial: SessionSnapshot };

type HostTarget = { id: string; title: string; makeup?: { sessionId: string; studentIds: string[] } };

const WORKSPACE_KEY = "deskcheck.workspace";

function savedWorkspace(): { exams: string[]; page: Page } {
  try {
    const v = JSON.parse(localStorage.getItem(WORKSPACE_KEY) ?? "{}");
    const exams = Array.isArray(v.exams) ? v.exams.filter((x: unknown): x is string => typeof x === "string") : [];
    const page: Page = v.page === "exams" || v.page === "sessions" || v.page === "settings" ? v.page : "home";
    return { exams, page };
  } catch {
    return { exams: [], page: "home" };
  }
}

export function InstructorApp({ onSwitchRole }: { onSwitchRole(): void }) {
  const [, , theme] = useTheme();
  const saved = useMemo(savedWorkspace, []);
  const [tabs, setTabs] = useState<Tab[]>(() => saved.exams.map((id) => ({ kind: "exam", key: `exam:${id}`, id })));
  const [view, setView] = useState<View>({ kind: "page", page: saved.page });
  const [live, setLive] = useState<Live | null>(null);
  const [liveStatus, setLiveStatus] = useState<LiveStatus | null>(null);
  const [editorStatus, setEditorStatus] = useState<Record<string, EditorStatus>>({});
  const [hostTarget, setHostTarget] = useState<HostTarget | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [creating, setCreating] = useState(false);
  const [ready, setReady] = useState(false);
  const exams = useResource(examsResource);

  // A session still running in this app (e.g. after the window reloads) comes back first.
  useEffect(() => {
    instructorApi.hostCurrent().then(
      (current) => {
        if (current) {
          setLive({ sessionId: current[0].id, initial: current[1] });
          setTabs((t) => [{ kind: "live", key: "live" }, ...t.filter((x) => x.kind !== "live")]);
          setView({ kind: "tab", key: "live" });
        }
        setReady(true);
      },
      () => setReady(true),
    );
  }, []);

  // Tabs for exams that no longer exist close themselves.
  useEffect(() => {
    if (!exams.data) return;
    const ids = new Set(exams.data.map((e) => e.id));
    setTabs((t) => t.filter((x) => x.kind !== "exam" || ids.has(x.id)));
  }, [exams.data]);

  useEffect(() => {
    const examIds = tabs.flatMap((t) => (t.kind === "exam" ? [t.id] : []));
    const page = view.kind === "page" ? view.page : savedWorkspace().page;
    localStorage.setItem(WORKSPACE_KEY, JSON.stringify({ exams: examIds, page }));
  }, [tabs, view]);

  const activeKey = view.kind === "tab" && tabs.some((t) => t.key === view.key) ? view.key : null;

  // No update checks or prompts while an exam is live or about to be, while a
  // preview is running, or while an edit is still being saved. Until the
  // live-session lookup above finishes, assume one may be running.
  useUpdateChecks(
    !ready ||
      live !== null ||
      hostTarget !== null ||
      tabs.some((t) => t.kind === "preview") ||
      Object.values(editorStatus).some((s) => s.saving),
  );

  const openTab = useCallback((tab: Tab) => {
    setTabs((t) => {
      const i = t.findIndex((x) => x.key === tab.key);
      if (i >= 0) return t.map((x, j) => (j === i ? tab : x));
      // The live session stays first.
      return tab.kind === "live" ? [tab, ...t] : [...t, tab];
    });
    setView({ kind: "tab", key: tab.key });
  }, []);

  const tabsRef = useRef(tabs);
  tabsRef.current = tabs;
  const activeRef = useRef(activeKey);
  activeRef.current = activeKey;

  const closeTab = useCallback((key: string) => {
    if (key === "live") return;
    const current = tabsRef.current;
    const i = current.findIndex((x) => x.key === key);
    if (i < 0) return;
    const next = current.filter((x) => x.key !== key);
    setTabs(next);
    if (activeRef.current === key) {
      const neighbor = next[Math.min(i, next.length - 1)];
      setView(neighbor ? { kind: "tab", key: neighbor.key } : { kind: "page", page: "home" });
    }
    if (key === "preview") void studentApi.examEnd().catch(() => {});
  }, []);

  const workspace: Workspace = useMemo(
    () => ({
      go: (page) => setView({ kind: "page", page }),
      openExam: (id) => openTab({ kind: "exam", key: `exam:${id}`, id }),
      newExam: () => setCreating(true),
      importExam: async () => {
        try {
          const path = await pickExamFile();
          if (!path) return;
          const id = await instructorApi.libraryImport(path);
          examsChanged();
          openTab({ kind: "exam", key: `exam:${id}`, id });
          toast("Exam imported.");
        } catch (e) {
          toast(`Couldn't import the exam: ${String(e)}`, "danger");
        }
      },
      previewExam: async (id) => {
        try {
          const doc = await instructorApi.libraryRead(id);
          if (!doc.exam || !doc.complete) throw new Error("the exam has problems; open it to fix them");
          openTab({ kind: "preview", key: "preview", exam: doc.exam, nonce: Date.now() });
        } catch (e) {
          toast(`Couldn't preview: ${String(e)}`, "danger");
        }
      },
      previewDraft: (exam) => openTab({ kind: "preview", key: "preview", exam, nonce: Date.now() }),
      hostExam: async (id) => {
        if (live) {
          toast("Another exam is live. End it and close its session before hosting a new one.", "danger");
          setView({ kind: "tab", key: "live" });
          return;
        }
        try {
          const doc = await instructorApi.libraryRead(id);
          setHostTarget({ id, title: doc.exam?.title ?? id });
        } catch (e) {
          toast(String(e), "danger");
        }
      },
      hostMakeup: (record, studentIds) => {
        if (live) {
          toast("Another exam is live. Close its session before hosting a makeup.", "danger");
          return;
        }
        setHostTarget({ id: record.exam_id, title: record.exam_title, makeup: { sessionId: record.id, studentIds } });
      },
      openPalette: () => setPaletteOpen(true),
      openLive: () => {
        if (live) setView({ kind: "tab", key: "live" });
      },
      openSession: (record) => {
        if (live && record.id === live.sessionId) setView({ kind: "tab", key: "live" });
        else openTab({ kind: "session", key: `session:${record.id}`, record });
      },
      resumeSession: async (record) => {
        if (live) {
          toast("Another exam is live. Close its session before resuming this one.", "danger");
          return;
        }
        try {
          const initial = await instructorApi.hostResume(record.id);
          setLive({ sessionId: record.id, initial });
          setTabs((t) => t.filter((x) => x.key !== `session:${record.id}`));
          openTab({ kind: "live", key: "live" });
          sessionsChanged();
        } catch (e) {
          toast(`Couldn't resume the session: ${String(e)}`, "danger");
        }
      },
      gradeSession: (sessionId, title, question) =>
        openTab({ kind: "grade", key: `grade:${sessionId}`, sessionId, title, question, nonce: Date.now() }),
      live: liveStatus,
    }),
    [live, liveStatus, openTab],
  );

  const cycleTab = (step: 1 | -1) => {
    const tabs = tabsRef.current;
    if (tabs.length === 0) return;
    const i = tabs.findIndex((t) => t.key === activeRef.current);
    const next = tabs[i < 0 ? 0 : (i + step + tabs.length) % tabs.length];
    if (next) setView({ kind: "tab", key: next.key });
  };
  useKeybinds({
    palette: () => setPaletteOpen((o) => !o),
    settings: () => setView({ kind: "page", page: "settings" }),
    sidebar: () => prefs.set({ sidebarCollapsed: !prefs.get().sidebarCollapsed }),
    newExam: () => workspace.newExam(),
    closeTab: () => activeRef.current && closeTab(activeRef.current),
    nextTab: () => cycleTab(1),
    prevTab: () => cycleTab(-1),
  });

  const titleOf = (id: string) =>
    editorStatus[id]?.title || exams.data?.find((e) => e.id === id)?.title || "Untitled exam";

  const tabInfo: TabInfo[] = tabs.map((t): TabInfo => {
    switch (t.kind) {
      case "live":
        return {
          key: t.key,
          kind: "live",
          title: liveStatus?.title ?? live?.initial.exam_title ?? "Live",
          live: liveStatus,
        };
      case "exam": {
        const st = editorStatus[t.id];
        return {
          key: t.key,
          kind: "exam",
          title: titleOf(t.id),
          state: st?.saving ? "saving" : st && st.errors > 0 ? "problems" : undefined,
        };
      }
      case "preview":
        return { key: t.key, kind: "preview", title: t.exam.title, subtitle: "Preview" };
      case "session":
        return {
          key: t.key,
          kind: "session",
          title: t.record.exam_title,
          subtitle: new Date(t.record.created_at).toLocaleDateString([], { month: "short", day: "numeric" }),
        };
      case "grade":
        return { key: t.key, kind: "grade", title: t.title, subtitle: "Grading" };
    }
  });

  if (!ready) return <Progress label="Starting" />;

  return (
    <WorkspaceContext.Provider value={workspace}>
      <div className="ishell">
        <Sidebar page={view.kind === "page" && !activeKey ? view.page : null} onSwitchRole={onSwitchRole} />
        <div className="ishell__main">
          {tabs.length > 0 && (
            <TabBar
              tabs={tabInfo}
              active={activeKey}
              onSelect={(key) => setView({ kind: "tab", key })}
              onClose={closeTab}
            />
          )}
          <div className="ishell__content">
            {!activeKey && view.kind === "page" && (
              <div className="ishell__page" key={view.page}>
                {view.page === "home" && <HomePage />}
                {view.page === "exams" && <ExamsPage />}
                {view.page === "sessions" && <SessionsPage liveSessionId={live?.sessionId ?? null} />}
                {view.page === "settings" && <SettingsPage />}
              </div>
            )}
            {tabs.map((t) => (
              <div key={t.key} className="ishell__tab" hidden={t.key !== activeKey}>
                {t.kind === "live" && live && (
                  <Session
                    sessionId={live.sessionId}
                    initial={live.initial}
                    onStatus={setLiveStatus}
                    onClosed={(closedForGood) => {
                      const id = live.sessionId;
                      setLive(null);
                      setLiveStatus(null);
                      setTabs((all) => all.filter((x) => x.kind !== "live"));
                      setView({ kind: "page", page: "home" });
                      sessionsChanged();
                      if (closedForGood) {
                        void instructorApi.sessionList().then((list) => {
                          const record = list.find((r) => r.id === id);
                          if (record) openTab({ kind: "session", key: `session:${id}`, record });
                        });
                      }
                    }}
                  />
                )}
                {t.kind === "exam" && (
                  <ExamEditor
                    id={t.id}
                    theme={theme}
                    hostBlocked={live ? "Another exam is live. End it before hosting this one." : undefined}
                    onStatus={(st) =>
                      setEditorStatus((all) => {
                        const prev = all[t.id];
                        if (prev && prev.title === st.title && prev.saving === st.saving && prev.errors === st.errors) {
                          return all;
                        }
                        return { ...all, [t.id]: st };
                      })
                    }
                    onSaved={examsChanged}
                    onPreview={(exam) => workspace.previewDraft(exam)}
                    onHost={(id) => workspace.hostExam(id)}
                  />
                )}
                {t.kind === "preview" && (
                  <PreviewTab key={t.nonce} exam={t.exam} theme={theme} onClose={() => closeTab("preview")} />
                )}
                {t.kind === "session" && <PastSession record={t.record} />}
                {t.kind === "grade" && (
                  <GradeTab sessionId={t.sessionId} examTitle={t.title} question={t.question} nonce={t.nonce} />
                )}
              </div>
            ))}
          </div>
        </div>
        <StatusBar live={liveStatus} />
      </div>

      <CommandPalette open={paletteOpen} onClose={() => setPaletteOpen(false)} />
      <HostDialog
        examId={hostTarget?.id ?? null}
        examTitle={hostTarget?.title ?? ""}
        makeup={hostTarget?.makeup}
        onClose={() => setHostTarget(null)}
        onStarted={async (initial) => {
          setHostTarget(null);
          const current = await instructorApi.hostCurrent().catch(() => null);
          setLive({ sessionId: current?.[0].id ?? "", initial });
          openTab({ kind: "live", key: "live" });
          sessionsChanged();
        }}
      />
      <NewExamDialog
        open={creating}
        onClose={() => setCreating(false)}
        onCreate={async (title) => {
          try {
            const id = await instructorApi.libraryCreate(title);
            setCreating(false);
            examsChanged();
            openTab({ kind: "exam", key: `exam:${id}`, id });
          } catch (e) {
            toast(`Couldn't create the exam: ${String(e)}`, "danger");
          }
        }}
      />
      <Toaster />
    </WorkspaceContext.Provider>
  );
}

function NewExamDialog({ open, onClose, onCreate }: { open: boolean; onClose(): void; onCreate(title: string): void }) {
  const [title, setTitle] = useState("");
  useEffect(() => {
    if (open) setTitle("");
  }, [open]);
  const submit = () => title.trim() && onCreate(title.trim());
  return (
    <Dialog
      open={open}
      title="New exam"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={!title.trim()} onClick={submit}>
            Create exam
          </Button>
        </>
      }
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <TextField
          label="Title"
          autoFocus
          value={title}
          placeholder="Midterm 1"
          hint="Students see this. You can change it later."
          onChange={(e) => setTitle(e.target.value)}
        />
      </form>
    </Dialog>
  );
}
