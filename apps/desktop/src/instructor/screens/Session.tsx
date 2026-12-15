import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { HostCommand, HostPhase, SessionSnapshot, StudentStatus, StudentSummary } from "@deskcheck/protocol";
import { Banner, Button, Dialog, Dot, Icon, Tag, cx, formatAgo, formatCountdown, pluralize } from "@deskcheck/ui";
import { instructorApi, onHostEvent } from "../api";
import { liveStatusOf, useWorkspace, type LiveStatus } from "../workspace";
import { StudentDrawer } from "./StudentDrawer";
import { RelayLine, useRelayStatus } from "./RelayLine";
import { Results } from "./Results";
import { STATUS } from "./status";
import { useRowStepping } from "./rowKeys";
import { formatJoinCode } from "../../student/joinCode";

const POLL_MS = 2000;

const PHASE: Record<HostPhase, string> = {
  lobby: "Waiting room",
  running: "In progress",
  paused: "Paused",
  ended: "Ended",
};

/** A server-reported remaining time, counted down locally between updates. */
function useClock(remainingMs: number | undefined, running: boolean): number | undefined {
  const [base, setBase] = useState({ remaining: remainingMs, at: Date.now() });
  const [, tick] = useState(0);
  useEffect(() => {
    setBase({ remaining: remainingMs, at: Date.now() });
  }, [remainingMs]);
  useEffect(() => {
    if (!running) return;
    const t = window.setInterval(() => tick((n) => n + 1), 250);
    return () => window.clearInterval(t);
  }, [running]);
  if (base.remaining === undefined) return undefined;
  return running ? Math.max(0, base.remaining - (Date.now() - base.at)) : base.remaining;
}

export function Session({
  sessionId,
  initial,
  onStatus,
  onClosed,
}: {
  sessionId: string;
  initial: SessionSnapshot;
  /** What the shell shows about this session (tab, status bar, home page). */
  onStatus(status: LiveStatus): void;
  /** The session was stopped: closed for good, or left to resume later. */
  onClosed(closedForGood: boolean): void;
}) {
  const w = useWorkspace();
  const [snap, setSnap] = useState(initial);
  const [view, setView] = useState<"students" | "results">(initial.phase === "ended" ? "results" : "students");
  const [selected, setSelected] = useState<string | null>(null);
  const mainRef = useRef<HTMLElement>(null);
  const [present, setPresent] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<"end" | "close" | "leave" | null>(null);
  const [announcing, setAnnouncing] = useState(false);
  const [detailVersion, setDetailVersion] = useState(0);
  // Students with a question you haven't opened yet.
  const [asking, setAsking] = useState<ReadonlySet<string>>(new Set());
  const selectedRef = useRef(selected);
  selectedRef.current = selected;

  const refresh = useCallback(async () => {
    try {
      setSnap(await instructorApi.hostSnapshot());
    } catch {
      // The poll retries; a stopped session is handled where it's stopped.
    }
  }, []);

  useEffect(() => {
    const t = window.setInterval(() => void refresh(), POLL_MS);
    return () => window.clearInterval(t);
  }, [refresh]);

  useEffect(() => {
    const unlisten = onHostEvent((event) => {
      switch (event.type) {
        case "session":
          setSnap((s) => ({ ...s, phase: event.phase, remaining_ms: event.remaining_ms }));
          if (event.phase === "ended") setView("results");
          break;
        case "student":
          setSnap((s) => {
            const i = s.students.findIndex((x) => x.key === event.student.key);
            const students =
              i < 0 ? [...s.students, event.student] : s.students.map((x, j) => (j === i ? event.student : x));
            return { ...s, students };
          });
          break;
        case "student_message":
          if (event.message.from_student && event.student_key !== selectedRef.current) {
            setAsking((a) => new Set(a).add(event.student_key));
          }
          if (event.student_key === selectedRef.current) setDetailVersion((v) => v + 1);
          break;
        case "timeline":
          if (event.student_key === selectedRef.current) setDetailVersion((v) => v + 1);
          break;
      }
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, []);

  const command = useCallback(
    async (cmd: HostCommand) => {
      setError(null);
      try {
        await instructorApi.hostCommand(cmd);
        await refresh();
      } catch (e) {
        setError(String(e));
      }
    },
    [refresh],
  );

  const stop = async (close: boolean) => {
    setConfirm(null);
    try {
      await instructorApi.hostStop(close);
      if (present) await exitPresent();
      onClosed(close);
    } catch (e) {
      setError(String(e));
    }
  };

  const enterPresent = async () => {
    setPresent(true);
    await getCurrentWindow()
      .setFullscreen(true)
      .catch(() => {});
  };
  const exitPresent = async () => {
    setPresent(false);
    await getCurrentWindow()
      .setFullscreen(false)
      .catch(() => {});
  };

  const running = snap.phase === "running";
  const clock = useClock(snap.remaining_ms, running);
  const counts = useMemo(() => countStatuses(snap.students), [snap.students]);
  const needsAttention = snap.students.filter(
    (s) => s.status === "held" || s.rejoin_requested || asking.has(s.key),
  ).length;
  const select = (key: string | null) => {
    setSelected(key);
    if (key && asking.has(key)) {
      const next = new Set(asking);
      next.delete(key);
      setAsking(next);
    }
  };
  const selectedStudent = snap.students.find((s) => s.key === selected) ?? null;
  useRowStepping(mainRef, selected, select);
  const addresses = snap.lan_addresses.map((a) => `${a}:${snap.port}`);
  const relay = useRelayStatus();
  const members = snap.students.filter((s) => s.status !== "removed");
  // With question pools, each student has fewer questions than the exam.
  const perStudent = snap.questions_per_student;
  const answeredShare =
    members.length === 0 || perStudent === 0
      ? 0
      : members.reduce((n, s) => n + Math.min(s.answered, perStudent), 0) / (members.length * perStudent);

  useEffect(() => {
    onStatus(liveStatusOf(sessionId, snap, needsAttention));
  }, [sessionId, snap, needsAttention, onStatus]);

  return (
    <div className="session">
      {present && (
        <PresentView
          snap={snap}
          clock={clock}
          joined={members.length}
          addresses={addresses}
          onExit={() => void exitPresent()}
        />
      )}
      <header className="session__bar">
        <div className="session__title">
          <span className="session__exam">{snap.exam_title}</span>
          {snap.course && <span className="muted">{snap.course}</span>}
          <Tag tone={running ? "ok" : snap.phase === "paused" ? "warn" : undefined}>{PHASE[snap.phase]}</Tag>
        </div>
        <div className="session__clock mono" aria-label="Time left" aria-live="off">
          {snap.phase === "lobby"
            ? `${snap.duration_minutes}:00`
            : snap.phase === "ended"
              ? "Ended"
              : clock !== undefined
                ? formatCountdown(clock)
                : "–"}
        </div>
        <div className="session__controls">
          {snap.phase === "lobby" && (
            <Button variant="primary" icon="play" onClick={() => void command({ type: "start" })}>
              Start exam
            </Button>
          )}
          {snap.phase === "running" && (
            <Button icon="debug-pause" onClick={() => void command({ type: "pause" })}>
              Pause
            </Button>
          )}
          {snap.phase === "paused" && (
            <Button variant="primary" icon="play" onClick={() => void command({ type: "resume" })}>
              Resume
            </Button>
          )}
          {(snap.phase === "running" || snap.phase === "paused") && (
            <Button variant="danger" icon="debug-stop" onClick={() => setConfirm("end")}>
              End exam
            </Button>
          )}
          {(snap.phase === "running" || snap.phase === "paused") && (
            <Button icon="megaphone" onClick={() => setAnnouncing(true)}>
              Announce
            </Button>
          )}
          <Button
            icon="screen-full"
            onClick={() => void enterPresent()}
            title="Show the join code and clock full screen, for a projector"
          >
            Present
          </Button>
          <Button
            variant="ghost"
            iconOnly
            icon="close"
            aria-label={snap.phase === "ended" ? "Close session" : "Stop hosting"}
            title={snap.phase === "ended" ? "Close session" : "Stop hosting"}
            onClick={() => setConfirm(snap.phase === "ended" ? "close" : "leave")}
          />
        </div>
      </header>

      <div className="session__body">
        <aside className="session__side">
          <section className="join-card" aria-label="How students join">
            <div className="join-card__label">Join code</div>
            <div className="join-card__code mono">{formatJoinCode(snap.join_code)}</div>
            <p className="muted small">
              Students open Deskcheck, choose “I'm taking an exam” and enter this code. On the same network they find
              this computer automatically.
            </p>
            <RelayLine status={relay} />
            {addresses.length > 0 && (
              <details className="join-card__addresses">
                <summary className="small">If they can't find it</summary>
                <p className="small muted">Under “Can't connect?” on their home screen, they can enter this address:</p>
                <ul className="mono small">
                  {addresses.map((a) => (
                    <li key={a}>{a}</li>
                  ))}
                </ul>
              </details>
            )}
          </section>

          {snap.phase !== "lobby" && members.length > 0 && (
            <section className="session-progress" aria-label="Class progress">
              <div className="session-progress__row">
                <span className="dk-kicker">Answered</span>
                <span className="mono small">{Math.round(answeredShare * 100)}%</span>
              </div>
              <div className="dk-progressbar" aria-hidden>
                <span style={{ width: `${answeredShare * 100}%` }} />
              </div>
              <div className="session-progress__row">
                <span className="dk-kicker">Submitted</span>
                <span className="mono small">
                  {counts.submitted}/{members.length}
                </span>
              </div>
              <div className="dk-progressbar dk-progressbar--ok" aria-hidden>
                <span style={{ width: `${(counts.submitted / members.length) * 100}%` }} />
              </div>
            </section>
          )}

          <section className="counts" aria-label="Class status">
            <div className="dk-kicker counts__title">Students</div>
            {(Object.keys(STATUS) as StudentStatus[])
              .filter((s) => counts[s] > 0 || s === "working" || s === "lobby")
              .map((s) => (
                <div key={s} className="counts__row">
                  <Dot tone={STATUS[s].tone} />
                  <span>{STATUS[s].label}</span>
                  <span className="counts__n mono">{counts[s]}</span>
                </div>
              ))}
          </section>
        </aside>

        <main className="session__main" ref={mainRef}>
          {error && (
            <Banner tone="danger" title="That didn't work">
              {error}
            </Banner>
          )}
          {needsAttention > 0 && view === "students" && (
            <Banner tone="warn">
              {pluralize(needsAttention, "student needs", "students need")} you: open them in the list below.
            </Banner>
          )}

          <div className="session__tabs" role="tablist" aria-label="Session views">
            <button
              type="button"
              role="tab"
              aria-selected={view === "students"}
              className={cx("editor__tab", view === "students" && "editor__tab--on")}
              onClick={() => setView("students")}
            >
              Students <span className="muted">{snap.students.length}</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={view === "results"}
              className={cx("editor__tab", view === "results" && "editor__tab--on")}
              onClick={() => setView("results")}
            >
              Results
            </button>
          </div>

          {view === "students" ? (
            <StudentsTable
              students={snap.students}
              questions={perStudent}
              phase={snap.phase}
              selected={selected}
              asking={asking}
              onSelect={select}
            />
          ) : (
            <Results
              sessionId={sessionId}
              fetch={instructorApi.hostResults}
              selected={selected}
              onSelect={select}
              onGrade={(q) => w.gradeSession(sessionId, snap.exam_title, q)}
            />
          )}
        </main>

        {selectedStudent && (
          <StudentDrawer
            key={selectedStudent.key}
            student={selectedStudent}
            questions={snap.questions}
            phase={snap.phase}
            version={detailVersion}
            sessionId={sessionId}
            load={instructorApi.hostDetail}
            onCommand={command}
            onClose={() => select(null)}
          />
        )}
      </div>

      <AnnounceDialog
        open={announcing}
        onClose={() => setAnnouncing(false)}
        onSend={async (text) => {
          await command({ type: "announce", text });
          setAnnouncing(false);
        }}
      />

      <Dialog
        open={confirm !== null}
        title={
          confirm === "end"
            ? "End the exam for everyone?"
            : confirm === "close"
              ? "Close this session?"
              : "Stop hosting?"
        }
        onClose={() => setConfirm(null)}
        footer={
          <>
            <Button onClick={() => setConfirm(null)}>Cancel</Button>
            {confirm === "end" && (
              <Button
                variant="danger"
                onClick={() => {
                  setConfirm(null);
                  void command({ type: "end" });
                }}
              >
                End exam
              </Button>
            )}
            {confirm === "close" && (
              <Button variant="danger" onClick={() => void stop(true)}>
                Close session
              </Button>
            )}
            {confirm === "leave" && (
              <>
                <Button variant="danger" onClick={() => void stop(true)}>
                  Close for good
                </Button>
                <Button variant="primary" onClick={() => void stop(false)}>
                  Stop, resume later
                </Button>
              </>
            )}
          </>
        }
      >
        {confirm === "end" && (
          <p>
            Every student's answers are submitted as they are now, and nobody can keep working. Students with extra time
            are stopped too.
          </p>
        )}
        {confirm === "close" && (
          <p>
            Anyone who hasn't submitted yet is submitted with what they have, and students can no longer connect. The
            results stay under Sessions.
          </p>
        )}
        {confirm === "leave" && (
          <p>
            <strong>Stop, resume later:</strong> students are disconnected but keep working offline. When you resume it
            from Sessions, they reconnect with the same code and nothing is lost. <strong>Close for good:</strong>{" "}
            everyone who hasn't submitted is submitted with what they have.
            {snap.phase === "running" && " The exam clock keeps running while you're away."}
          </p>
        )}
      </Dialog>
    </div>
  );
}

function countStatuses(students: StudentSummary[]): Record<StudentStatus, number> {
  const out: Record<StudentStatus, number> = { lobby: 0, working: 0, held: 0, offline: 0, submitted: 0, removed: 0 };
  for (const s of students) out[s.status]++;
  return out;
}

const STATUS_ORDER: Record<StudentStatus, number> = {
  held: 0,
  offline: 1,
  working: 2,
  lobby: 3,
  submitted: 4,
  removed: 5,
};

function StudentsTable({
  students,
  questions,
  phase,
  selected,
  asking,
  onSelect,
}: {
  students: StudentSummary[];
  questions: number;
  phase: HostPhase;
  selected: string | null;
  asking: ReadonlySet<string>;
  onSelect(key: string): void;
}) {
  const [, tick] = useState(0);
  useEffect(() => {
    const t = window.setInterval(() => tick((n) => n + 1), 5000);
    return () => window.clearInterval(t);
  }, []);

  if (students.length === 0) {
    return (
      <div className="session__empty">
        <Icon name="person-add" />
        <p>No students yet.</p>
        <p className="muted small">They appear here as they join{phase === "lobby" ? ", before you start" : ""}.</p>
      </div>
    );
  }

  // Students who need attention first, then by name.
  const sorted = [...students].sort(
    (a, b) =>
      Number(b.rejoin_requested || asking.has(b.key)) - Number(a.rejoin_requested || asking.has(a.key)) ||
      STATUS_ORDER[a.status] - STATUS_ORDER[b.status] ||
      b.flags - a.flags ||
      a.name.localeCompare(b.name),
  );
  const now = Date.now();

  return (
    <table className="data-table students-table">
      <thead>
        <tr>
          <th scope="col">Student</th>
          <th scope="col">Status</th>
          <th scope="col" className="num">
            Answered
          </th>
          <th scope="col">Events</th>
          <th scope="col">Last seen</th>
        </tr>
      </thead>
      <tbody>
        {sorted.map((s) => (
          <tr
            key={s.key}
            data-row-key={s.key}
            className={cx("students-table__row", s.key === selected && "students-table__row--on")}
            onClick={() => onSelect(s.key)}
          >
            <td>
              <button type="button" className="library__name" onClick={() => onSelect(s.key)}>
                {s.name}
              </button>
              <div className="muted small mono">{s.student_id}</div>
            </td>
            <td>
              <span className="status-cell">
                <Dot tone={STATUS[s.status].tone} />
                {STATUS[s.status].label}
                {s.rejoin_requested && (
                  <Tag tone="warn" icon="debug-restart">
                    Wants to rejoin
                  </Tag>
                )}
                {asking.has(s.key) && (
                  <Tag tone="accent" icon="comment">
                    Asked a question
                  </Tag>
                )}
                {s.extra_minutes > 0 && <Tag>+{s.extra_minutes} min</Tag>}
              </span>
            </td>
            <td className="num mono">
              {s.answered}/{questions}
            </td>
            <td>
              <span className="status-cell">
                {s.flags > 0 && (
                  <Tag tone="danger" icon="warning">
                    {pluralize(s.flags, "flag")}
                  </Tag>
                )}
                {s.notices > 0 && <span className="muted small">{pluralize(s.notices, "notice")}</span>}
                {s.flags === 0 && s.notices === 0 && <span className="muted small">None</span>}
              </span>
            </td>
            <td className="muted small">
              {s.status === "working" || s.status === "lobby" ? "Connected" : formatAgo(now - s.last_seen)}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function AnnounceDialog({
  open,
  onClose,
  onSend,
}: {
  open: boolean;
  onClose(): void;
  onSend(text: string): Promise<void>;
}) {
  const [text, setText] = useState("");
  useEffect(() => {
    if (open) setText("");
  }, [open]);
  return (
    <Dialog
      open={open}
      title="Announce to the class"
      onClose={onClose}
      width={520}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" icon="megaphone" disabled={!text.trim()} onClick={() => void onSend(text.trim())}>
            Send to everyone
          </Button>
        </>
      }
    >
      <textarea
        className="dk-input"
        aria-label="Announcement"
        rows={4}
        autoFocus
        value={text}
        placeholder="Question 3: the loop should run while i ≤ n, not i < n."
        onChange={(e) => setText(e.target.value)}
      />
      <p className="muted small">Shown at the top of every student's screen, including students who join later.</p>
    </Dialog>
  );
}

function PresentView({
  snap,
  clock,
  joined,
  addresses,
  onExit,
}: {
  snap: SessionSnapshot;
  clock: number | undefined;
  joined: number;
  addresses: string[];
  onExit(): void;
}) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onExit();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onExit]);

  const showCode = snap.phase === "lobby" || snap.phase === "running" || snap.phase === "paused";

  return (
    <div className="present" role="dialog" aria-label="Presenting the join code">
      <div className="present__head">
        <span>{snap.exam_title}</span>
        {snap.course && <span className="present__course">{snap.course}</span>}
      </div>
      <div className="present__main">
        {showCode && (
          <div className="present__join">
            <div className="present__label">Join code</div>
            <div className="present__code mono">{formatJoinCode(snap.join_code)}</div>
            <div className="present__hint">Open Deskcheck → I'm taking an exam → enter the code</div>
          </div>
        )}
        <div className="present__clock-wrap">
          <div className="present__label">{snap.phase === "lobby" ? "Exam length" : PHASE[snap.phase]}</div>
          <div className="present__clock mono">
            {snap.phase === "lobby"
              ? `${snap.duration_minutes} min`
              : snap.phase === "ended"
                ? "Time's up"
                : clock !== undefined
                  ? formatCountdown(clock)
                  : "–"}
          </div>
          <div className="present__hint">{pluralize(joined, "student")} joined</div>
        </div>
      </div>
      <div className="present__foot">
        {addresses[0] && <span className="mono">{addresses[0]}</span>}
        <button type="button" className="present__exit" onClick={onExit}>
          Press Esc to exit
        </button>
      </div>
    </div>
  );
}
