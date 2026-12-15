import { useEffect, useMemo, useRef, useState, useSyncExternalStore, type RefObject } from "react";
import { Icon, cx, useTheme } from "@deskcheck/ui";
import { checkForUpdates } from "../../updates/updater";
import { prefs, zoomLabel, zoomStep } from "../../settings/prefs";
import { chordFor, formatChord, type CommandId } from "../../settings/keys";
import { examsResource, sessionsResource, useResource } from "../data";
import { formatDate, useWorkspace } from "../workspace";
import "./palette.css";

export type PaletteItem = {
  id: string;
  label: string;
  /** Shown after the label, and searched too. */
  detail?: string;
  icon?: string;
  group: string;
  /** The shortcut that does the same thing, shown at the right. */
  command?: CommandId;
  run(): void;
};

// Screens add their own items (grading adds its students and questions)
// while they're on screen.
type Source = { items: RefObject<PaletteItem[]>; scope: RefObject<HTMLElement | null> };
const sources = new Set<Source>();
let version = 0;
const listeners = new Set<() => void>();
const changed = () => {
  version++;
  listeners.forEach((l) => l());
};

export function usePaletteItems(items: PaletteItem[], scope: RefObject<HTMLElement | null>) {
  const ref = useRef(items);
  ref.current = items;
  useEffect(() => {
    const source = { items: ref, scope };
    sources.add(source);
    changed();
    return () => {
      sources.delete(source);
      changed();
    };
  }, [scope]);
}

function contextItems(): PaletteItem[] {
  return [...sources].flatMap((s) => {
    const el = s.scope.current;
    const shown = el?.isConnected && (el.checkVisibility ? el.checkVisibility() : el.offsetParent !== null);
    return shown ? (s.items.current ?? []) : [];
  });
}

/** Every word of the query appears; earlier and word-start matches rank higher. */
export function score(query: string, text: string): number | null {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const hay = text.toLowerCase();
  let total = 0;
  for (const w of words) {
    const i = hay.indexOf(w);
    if (i < 0) return null;
    total += i === 0 ? 0 : /\W/.test(hay[i - 1] ?? "") ? 1 : 3 + i / 100;
  }
  return total;
}

export function CommandPalette({ open, onClose }: { open: boolean; onClose(): void }) {
  const w = useWorkspace();
  const exams = useResource(examsResource);
  const sessions = useResource(sessionsResource);
  const [, setTheme] = useTheme();
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const dialogRef = useRef<HTMLDialogElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => version,
  );

  useEffect(() => {
    const d = dialogRef.current;
    if (!d) return;
    if (open && !d.open) {
      setQuery("");
      setIndex(0);
      d.showModal();
    }
    if (!open && d.open) d.close();
  }, [open]);

  const items = useMemo((): PaletteItem[] => {
    if (!open) return [];
    const zoom = prefs.get().zoom;
    const base: PaletteItem[] = [
      { id: "go:home", label: "Go to Home", icon: "home", group: "Go to", run: () => w.go("home") },
      { id: "go:exams", label: "Go to Exams", icon: "file-code", group: "Go to", run: () => w.go("exams") },
      { id: "go:sessions", label: "Go to Sessions", icon: "history", group: "Go to", run: () => w.go("sessions") },
      {
        id: "go:settings",
        label: "Open settings",
        icon: "settings-gear",
        group: "Go to",
        command: "settings",
        run: () => w.go("settings"),
      },
      ...(w.live
        ? [
            {
              id: "go:live",
              label: w.live.phase === "ended" ? "Go to the ended exam" : "Go to the live exam",
              detail: w.live.title,
              icon: "broadcast",
              group: "Go to",
              run: w.openLive,
            },
          ]
        : []),
      { id: "new", label: "New exam", icon: "add", group: "Actions", command: "newExam", run: w.newExam },
      { id: "import", label: "Import an exam file…", icon: "folder-opened", group: "Actions", run: w.importExam },
      {
        id: "sidebar",
        label: prefs.get().sidebarCollapsed ? "Expand the sidebar" : "Collapse the sidebar",
        icon: "layout-sidebar-left",
        group: "Actions",
        command: "sidebar",
        run: () => prefs.set({ sidebarCollapsed: !prefs.get().sidebarCollapsed }),
      },
      {
        id: "zoom-in",
        label: "Make text bigger",
        detail: `now ${zoomLabel(zoom)}`,
        icon: "zoom-in",
        group: "Actions",
        command: "zoomIn",
        run: () => prefs.set({ zoom: zoomStep(zoom, 1) }),
      },
      {
        id: "zoom-out",
        label: "Make text smaller",
        icon: "zoom-out",
        group: "Actions",
        command: "zoomOut",
        run: () => prefs.set({ zoom: zoomStep(zoom, -1) }),
      },
      {
        id: "theme-light",
        label: "Use the light theme",
        icon: "color-mode",
        group: "Actions",
        run: () => setTheme("light"),
      },
      {
        id: "theme-dark",
        label: "Use the dark theme",
        icon: "color-mode",
        group: "Actions",
        run: () => setTheme("dark"),
      },
      {
        id: "theme-auto",
        label: "Match the system theme",
        icon: "color-mode",
        group: "Actions",
        run: () => setTheme("system"),
      },
      {
        id: "updates",
        label: "Check for updates",
        icon: "sync",
        group: "Actions",
        run: () => void checkForUpdates(true),
      },
    ];
    const examItems = (exams.data ?? []).map((e): PaletteItem => ({
      id: `exam:${e.id}`,
      label: e.title,
      detail: e.course ?? undefined,
      icon: "file-code",
      group: "Exams",
      run: () => w.openExam(e.id),
    }));
    const sessionItems = (sessions.data ?? []).map((r): PaletteItem => ({
      id: `session:${r.id}`,
      label: r.exam_title,
      detail: `${r.makeup_of ? "Makeup · " : ""}${formatDate(r.created_at)}`,
      icon: "history",
      group: "Sessions",
      run: () => w.openSession(r),
    }));
    return [...contextItems(), ...base, ...examItems, ...sessionItems];
    // `version` changes when screens add or remove their items.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, w, exams.data, sessions.data, setTheme, version]);

  const shown = useMemo(() => {
    if (!query.trim()) return items.filter((i) => i.group !== "Exams" && i.group !== "Sessions").slice(0, 60);
    return items
      .map((item, order) => ({ item, order, s: score(query, `${item.label} ${item.detail ?? ""} ${item.group}`) }))
      .filter((x): x is { item: PaletteItem; order: number; s: number } => x.s !== null)
      .sort((a, b) => a.s - b.s || a.order - b.order)
      .slice(0, 60)
      .map((x) => x.item);
  }, [items, query]);

  const current = Math.min(index, Math.max(0, shown.length - 1));

  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }, [current, shown]);

  const choose = (item: PaletteItem | undefined) => {
    if (!item) return;
    onClose();
    item.run();
  };

  return (
    <dialog
      ref={dialogRef}
      className="palette"
      aria-label="Command palette"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => e.target === e.currentTarget && onClose()}
    >
      {open && (
        <div className="palette__inner">
          <div className="palette__search">
            <Icon name="search" />
            <input
              autoFocus
              className="palette__input"
              placeholder="Type a command, exam, session, or student"
              value={query}
              role="combobox"
              aria-expanded
              aria-controls="palette-list"
              aria-activedescendant={shown[current] ? `palette-${shown[current].id}` : undefined}
              onChange={(e) => {
                setQuery(e.target.value);
                setIndex(0);
              }}
              onKeyDown={(e) => {
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  setIndex((current + 1) % Math.max(1, shown.length));
                } else if (e.key === "ArrowUp") {
                  e.preventDefault();
                  setIndex((current - 1 + shown.length) % Math.max(1, shown.length));
                } else if (e.key === "Enter") {
                  e.preventDefault();
                  choose(shown[current]);
                }
              }}
            />
          </div>
          <ul className="palette__list" id="palette-list" role="listbox" ref={listRef}>
            {shown.length === 0 && <li className="palette__empty muted">Nothing matches “{query}”.</li>}
            {shown.map((item, i) => (
              <li
                key={item.id}
                id={`palette-${item.id}`}
                role="option"
                aria-selected={i === current}
                className={cx("palette__item", i === current && "palette__item--on")}
                onMouseMove={() => i !== current && setIndex(i)}
                onClick={() => choose(item)}
              >
                <Icon name={item.icon ?? "symbol-event"} />
                <span className="palette__label">
                  {item.label}
                  {item.detail && <span className="palette__detail">{item.detail}</span>}
                </span>
                {item.command && chordFor(item.command) ? (
                  <kbd className="dk-kbd">{formatChord(chordFor(item.command))}</kbd>
                ) : (
                  <span className="palette__group">{item.group}</span>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}
    </dialog>
  );
}
