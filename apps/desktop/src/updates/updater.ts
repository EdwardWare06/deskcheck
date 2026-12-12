// Checking for, downloading and installing app updates (Tauri's updater
// plugin), as a small store shared by whichever screen is showing.
//
// The rule that matters: never interrupt an exam. Screens report whether they
// are busy (a student in a live or practice exam, an instructor hosting or
// previewing), and while they are, nothing is checked, shown or restarted.

import { useEffect, useSyncExternalStore } from "react";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { initialUpdateState, updateReducer, type UpdateEvent, type UpdateState } from "./model";

let state: UpdateState = initialUpdateState;
let busy = false;
let pending: Update | null = null;
let autoChecked = false;
const listeners = new Set<() => void>();

type Snapshot = { state: UpdateState; busy: boolean };
let snapshot: Snapshot = { state, busy };

function dispatch(event: UpdateEvent) {
  const next = updateReducer(state, event);
  if (next === state) return;
  state = next;
  publish();
}

function publish() {
  snapshot = { state, busy };
  listeners.forEach((l) => l());
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The current update state and whether the visible screen is busy. */
export function useUpdates(): Snapshot {
  return useSyncExternalStore(subscribe, () => snapshot);
}

/**
 * Report whether the current screen must not be interrupted, and check for
 * updates once per launch the first time it isn't. Debug builds don't check
 * on their own; "Check for updates" still works there.
 */
export function useUpdateChecks(isBusy: boolean) {
  useEffect(() => {
    if (busy !== isBusy) {
      busy = isBusy;
      publish();
    }
    if (!isBusy && !autoChecked && !import.meta.env.DEV) {
      autoChecked = true;
      void checkForUpdates(false);
    }
  }, [isBusy]);
}

/** Look for a newer release. `manual` checks report "up to date" and errors. */
export async function checkForUpdates(manual: boolean): Promise<void> {
  if (state.kind === "checking" || state.kind === "downloading" || state.kind === "installing") return;
  dispatch({ type: "check", manual });
  try {
    const update = await check({ timeout: 30_000 });
    await pending?.close().catch(() => {});
    pending = update;
    dispatch(update ? { type: "found", version: update.version } : { type: "none" });
  } catch (e) {
    console.warn("Update check failed:", e);
    dispatch({ type: "check-failed" });
  }
}

/**
 * Download the update, then install it and restart. If a screen became busy
 * during the download (a student joined an exam meanwhile), installing waits
 * until the user restarts from the prompt.
 */
export async function downloadAndInstall(): Promise<void> {
  const update = pending;
  if (!update) return;
  dispatch({ type: "download" });
  try {
    await update.download((event) => {
      if (event.event === "Started") dispatch({ type: "size", total: event.data.contentLength });
      else if (event.event === "Progress") dispatch({ type: "progress", bytes: event.data.chunkLength });
    });
  } catch (e) {
    dispatch({ type: "install-failed", message: `Couldn't download the update: ${errorText(e)}` });
    return;
  }
  dispatch({ type: "downloaded", busy });
  if (state.kind === "installing") await install(update);
}

/** Install a downloaded update after the user asks to restart. */
export async function restartToUpdate(): Promise<void> {
  if (!pending || busy) return;
  dispatch({ type: "install" });
  if (state.kind === "installing") await install(pending);
}

async function install(update: Update) {
  try {
    // On Windows this hands over to the installer, which closes the app and
    // starts it again; it does not return.
    await update.install();
    await relaunch();
  } catch (e) {
    dispatch({ type: "install-failed", message: `Couldn't install the update: ${errorText(e)}` });
  }
}

export function dismissUpdate() {
  dispatch({ type: "later" });
}

export function closeUpdateMessage() {
  dispatch({ type: "close" });
}

function errorText(e: unknown): string {
  const text = e instanceof Error ? e.message : String(e);
  return text.endsWith(".") ? text : `${text}.`;
}
