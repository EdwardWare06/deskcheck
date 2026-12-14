import { useEffect, useRef, useState } from "react";
import type {
  Answer,
  HostCommand,
  HostPhase,
  QuestionSummary,
  StudentDetail,
  StudentSummary,
  TimelineEntry,
} from "@deskcheck/protocol";
import { Button, Dialog, Dot, Icon, Tag, cx, formatCountdown, pluralize, toast } from "@deskcheck/ui";
import { instructorApi } from "../api";
import { STATUS } from "./status";
import { ReplayButton, ReplayDialog, type ReplayTarget } from "./Replay";

const POLL_MS = 3000;
const OS_NAMES: Record<string, string> = { macos: "macOS", windows: "Windows", linux: "Linux" };

export function StudentDrawer({
  student: s,
  questions,
  phase,
  version,
  sessionId,
  load,
  onCommand,
  onClose,
}: {
  student: StudentSummary;
  questions: QuestionSummary[];
  phase: HostPhase;
  /** Bumped when the host reports new timeline entries or messages for this student. */
  version: number;
  sessionId: string;
  load(key: string): Promise<StudentDetail | null>;
  /** Absent for a session that is over and read back from disk: nothing can be changed. */
  onCommand?: (cmd: HostCommand) => Promise<void>;
  onClose(): void;
}) {
  const readOnly = !onCommand;
  const [detail, setDetail] = useState<StudentDetail | null>(null);
  const [tab, setTab] = useState<"activity" | "answers" | "messages">(
    s.rejoin_requested || s.status === "held" ? "activity" : "answers",
  );
  const [reply, setReply] = useState("");
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [extra, setExtra] = useState(5);
  const [remember, setRemember] = useState(false);
  const [replaying, setReplaying] = useState<ReplayTarget | null>(null);

  useEffect(() => {
    let cancelled = false;
    const fetch = () =>
      load(s.key).then(
        (d) => !cancelled && setDetail(d),
        () => {},
      );
    void fetch();
    const t = readOnly ? undefined : window.setInterval(fetch, POLL_MS);
    return () => {
      cancelled = true;
      window.clearInterval(t);
    };
  }, [s.key, version, load, readOnly]);

  useEffect(() => {
    // Escape in an open dialog closes the dialog, not the drawer.
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !document.querySelector("dialog[open]") && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const unread = detail?.messages.filter((m) => m.from_student).length ?? 0;
  const canExtend = !readOnly && s.status !== "submitted" && s.status !== "removed" && phase !== "ended";

  return (
    <aside className="drawer" aria-label={`${s.name}'s details`}>
      <header className="drawer__head">
        <div>
          <div className="drawer__name">{s.name}</div>
          <div className="muted small mono">{s.student_id}</div>
        </div>
        <Button variant="ghost" size="sm" iconOnly icon="close" aria-label="Close" onClick={onClose} />
      </header>

      <div className="drawer__summary">
        <span className="status-cell">
          <Dot tone={STATUS[s.status].tone} />
          {STATUS[s.status].label}
        </span>
        {s.remaining_ms !== undefined && s.status !== "submitted" && (
          <span className="mono">{formatCountdown(s.remaining_ms)} left</span>
        )}
        {s.extra_minutes > 0 && <Tag>+{s.extra_minutes} min</Tag>}
        {s.platform && (
          <span className="muted small">
            {OS_NAMES[s.platform.os] ?? s.platform.os} {s.platform.os_version}
          </span>
        )}
      </div>

      {onCommand && s.status === "held" && (
        <div className="drawer__callout drawer__callout--warn">
          <p>
            <strong>On hold.</strong> Their exam is paused after something was flagged; check the activity below. Their
            clock is stopped, and the time is given back when you release them.
          </p>
          <Button
            variant="primary"
            size="sm"
            icon="play"
            onClick={() => void onCommand({ type: "release_hold", key: s.key })}
          >
            Let them continue
          </Button>
        </div>
      )}
      {onCommand && s.rejoin_requested && (
        <div className="drawer__callout drawer__callout--warn">
          <p>
            <strong>Someone is trying to join as this student</strong> from a computer that isn't the one they started
            on, for example after switching laptops. Allow it only if you can see it's really them.
          </p>
          <Button size="sm" icon="debug-restart" onClick={() => void onCommand({ type: "allow_rejoin", key: s.key })}>
            Allow them to rejoin
          </Button>
        </div>
      )}

      <div className="drawer__tabs" role="tablist">
        {(
          [
            ["activity", "Activity"],
            ["answers", "Answers"],
            ["messages", unread > 0 ? `Messages (${unread})` : "Messages"],
          ] as const
        ).map(([t, label]) => (
          <button
            key={t}
            type="button"
            role="tab"
            aria-selected={tab === t}
            className={cx("editor__tab", tab === t && "editor__tab--on")}
            onClick={() => setTab(t)}
          >
            {label}
          </button>
        ))}
      </div>

      <div className="drawer__body">
        {!detail ? (
          <p className="muted">Loading…</p>
        ) : tab === "activity" ? (
          <Timeline entries={detail.timeline} />
        ) : tab === "answers" ? (
          <Answers
            questions={questions}
            detail={detail}
            onReplay={(questionId, questionLabel, file) =>
              setReplaying({ studentKey: s.key, studentName: s.name, questionId, questionLabel, file })
            }
          />
        ) : (
          <Messages
            detail={detail}
            readOnly={readOnly}
            reply={reply}
            onReplyChange={setReply}
            onSend={async () => {
              const text = reply.trim();
              if (!text) return;
              await onCommand?.({ type: "reply", key: s.key, text });
              setReply("");
            }}
          />
        )}
      </div>

      {onCommand && (
        <footer className="drawer__foot">
          {canExtend && (
            <div className="extend">
              <label className="muted small" htmlFor="extend-minutes">
                Extra time
              </label>
              <select
                id="extend-minutes"
                className="dk-input dk-select extend__select"
                value={extra}
                onChange={(e) => setExtra(Number(e.target.value))}
              >
                {[1, 5, 10, 15, 30, 60].map((m) => (
                  <option key={m} value={m}>
                    {m} min
                  </option>
                ))}
              </select>
              <label className="extend__remember small" title="Saved under Settings, Extra time">
                <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />
                Every exam
              </label>
              <Button
                size="sm"
                icon="add"
                onClick={async () => {
                  await onCommand({ type: "extend_time", key: s.key, minutes: extra });
                  if (remember) {
                    try {
                      const list = await instructorApi.accommodationsGet();
                      const others = list.filter(
                        (a) => a.student_id.toLowerCase() !== s.student_id.trim().toLowerCase(),
                      );
                      await instructorApi.accommodationsSet([
                        ...others,
                        { student_id: s.student_id, name: s.name, extra: { kind: "minutes", minutes: extra } },
                      ]);
                      toast(`${s.name} will get ${extra} extra minutes on every exam you host.`);
                    } catch (e) {
                      toast(`Couldn't save it for future exams: ${String(e)}`, "danger");
                    }
                  }
                }}
              >
                Give
              </Button>
            </div>
          )}
          {s.status !== "removed" && (
            <Button size="sm" variant="ghost" icon="person" onClick={() => setConfirmRemove(true)}>
              Remove…
            </Button>
          )}
        </footer>
      )}

      <ReplayDialog sessionId={sessionId} target={replaying} onClose={() => setReplaying(null)} />

      <Dialog
        open={confirmRemove}
        title={`Remove ${s.name}?`}
        onClose={() => setConfirmRemove(false)}
        footer={
          <>
            <Button onClick={() => setConfirmRemove(false)}>Cancel</Button>
            <Button
              variant="danger"
              onClick={() => {
                setConfirmRemove(false);
                void onCommand?.({ type: "remove", key: s.key });
              }}
            >
              Remove
            </Button>
          </>
        }
      >
        <p>
          They're disconnected and can't rejoin with this student ID. What they've answered so far stays in the results.
          Use this for someone who joined by mistake, or as the wrong person.
        </p>
      </Dialog>
    </aside>
  );
}

function clockTime(ms: number): string {
  return new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit", second: "2-digit" });
}

const LEVEL: Record<TimelineEntry["level"], { icon: string; className: string; label: string }> = {
  info: { icon: "info", className: "muted", label: "Info" },
  notice: { icon: "eye", className: "warn", label: "Notice" },
  flag: { icon: "warning", className: "danger", label: "Flag" },
};

function Timeline({ entries }: { entries: TimelineEntry[] }) {
  const [showInfo, setShowInfo] = useState(false);
  const infoCount = entries.filter((e) => e.level === "info").length;
  const shown = (showInfo ? entries : entries.filter((e) => e.level !== "info")).slice().reverse();
  return (
    <div>
      {infoCount > 0 && (
        <label className="timeline__filter small muted">
          <input type="checkbox" checked={showInfo} onChange={(e) => setShowInfo(e.target.checked)} />
          Show {pluralize(infoCount, "minor event")} (brief focus changes, notifications)
        </label>
      )}
      {shown.length === 0 ? (
        <p className="muted">Nothing worth your attention.</p>
      ) : (
        <ol className="timeline timeline--clock">
          {shown.map((e, i) => (
            <li key={i} className="timeline__item">
              <span className="mono muted timeline__time">{clockTime(e.at)}</span>
              <Icon name={LEVEL[e.level].icon} label={LEVEL[e.level].label} className={LEVEL[e.level].className} />
              <span>{e.summary}</span>
            </li>
          ))}
        </ol>
      )}
    </div>
  );
}

function Answers({
  questions,
  detail,
  onReplay,
}: {
  questions: QuestionSummary[];
  detail: StudentDetail;
  /** `file` is the code file, or "" for a written answer. */
  onReplay(questionId: string, questionLabel: string, file: string): void;
}) {
  if (questions.length === 0) return <p className="muted">No questions.</p>;
  // Numbered as in the exam and the results, even when pools leave some out.
  const given = questions.map((q, i) => ({ q, number: i + 1 })).filter(({ q }) => detail.questions.includes(q.id));
  const notGiven = questions.length - given.length;
  return (
    <>
      {notGiven > 0 && (
        <p className="muted small">
          {pluralize(notGiven, "question")} from question pools {notGiven === 1 ? "wasn't" : "weren't"} given to this
          student.
        </p>
      )}
      <ol className="answers">
        {given.map(({ q, number }) => {
          const a = detail.answers.find((x) => x.question_id === q.id)?.answer;
          const label = q.title ?? `Question ${number}`;
          return (
            <li key={q.id} className="answers__item">
              <div className="answers__q">
                <span className="answers__num">{number}</span>
                <span>{label}</span>
                {detail.summary.current_question === q.id && detail.summary.status === "working" && (
                  <Tag tone="accent">Viewing now</Tag>
                )}
              </div>
              <AnswerView answer={a} onReplay={(file) => onReplay(q.id, label, file)} />
            </li>
          );
        })}
      </ol>
    </>
  );
}

function AnswerView({ answer, onReplay }: { answer: Answer | undefined; onReplay(file: string): void }) {
  if (!answer) return <p className="muted small">Not answered</p>;
  switch (answer.type) {
    case "choice":
      return answer.selected.length === 0 ? (
        <p className="muted small">Not answered</p>
      ) : (
        <p>Chose {answer.selected.map((id) => id.toUpperCase()).join(", ")}</p>
      );
    case "boolean":
      return <p>{answer.value ? "True" : "False"}</p>;
    case "text":
      return answer.text.trim() ? (
        <>
          <p className="answers__text dk-selectable">{answer.text}</p>
          <ReplayButton label="Replay how this answer was written" onClick={() => onReplay("")} />
        </>
      ) : (
        <p className="muted small">Not answered</p>
      );
    case "code":
      return (
        <div>
          {answer.files.map((f) => (
            <div key={f.name} className="answers__file">
              <div className="replay-file">
                <span className="mono small muted">{f.name}</span>
                <ReplayButton label={`Replay how ${f.name} was written`} onClick={() => onReplay(f.name)} />
              </div>
              <pre className="answers__code dk-selectable">{f.content || " "}</pre>
            </div>
          ))}
        </div>
      );
  }
}

function Messages({
  detail,
  readOnly,
  reply,
  onReplyChange,
  onSend,
}: {
  detail: StudentDetail;
  readOnly: boolean;
  reply: string;
  onReplyChange(text: string): void;
  onSend(): Promise<void>;
}) {
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [detail.messages.length]);
  return (
    <div className="messages">
      {detail.messages.length === 0 ? (
        <p className="muted small">
          {readOnly
            ? "No messages."
            : "No messages. Students can ask you a question from the exam; you can also message them first."}
        </p>
      ) : (
        <ol className="messages__list">
          {detail.messages.map((m, i) => (
            <li key={i} className={cx("message", !m.from_student && "message--mine")}>
              <div className="message__meta muted small">
                {m.from_student ? detail.summary.name : "You"} · {clockTime(m.at)}
              </div>
              <div className="message__text dk-selectable">{m.text}</div>
            </li>
          ))}
        </ol>
      )}
      <div ref={end} />
      {!readOnly && (
        <form
          className="messages__reply"
          onSubmit={(e) => {
            e.preventDefault();
            void onSend();
          }}
        >
          <input
            className="dk-input"
            aria-label="Reply"
            placeholder="Reply privately…"
            value={reply}
            onChange={(e) => onReplyChange(e.target.value)}
          />
          <Button type="submit" size="sm" variant="primary" disabled={!reply.trim()}>
            Send
          </Button>
        </form>
      )}
    </div>
  );
}
