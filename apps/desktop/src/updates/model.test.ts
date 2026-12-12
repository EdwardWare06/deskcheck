import { describe, expect, it } from "vitest";
import {
  downloadPercent,
  initialUpdateState,
  promptView,
  updateReducer,
  type UpdateEvent,
  type UpdateState,
} from "./model";

function run(...events: UpdateEvent[]): UpdateState {
  return events.reduce(updateReducer, initialUpdateState);
}

describe("automatic checks", () => {
  it("say nothing when there is no update", () => {
    const state = run({ type: "check", manual: false }, { type: "none" });
    expect(state).toEqual({ kind: "idle" });
    expect(promptView(state, false)).toBeNull();
  });

  it("say nothing when the check fails", () => {
    const state = run({ type: "check", manual: false }, { type: "check-failed" });
    expect(promptView(state, false)).toBeNull();
  });

  it("are not shown while checking", () => {
    expect(promptView(run({ type: "check", manual: false }), false)).toBeNull();
  });

  it("offer an update that was found", () => {
    const state = run({ type: "check", manual: false }, { type: "found", version: "0.2.0" });
    expect(promptView(state, false)).toMatchObject({
      message: "Deskcheck 0.2.0 is available. Restart to update.",
      actions: ["update", "later"],
    });
  });
});

describe("manual checks", () => {
  it("report that the app is up to date", () => {
    const state = run({ type: "check", manual: true }, { type: "none" });
    expect(promptView(state, false)).toMatchObject({ message: "Deskcheck is up to date.", actions: ["close"] });
    expect(updateReducer(state, { type: "close" })).toEqual({ kind: "idle" });
  });

  it("report a failed check without offering a retry of a download", () => {
    const state = run({ type: "check", manual: true }, { type: "check-failed" });
    expect(promptView(state, false)).toMatchObject({ tone: "danger", actions: ["close"] });
  });

  it("show progress while checking", () => {
    expect(promptView(run({ type: "check", manual: true }), false)).toMatchObject({ busy: true, actions: [] });
  });
});

describe("never interrupting an exam", () => {
  const states: UpdateState[] = [
    run({ type: "check", manual: true }),
    run({ type: "check", manual: true }, { type: "none" }),
    run({ type: "check", manual: false }, { type: "found", version: "0.2.0" }),
    run({ type: "check", manual: false }, { type: "found", version: "0.2.0" }, { type: "download" }),
    { kind: "ready", version: "0.2.0", dismissed: false },
    { kind: "failed", message: "x", version: "0.2.0" },
  ];

  it.each(states)("hides %o while busy", (state) => {
    expect(promptView(state, true)).toBeNull();
  });

  it("waits to install when the app became busy during the download", () => {
    const downloading = run(
      { type: "check", manual: false },
      { type: "found", version: "0.2.0" },
      { type: "download" },
    );
    const ready = updateReducer(downloading, { type: "downloaded", busy: true });
    expect(ready).toEqual({ kind: "ready", version: "0.2.0", dismissed: false });
    expect(promptView(ready, false)).toMatchObject({ actions: ["restart", "later"] });
    expect(updateReducer(ready, { type: "install" })).toEqual({ kind: "installing", version: "0.2.0" });
  });

  it("installs straight away when nothing is in progress", () => {
    const downloading = run(
      { type: "check", manual: false },
      { type: "found", version: "0.2.0" },
      { type: "download" },
    );
    expect(updateReducer(downloading, { type: "downloaded", busy: false })).toEqual({
      kind: "installing",
      version: "0.2.0",
    });
  });
});

describe("the prompt", () => {
  it("goes away after Later", () => {
    const state = run({ type: "check", manual: false }, { type: "found", version: "0.2.0" }, { type: "later" });
    expect(promptView(state, false)).toBeNull();
  });

  it("comes back for a manual check after Later", () => {
    const state = run(
      { type: "check", manual: false },
      { type: "found", version: "0.2.0" },
      { type: "later" },
      { type: "check", manual: true },
      { type: "found", version: "0.2.0" },
    );
    expect(promptView(state, false)).not.toBeNull();
  });

  it("tracks download progress", () => {
    const state = run(
      { type: "check", manual: false },
      { type: "found", version: "0.2.0" },
      { type: "download" },
      { type: "size", total: 2000 },
      { type: "progress", bytes: 500 },
      { type: "progress", bytes: 500 },
    );
    expect(promptView(state, false)).toMatchObject({ message: "Downloading Deskcheck 0.2.0…", percent: 50 });
  });

  it("is not reset by a check during a download", () => {
    const downloading = run(
      { type: "check", manual: false },
      { type: "found", version: "0.2.0" },
      { type: "download" },
    );
    expect(updateReducer(downloading, { type: "check", manual: true })).toBe(downloading);
  });

  it("offers a retry when installing fails", () => {
    const failed = run(
      { type: "check", manual: false },
      { type: "found", version: "0.2.0" },
      { type: "download" },
      { type: "install-failed", message: "Couldn't download the update: timed out." },
    );
    expect(promptView(failed, false)).toMatchObject({ tone: "danger", actions: ["retry", "close"] });
    expect(updateReducer(failed, { type: "download" })).toMatchObject({ kind: "downloading", version: "0.2.0" });
  });
});

describe("downloadPercent", () => {
  it("is undefined when the size is unknown", () => {
    expect(downloadPercent(100, undefined)).toBeUndefined();
    expect(downloadPercent(100, 0)).toBeUndefined();
  });

  it("rounds down and never passes 100", () => {
    expect(downloadPercent(999, 1000)).toBe(99);
    expect(downloadPercent(1500, 1000)).toBe(100);
  });
});
