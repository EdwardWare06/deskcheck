// The update flow as plain data, so the rules about when to speak up can be
// tested without Tauri. `updater.ts` drives it; `UpdatePrompt.tsx` renders it.

export type UpdateState =
  | { kind: "idle" }
  | { kind: "checking"; manual: boolean }
  /** Only reached from a manual check; an automatic check that finds nothing says nothing. */
  | { kind: "up-to-date" }
  | { kind: "available"; version: string; dismissed: boolean }
  | { kind: "downloading"; version: string; received: number; total?: number }
  /** Downloaded, but the app became busy before it could restart. */
  | { kind: "ready"; version: string; dismissed: boolean }
  | { kind: "installing"; version: string }
  | { kind: "failed"; message: string; version?: string };

export type UpdateEvent =
  | { type: "check"; manual: boolean }
  | { type: "found"; version: string }
  | { type: "none" }
  | { type: "check-failed" }
  | { type: "download" }
  /** The download started and the server said how big it is. */
  | { type: "size"; total?: number }
  | { type: "progress"; bytes: number }
  | { type: "downloaded"; busy: boolean }
  | { type: "install" }
  | { type: "install-failed"; message: string }
  | { type: "later" }
  | { type: "close" };

export const initialUpdateState: UpdateState = { kind: "idle" };

export function updateReducer(state: UpdateState, event: UpdateEvent): UpdateState {
  switch (event.type) {
    case "check":
      // A download or install in progress is not interrupted by another check.
      if (state.kind === "downloading" || state.kind === "installing") return state;
      return { kind: "checking", manual: event.manual };
    case "found":
      return { kind: "available", version: event.version, dismissed: false };
    case "none":
      return state.kind === "checking" && state.manual ? { kind: "up-to-date" } : { kind: "idle" };
    case "check-failed":
      // Automatic checks fail quietly: offline, a captive portal or a private
      // release feed are not the user's problem at launch.
      return state.kind === "checking" && state.manual
        ? { kind: "failed", message: "Couldn't check for updates. Check your internet connection and try again." }
        : { kind: "idle" };
    case "download":
      if (state.kind !== "available" && state.kind !== "failed") return state;
      return { kind: "downloading", version: versionOf(state) ?? "", received: 0 };
    case "size":
      if (state.kind !== "downloading") return state;
      return { ...state, total: event.total };
    case "progress":
      if (state.kind !== "downloading") return state;
      return { ...state, received: state.received + event.bytes };
    case "downloaded":
      if (state.kind !== "downloading") return state;
      return event.busy
        ? { kind: "ready", version: state.version, dismissed: false }
        : { kind: "installing", version: state.version };
    case "install":
      if (state.kind !== "ready") return state;
      return { kind: "installing", version: state.version };
    case "install-failed":
      return { kind: "failed", message: event.message, version: versionOf(state) };
    case "later":
      if (state.kind === "available" || state.kind === "ready") return { ...state, dismissed: true };
      return state;
    case "close":
      if (state.kind === "up-to-date" || state.kind === "failed") return { kind: "idle" };
      return state;
  }
}

function versionOf(state: UpdateState): string | undefined {
  return "version" in state ? state.version : undefined;
}

export type PromptAction = "update" | "restart" | "retry" | "later" | "close";

export type PromptView = {
  message: string;
  tone: "info" | "ok" | "danger";
  /** 0 to 100 while downloading with a known size. */
  percent?: number;
  busy?: boolean;
  actions: PromptAction[];
};

/**
 * What the prompt shows, or null for nothing. While `busy` (an exam is in
 * progress, or the instructor is hosting) nothing is ever shown.
 */
export function promptView(state: UpdateState, busy: boolean): PromptView | null {
  if (busy) return null;
  switch (state.kind) {
    case "idle":
      return null;
    case "checking":
      return state.manual ? { message: "Checking for updates…", tone: "info", busy: true, actions: [] } : null;
    case "up-to-date":
      return { message: "Deskcheck is up to date.", tone: "ok", actions: ["close"] };
    case "available":
      return state.dismissed
        ? null
        : {
            message: `Deskcheck ${state.version} is available. Restart to update.`,
            tone: "info",
            actions: ["update", "later"],
          };
    case "downloading":
      return {
        message: `Downloading Deskcheck ${state.version}…`,
        tone: "info",
        percent: downloadPercent(state.received, state.total),
        busy: true,
        actions: [],
      };
    case "ready":
      return state.dismissed
        ? null
        : {
            message: `Deskcheck ${state.version} is ready. Restart to finish updating.`,
            tone: "info",
            actions: ["restart", "later"],
          };
    case "installing":
      return { message: `Installing Deskcheck ${state.version}…`, tone: "info", busy: true, actions: [] };
    case "failed":
      return {
        message: state.message,
        tone: "danger",
        actions: state.version ? ["retry", "close"] : ["close"],
      };
  }
}

/** Whole percent of a download, or undefined when the size is unknown. */
export function downloadPercent(received: number, total: number | undefined): number | undefined {
  if (!total || total <= 0) return undefined;
  return Math.min(100, Math.floor((received / total) * 100));
}
