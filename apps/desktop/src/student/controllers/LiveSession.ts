import type { LinkState, LiveEvent, Phase, Receipt, RejectReason, SessionInfo } from "@deskcheck/protocol";
import type { JoinRequest } from "../screens/Home";
import { rememberSubmission } from "../history";
import { api, onLiveEvent } from "../tauri";
import { LiveController } from "./LiveController";

export type LiveStage =
  /** Looking for the exam and waiting for the host to answer. */
  | { kind: "joining" }
  /** Joined; waiting for the instructor to start. `starting` once they have. */
  | { kind: "lobby"; session: SessionInfo; starting: boolean }
  | { kind: "exam"; session: SessionInfo; controller: LiveController }
  | { kind: "submitted"; session: SessionInfo | null; receipt: Receipt }
  /** Over for this computer: rejected, removed or the exam ended. */
  | { kind: "closed"; reason: RejectReason | null; message: string };

export interface LiveSessionState {
  stage: LiveStage;
  link: LinkState;
  /** When joining started, for "still looking" hints. */
  since: number;
}

/**
 * Turns the Rust client's events into screens: joining, lobby, exam,
 * submitted. Owns the exam's `LiveController` once the questions arrive, and
 * locks the computer for exactly as long as the exam is in progress.
 */
export class LiveSession {
  private state: LiveSessionState = { stage: { kind: "joining" }, link: "searching", since: Date.now() };
  private listeners = new Set<() => void>();
  private unlisten: (() => void) | null = null;
  private detached = false;
  private session: SessionInfo | null = null;
  private phase: Phase | null = null;
  private clockOffset = 0;
  private status = { unsaved: 0, lastSavedAt: null as number | null };
  private locked = false;

  constructor(private readonly request: JoinRequest) {}

  get = (): LiveSessionState => this.state;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private set(patch: Partial<LiveSessionState>): void {
    this.state = { ...this.state, ...patch };
    for (const l of this.listeners) l();
  }

  async start(): Promise<void> {
    this.detached = false;
    const unlisten = await onLiveEvent((e) => this.onEvent(e));
    if (this.detached) {
      unlisten();
      return;
    }
    this.unlisten = unlisten;
    try {
      await api.liveJoin(this.request);
    } catch (e) {
      this.set({ stage: { kind: "closed", reason: null, message: String(e) } });
    }
  }

  /** Stop listening, without leaving (the window may be remounting). */
  detach(): void {
    this.detached = true;
    this.unlisten?.();
    this.unlisten = null;
  }

  /** Leave the exam and forget it on this computer. */
  async leave(): Promise<void> {
    this.detach();
    if (this.state.stage.kind === "exam") this.state.stage.controller.dispose();
    await api.liveLeave().catch(() => {});
    await this.unlock();
  }

  private onEvent(e: LiveEvent): void {
    switch (e.kind) {
      case "status": {
        this.clockOffset = e.clock_offset;
        this.status = { unsaved: e.unsaved, lastSavedAt: e.last_saved_at };
        if (this.state.stage.kind === "exam") {
          this.state.stage.controller.applyStatus(e.connection, e.unsaved, e.last_saved_at, e.clock_offset);
        }
        this.set({ link: e.connection });
        return;
      }
      case "closed":
        void this.close(e.reason, e.message);
        return;
      case "host":
        break;
    }

    const m = e.message;
    const stage = this.state.stage;
    switch (m.t) {
      case "welcome":
        this.session = m.session;
        this.phase = m.phase;
        if (stage.kind === "joining" || stage.kind === "lobby") {
          this.set({ stage: { kind: "lobby", session: m.session, starting: m.phase.state !== "lobby" } });
        }
        if (stage.kind === "exam") stage.controller.applyPhase(m.phase);
        return;
      case "exam": {
        if (stage.kind === "exam" || stage.kind === "submitted" || !this.session) return;
        const controller = new LiveController(
          m.exam,
          m.saved,
          this.phase ?? { state: "lobby" },
          this.clockOffset,
          this.state.link,
        );
        controller.applyStatus(this.state.link, this.status.unsaved, this.status.lastSavedAt, this.clockOffset);
        this.set({ stage: { kind: "exam", session: this.session, controller } });
        void this.lock(controller, this.session);
        return;
      }
      case "phase":
        this.phase = m.phase;
        if (stage.kind === "exam") stage.controller.applyPhase(m.phase);
        else if (stage.kind === "lobby" && m.phase.state !== "lobby") this.set({ stage: { ...stage, starting: true } });
        if (m.phase.state === "ended" && stage.kind !== "exam" && stage.kind !== "submitted") {
          void this.close(null, "This exam has ended.");
        }
        return;
      case "submitted":
        if (stage.kind === "exam") stage.controller.markSubmitted(m.receipt);
        if (this.session) {
          rememberSubmission({
            title: this.session.exam_title,
            course: this.session.course ?? null,
            instructor: this.session.instructor,
            receipt: m.receipt,
          });
        }
        this.set({ stage: { kind: "submitted", session: this.session, receipt: m.receipt } });
        void this.unlock();
        return;
      case "announcement":
        if (stage.kind === "exam") stage.controller.addAnnouncement(m.text, m.at);
        return;
      case "proctor_reply":
        if (stage.kind === "exam") stage.controller.addAnnouncement(`Reply to your question: ${m.text}`, m.at);
        return;
      default:
        return;
    }
  }

  private async lock(controller: LiveController, session: SessionInfo): Promise<void> {
    try {
      const status = await api.examBegin(true, session.blocked_apps);
      this.locked = true;
      controller.setLockdown(status.locked ? { active: status.degraded.length === 0, label: status.label } : null);
    } catch (e) {
      // Already in exam mode: the window reloaded mid-exam. Anything else is
      // shown to the student, and the exam goes on (leaving is still recorded).
      if (!String(e).includes("already in progress")) {
        controller.setNotice(`This computer couldn't be locked: ${String(e)}`, "warning");
      } else {
        this.locked = true;
      }
    }
  }

  private async unlock(): Promise<void> {
    if (!this.locked) return;
    this.locked = false;
    await api.examEnd().catch(() => {});
  }

  private async close(reason: RejectReason | null, message: string): Promise<void> {
    if (this.state.stage.kind === "exam") this.state.stage.controller.dispose();
    await this.unlock();
    this.set({ stage: { kind: "closed", reason, message } });
  }
}
