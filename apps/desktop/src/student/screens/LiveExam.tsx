import { useEffect, useState, useSyncExternalStore } from "react";
import type { LinkState, SessionInfo } from "@deskcheck/protocol";
import { ExamShell, Markdown } from "@deskcheck/exam-ui";
import { Banner, Button, Dot, Icon, Progress, cx, pluralize } from "@deskcheck/ui";
import { LiveSession } from "../controllers/LiveSession";
import { formatJoinCode } from "../joinCode";
import type { JoinRequest } from "./Home";
import { PreflightChecklist } from "./Preflight";
import { ReceiptCard } from "./Receipt";

/** After this long without finding the exam, suggest what might be wrong. */
const STILL_LOOKING_MS = 10_000;

export function LiveExam({
  request,
  theme,
  onToggleTheme,
  onLeave,
}: {
  request: JoinRequest;
  theme: "light" | "dark";
  onToggleTheme(): void;
  onLeave(error?: string): void;
}) {
  const [session] = useState(() => new LiveSession(request));
  const state = useSyncExternalStore(session.subscribe, session.get);

  useEffect(() => {
    void session.start();
    // Detach only: in development React mounts twice, and leaving would end
    // the exam. Leaving is always an explicit action.
    return () => session.detach();
  }, [session]);

  const { stage } = state;

  useEffect(() => {
    if (stage.kind === "closed") onLeave(stage.message);
  }, [stage, onLeave]);

  const leave = async () => {
    await session.leave();
    onLeave();
  };

  if (stage.kind === "exam") {
    return (
      <ExamShell
        controller={stage.controller}
        theme={theme}
        onToggleTheme={onToggleTheme}
        // The submitted screen below takes over once the receipt arrives.
        renderSubmitted={() => <div className="center-message">Submitting…</div>}
      />
    );
  }

  return (
    <div className="app-page">
      <header className="app-bar">
        <div className="brand">
          <img src="/icon.svg" alt="" width={20} height={20} />
          <span>Deskcheck</span>
        </div>
        <LinkIndicator link={state.link} />
      </header>
      <main className="app-content">
        {stage.kind === "joining" && <Joining request={request} since={state.since} onCancel={leave} />}
        {stage.kind === "lobby" && (
          <Lobby session={stage.session} starting={stage.starting} link={state.link} onLeave={leave} />
        )}
        {stage.kind === "submitted" && (
          <div className="page-narrow">
            <section className="dk-card done-card">
              <div className="done-card__mark" aria-hidden>
                <Icon name="check" />
              </div>
              <h1 className="page-title">Submitted</h1>
              <p className="page-lede">
                {stage.session ? <strong>{stage.session.exam_title}</strong> : "Your exam"} is saved on your
                instructor's computer. You can close Deskcheck now.
              </p>
              <div className="done-card__receipt">
                <ReceiptCard receipt={stage.receipt} />
              </div>
              <p className="muted small">
                The fingerprint identifies exactly the answers you submitted, and your instructor sees the same one. A
                copy stays on this computer under “Your submitted exams”.
              </p>
              <Button variant="primary" size="lg" onClick={leave}>
                Done
              </Button>
            </section>
          </div>
        )}
      </main>
    </div>
  );
}

function LinkIndicator({ link }: { link: LinkState }) {
  const map = {
    searching: { tone: "idle", text: "Connecting" },
    online: { tone: "ok", text: "Connected" },
    reconnecting: { tone: "warn", text: "Reconnecting" },
    offline: { tone: "danger", text: "Offline" },
  } as const;
  const s = map[link];
  return (
    <span className="link-indicator small" role="status">
      <Dot tone={s.tone} /> {s.text}
    </span>
  );
}

function Joining({ request, since, onCancel }: { request: JoinRequest; since: number; onCancel(): void }) {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    const id = window.setTimeout(() => setSlow(true), Math.max(0, since + STILL_LOOKING_MS - Date.now()));
    return () => window.clearTimeout(id);
  }, [since]);

  return (
    <div className="page-narrow">
      <h1 className="page-title">
        Joining <span className="mono">{formatJoinCode(request.code)}</span>
      </h1>
      <p className="page-lede">Looking for your instructor's computer…</p>
      <Progress label="Looking for the exam" />
      {slow && (
        <Banner tone="warn" title="Still looking">
          Check that the code matches the one your instructor is showing, and that this computer is on the same network
          as theirs. Some campus networks keep computers from finding each other; if so, go back and enter the address
          shown on your instructor's screen under <em>Can't connect?</em>
        </Banner>
      )}
      <div className="page-actions">
        <Button onClick={onCancel}>Cancel</Button>
      </div>
    </div>
  );
}

function Lobby({
  session,
  starting,
  link,
  onLeave,
}: {
  session: SessionInfo;
  starting: boolean;
  link: LinkState;
  onLeave(): void;
}) {
  return (
    <div className="page-wide">
      <div className="split">
        <div className="split__main">
          <section className="dk-card lobby-card">
            <div className="lobby-card__main">
              <div className="dk-kicker">
                {session.course ? `${session.course} · ` : ""}
                {session.instructor}
              </div>
              <h1 className="page-title">{session.exam_title}</h1>
              <ul className="lobby__facts">
                <li>
                  <Icon name="watch" /> {pluralize(session.duration_minutes, "minute")}
                </li>
                <li>
                  <Icon name="list-ordered" /> {pluralize(session.question_count, "question")}
                </li>
              </ul>
            </div>
            <div className={cx("lobby-card__status", starting && "lobby-card__status--starting")} role="status">
              {starting ? (
                <>
                  <Icon name="loading" className="codicon-modifier-spin" />
                  <span>
                    <strong>Starting.</strong> Loading the questions…
                  </span>
                </>
              ) : link === "online" ? (
                <>
                  <span className="lobby-card__pulse" aria-hidden />
                  <span>
                    <strong>You're in.</strong> Wait here until your instructor starts the exam.
                  </span>
                </>
              ) : (
                <>
                  <Icon name="debug-disconnect" />
                  <span>
                    <strong>Reconnecting.</strong> You're still in the exam; Deskcheck reconnects on its own.
                  </span>
                </>
              )}
            </div>
          </section>

          <section className="dk-card">
            <div className="dk-card__head">
              <span className="dk-card__title">
                <Icon name="info" />
                What to expect
              </span>
            </div>
            <ul className="expect">
              <li>
                <Icon name="screen-full" />
                <span>When the exam starts it fills the screen, and other apps are closed off until you submit.</span>
              </li>
              <li>
                <Icon name="save" />
                <span>Your answers save as you go, even if the Wi-Fi drops.</span>
              </li>
              <li>
                <Icon name="comment-discussion" />
                <span>If something's unclear, use “Ask your instructor” inside the exam.</span>
              </li>
              <li>
                <Icon name="eye" />
                <span>
                  Deskcheck monitors this computer during the exam, including when you leave the exam window. Your
                  instructor reviews anything unusual.
                </span>
              </li>
            </ul>
          </section>

          {session.instructions && (
            <section className="dk-card home__card lobby__instructions">
              <h2 className="section-title">Instructions</h2>
              <Markdown source={session.instructions} />
            </section>
          )}
        </div>

        <aside className="split__side">
          <PreflightChecklist blockedApps={session.blocked_apps} />
          <Button variant="ghost" icon="sign-out" onClick={onLeave} disabled={starting}>
            Leave the waiting room
          </Button>
        </aside>
      </div>
    </div>
  );
}
