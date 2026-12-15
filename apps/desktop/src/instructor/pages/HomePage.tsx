import { useState } from "react";
import { Button, EmptyState, Icon, Tag, cx, formatCountdown, pluralize } from "@deskcheck/ui";
import { formatJoinCode } from "../../student/joinCode";
import { environmentResource, examsResource, instructorName, onboarding, sessionsResource, useResource } from "../data";
import {
  formatDate,
  formatDateTime,
  formatPoints,
  pointsLabel,
  greeting,
  useCountdown,
  useWorkspace,
  type LiveStatus,
} from "../workspace";
import { ExamState } from "./ExamsPage";

export function HomePage() {
  const w = useWorkspace();
  const exams = useResource(examsResource);
  const sessions = useResource(sessionsResource);
  const name = instructorName.get();

  const recentExams = [...(exams.data ?? [])].sort((a, b) => b.modified - a.modified).slice(0, 4);
  const recentSessions = (sessions.data ?? []).slice(0, 5);
  const resumable = (sessions.data ?? []).filter((s) => !s.closed && s.id !== w.live?.sessionId);
  const today = new Date().toLocaleDateString([], { weekday: "long", month: "long", day: "numeric" });

  return (
    <div className="ihome">
      <header className="ihome__head">
        <div>
          <div className="dk-kicker">{today}</div>
          <h1 className="dk-page-title">
            {greeting()}
            {name ? `, ${name}` : ""}
          </h1>
        </div>
        <div className="page-head__actions">
          <Button icon="folder-opened" onClick={w.importExam}>
            Import…
          </Button>
          <Button variant="primary" icon="add" onClick={w.newExam}>
            New exam
          </Button>
        </div>
      </header>

      {w.live ? (
        <LiveCard live={w.live} />
      ) : (
        resumable.map((s) => (
          <div key={s.id} className="callout callout--warn">
            <Icon name="debug-pause" />
            <div className="callout__text">
              <strong>“{s.exam_title}” was stopped without closing it.</strong>{" "}
              <span className="muted">
                Started {formatDateTime(s.created_at)}. Students who reconnect keep their answers.
              </span>
            </div>
            <Button size="sm" onClick={() => w.openSession(s)}>
              View
            </Button>
            <Button size="sm" variant="primary" onClick={() => w.resumeSession(s)}>
              Resume hosting
            </Button>
          </div>
        ))
      )}

      <div className="ihome__grid">
        <div className="ihome__col">
          <section className="dk-card">
            <div className="dk-card__head">
              <span className="dk-card__title">
                <Icon name="file-code" />
                Recent exams
              </span>
              {(exams.data?.length ?? 0) > 0 && (
                <button type="button" className="link-button small" onClick={() => w.go("exams")}>
                  View all
                </button>
              )}
            </div>
            {exams.data && exams.data.length === 0 ? (
              <EmptyState
                icon="file-code"
                title="Write your first exam"
                actions={
                  <Button variant="primary" icon="add" onClick={w.newExam}>
                    New exam
                  </Button>
                }
              >
                Multiple choice, written answers and code questions, in one file you can reuse each semester.
              </EmptyState>
            ) : (
              <ul className="exam-cards">
                {recentExams.map((e) => (
                  <li key={e.id}>
                    <button type="button" className="exam-card" onClick={() => w.openExam(e.id)}>
                      <span className="exam-card__top">
                        <span className="exam-card__course">{e.course ?? "No course"}</span>
                        <ExamState exam={e} />
                      </span>
                      <span className="exam-card__title">{e.title || "Untitled exam"}</span>
                      <span className="exam-card__meta">
                        <span>
                          <Icon name="list-ordered" /> {e.question_count}
                        </span>
                        <span>
                          <Icon name="star-empty" /> {pointsLabel(e.total_points)}
                        </span>
                        <span>
                          <Icon name="watch" /> {e.duration_minutes} min
                        </span>
                        <span className="exam-card__date">Edited {formatDate(e.modified)}</span>
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </section>

          <section className="dk-card">
            <div className="dk-card__head">
              <span className="dk-card__title">
                <Icon name="history" />
                Recent sessions
              </span>
              {(sessions.data?.length ?? 0) > 0 && (
                <button type="button" className="link-button small" onClick={() => w.go("sessions")}>
                  View all
                </button>
              )}
            </div>
            {recentSessions.length === 0 ? (
              <p className="dk-card__body muted">
                Nothing hosted yet. After class, each session's answers and activity stay here to review or export.
              </p>
            ) : (
              <ul className="session-list">
                {recentSessions.map((s) => {
                  const isLive = s.id === w.live?.sessionId;
                  const st = s.stats;
                  return (
                    <li key={s.id}>
                      <button type="button" className="session-list__item" onClick={() => w.openSession(s)}>
                        <span className="session-list__date">
                          <span className="session-list__day">{new Date(s.created_at).getDate()}</span>
                          <span className="session-list__month">
                            {new Date(s.created_at).toLocaleDateString([], { month: "short" })}
                          </span>
                        </span>
                        <span className="session-list__main">
                          <span className="session-list__title">{s.exam_title}</span>
                          <span className="muted small">
                            {!st || st.students === 0
                              ? "No students joined"
                              : `${st.submitted} of ${pluralize(st.students, "student")} submitted`}
                            {st && st.flagged > 0 && ` · ${st.flagged} flagged`}
                          </span>
                        </span>
                        {isLive ? (
                          <Tag tone={w.live?.phase === "ended" ? undefined : "accent"}>
                            {w.live?.phase === "ended" ? "Ended" : "Live"}
                          </Tag>
                        ) : !s.closed ? (
                          <Tag tone="warn">Can resume</Tag>
                        ) : (
                          <Icon name="chevron-right" className="muted" />
                        )}
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
          </section>
        </div>

        <div className="ihome__col ihome__col--side">
          <Checklist />
          <ComputerCard />
        </div>
      </div>
    </div>
  );
}

function LiveCard({ live }: { live: LiveStatus }) {
  const w = useWorkspace();
  const clock = useCountdown(live.remainingMs, live.reportedAt, live.phase === "running");
  const phase = { lobby: "Waiting room", running: "In progress", paused: "Paused", ended: "Ended" }[live.phase];
  return (
    <section className="live-card" aria-label="Live session">
      <div className="live-card__main">
        <div className="live-card__kicker">
          {live.phase === "ended" ? (
            <>
              <span className="live-dot live-dot--ended" aria-hidden /> Ended · close the session to finish
            </>
          ) : (
            <>
              <span className="live-dot" aria-hidden /> Live now · {phase}
            </>
          )}
        </div>
        <div className="live-card__title dk-display">{live.title}</div>
        <div className="live-card__facts">
          <span>
            Join code <strong className="mono">{formatJoinCode(live.joinCode)}</strong>
          </span>
          <span>{pluralize(live.students, "student")}</span>
          {live.phase !== "lobby" && <span>{live.submitted} submitted</span>}
          {live.attention > 0 && (
            <span className="live-card__attention">
              <Icon name="bell-dot" /> {pluralize(live.attention, "needs", "need")} you
            </span>
          )}
        </div>
      </div>
      <div className="live-card__clock mono">
        {live.phase === "lobby"
          ? "Not started"
          : live.phase === "ended"
            ? "Ended"
            : clock !== undefined
              ? formatCountdown(clock)
              : ""}
      </div>
      <Button variant="primary" icon="arrow-right" onClick={w.openLive}>
        Open dashboard
      </Button>
    </section>
  );
}

function Checklist() {
  const w = useWorkspace();
  const exams = useResource(examsResource);
  const sessions = useResource(sessionsResource);
  const [, rerender] = useState(0);
  if (onboarding.done("dismissed")) return null;

  const firstExam = exams.data?.find((e) => e.errors === 0 && e.question_count > 0) ?? exams.data?.[0];
  const steps = [
    {
      done: (exams.data?.length ?? 0) > 0,
      label: "Write or import an exam",
      hint: "Questions, points, time limit and lockdown settings.",
      action: () => w.newExam(),
    },
    {
      done: onboarding.done("previewed"),
      label: "Preview it as a student",
      hint: "Take it yourself without locking this computer.",
      action: () => (firstExam ? w.previewExam(firstExam.id) : w.go("exams")),
    },
    {
      done: (sessions.data?.length ?? 0) > 0,
      label: "Host a session",
      hint: "Students join with a code; you watch from the dashboard.",
      action: () => w.go("exams"),
    },
    {
      done: onboarding.done("exported"),
      label: "Export results",
      hint: "A CSV for your gradebook.",
      action: () => w.go("sessions"),
    },
  ];
  const done = steps.filter((s) => s.done).length;

  return (
    <section className="dk-card checklist">
      <div className="dk-card__head">
        <span className="dk-card__title">
          <Icon name="checklist" />
          Getting started
        </span>
        <span className="muted small">
          {done} of {steps.length}
        </span>
      </div>
      <div className="dk-progressbar checklist__bar" aria-hidden>
        <span style={{ width: `${(done / steps.length) * 100}%` }} />
      </div>
      <ol className="checklist__steps">
        {steps.map((s) => (
          <li key={s.label} className={cx("checklist__step", s.done && "checklist__step--done")}>
            <Icon name={s.done ? "pass-filled" : "circle-large"} className="checklist__mark" />
            <span className="checklist__text">
              {s.done ? (
                <span className="checklist__label">{s.label}</span>
              ) : (
                <button type="button" className="checklist__label link-button" onClick={s.action}>
                  {s.label}
                </button>
              )}
              <span className="checklist__hint">{s.hint}</span>
            </span>
          </li>
        ))}
      </ol>
      <div className="dk-card__foot">
        <span className="muted small">{done === steps.length ? "All set." : "You can come back to this anytime."}</span>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            onboarding.mark("dismissed");
            rerender((n) => n + 1);
          }}
        >
          Hide
        </Button>
      </div>
    </section>
  );
}

function ComputerCard() {
  const env = useResource(environmentResource);
  const addr = env.data?.lan_addresses[0];
  const relayHost = env.data?.relay ? relayLabel(env.data.relay) : null;
  return (
    <section className="dk-card">
      <div className="dk-card__head">
        <span className="dk-card__title">
          <Icon name="vm" />
          This computer
        </span>
        <Button
          size="sm"
          variant="ghost"
          iconOnly
          icon="refresh"
          aria-label="Check again"
          onClick={() => void env.refresh()}
        />
      </div>
      <ul className="facts">
        <li className="facts__item">
          <Icon name="radio-tower" />
          <span className="facts__label">Address</span>
          <span className="facts__value mono">
            {addr ? `${addr}:${env.data?.port}` : env.data ? "Not on a network" : "…"}
          </span>
        </li>
        <li className="facts__item">
          <Icon name={env.data?.port_available === false ? "warning" : "pass"} />
          <span className="facts__label">Port {env.data?.port ?? ""}</span>
          <span className="facts__value">
            {env.data ? (env.data.port_available ? "Free" : "In use; another port will be used") : "…"}
          </span>
        </li>
        <li className="facts__item">
          <Icon name="globe" />
          <span className="facts__label">Relay</span>
          <span className="facts__value">{env.data ? (relayHost ?? "Not set up") : "…"}</span>
        </li>
      </ul>
      <p className="dk-card__body muted small ihome__computer-note">
        {relayHost
          ? "Students on the same Wi-Fi connect to this computer directly. Anyone else, including on campus networks that separate devices, connects through the relay with the same join code."
          : "Students on the same Wi-Fi find this computer automatically when they enter the join code. Campus networks that separate devices may need the address above."}
      </p>
    </section>
  );
}

/** A relay address without its scheme, as people say it. */
function relayLabel(address: string): string {
  return address.replace(/^[a-z]+:\/\//i, "").replace(/\/+$/, "");
}
