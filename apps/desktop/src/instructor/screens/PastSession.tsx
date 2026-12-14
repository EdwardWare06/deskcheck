import { useCallback, useEffect, useRef, useState } from "react";
import type { SessionRecord, SessionSnapshot } from "@deskcheck/protocol";
import { Banner, Button, Progress } from "@deskcheck/ui";
import { instructorApi } from "../api";
import { formatDateTime, useWorkspace } from "../workspace";
import { Results } from "./Results";
import { StudentDrawer } from "./StudentDrawer";
import { useRowStepping } from "./rowKeys";
import { MakeupDialog } from "./MakeupDialog";

/** A session that isn't running: its results and each student's record, read-only. */
export function PastSession({ record }: { record: SessionRecord }) {
  const w = useWorkspace();
  const [snap, setSnap] = useState<SessionSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const mainRef = useRef<HTMLDivElement>(null);
  const [makeup, setMakeup] = useState(false);
  useRowStepping(mainRef, selected, setSelected);

  useEffect(() => {
    instructorApi.sessionSnapshot(record.id).then(setSnap, (e) => setError(String(e)));
  }, [record.id]);

  const fetchResults = useCallback(() => instructorApi.sessionResults(record.id), [record.id]);
  const loadDetail = useCallback((key: string) => instructorApi.sessionDetail(record.id, key), [record.id]);

  if (error) {
    return (
      <div className="page-narrow">
        <Banner tone="danger" title="Couldn't open the session">
          {error}
        </Banner>
      </div>
    );
  }
  if (!snap) return <Progress label="Opening the session" />;

  const student = snap.students.find((s) => s.key === selected) ?? null;
  const stats = record.stats;

  return (
    <div className="past">
      <div className="past__main" ref={mainRef}>
        <header className="past__head">
          <div>
            <div className="dk-kicker">
              {record.course ?? "Session"}
              {record.makeup_of ? " · Makeup" : ""}
            </div>
            <h1 className="dk-page-title">{record.exam_title}</h1>
            <p className="muted">
              Hosted {formatDateTime(record.created_at)} by {record.instructor}
              {stats?.started_at
                ? ` · started ${new Date(stats.started_at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}`
                : ""}
            </p>
          </div>
          {record.closed && (
            <Button icon="calendar" disabled={w.live !== null} onClick={() => setMakeup(true)}>
              Host a makeup…
            </Button>
          )}
          {!record.closed && (
            <Button
              variant="primary"
              icon="debug-restart"
              disabled={w.live !== null}
              onClick={() => w.resumeSession(record)}
            >
              Resume hosting
            </Button>
          )}
        </header>
        {!record.closed && snap.phase !== "ended" && (
          <Banner tone="warn" title="This session was stopped without closing it">
            Resume it to let students reconnect with the same code; they keep their answers
            {snap.phase === "running" ? ", and the clock has kept running" : ""}.
          </Banner>
        )}
        <Results
          sessionId={record.id}
          fetch={fetchResults}
          selected={selected}
          onSelect={setSelected}
          onGrade={(q) => w.gradeSession(record.id, record.exam_title, q)}
        />
      </div>
      <MakeupDialog record={record} snap={snap} open={makeup} onClose={() => setMakeup(false)} />
      {student && (
        <StudentDrawer
          key={student.key}
          student={student}
          questions={snap.questions}
          phase={snap.phase}
          version={0}
          sessionId={record.id}
          load={loadDetail}
          onClose={() => setSelected(null)}
        />
      )}
    </div>
  );
}
