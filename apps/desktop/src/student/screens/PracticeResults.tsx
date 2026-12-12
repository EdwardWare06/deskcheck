import type { GradeOutcome, Level, PracticeResults } from "@deskcheck/protocol";
import { Button, Icon, Tag } from "@deskcheck/ui";
import { ReceiptCard } from "./Receipt";

function outcomeCell(o: GradeOutcome, max: number) {
  switch (o.status) {
    case "graded": {
      const full = o.points >= o.max_points;
      const none = o.points === 0;
      return (
        <span className="result-outcome">
          <Icon
            name={full ? "pass-filled" : none ? "error" : "circle-large-filled"}
            className={full ? "ok" : none ? "danger" : "warn"}
          />
          <span className="mono">
            {o.points}/{o.max_points}
          </span>
          <span className="muted">{o.detail}</span>
        </span>
      );
    }
    case "needs_runner":
      return (
        <span className="result-outcome muted">
          <Icon name="beaker" /> Graded by running tests ({max} pts)
        </span>
      );
    case "manual":
      return (
        <span className="result-outcome muted">
          <Icon name="person" /> Graded by your instructor ({max} pts)
        </span>
      );
  }
}

const LEVEL_TAG: Record<Level, { tone?: "warn" | "danger"; text: string }> = {
  info: { text: "Info" },
  notice: { tone: "warn", text: "Notice" },
  flag: { tone: "danger", text: "Flag" },
};

function clock(at: number, start: number): string {
  const s = Math.max(0, Math.round((at - start) / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export function PracticeResultsScreen({
  results,
  startedAt,
  onHome,
  onAgain,
  homeLabel = "Back to start",
  againLabel = "Practice again",
  showActivity = false,
}: {
  results: PracticeResults;
  startedAt: number;
  onHome(): void;
  onAgain(): void;
  homeLabel?: string;
  againLabel?: string;
  /** The activity log. Only for an instructor previewing their own exam; students never see it. */
  showActivity?: boolean;
}) {
  const flagged = results.timeline.filter((t) => t.level !== "info").length;
  const share = results.auto_max > 0 ? results.points / results.auto_max : 0;
  const graded = results.questions.filter((q) => q.outcome.status === "graded").length;

  return (
    <div className="page-wide">
      <header className="screen-head">
        <div className="dk-kicker">Practice</div>
        <h1 className="page-title">Your results</h1>
      </header>

      <section className="dk-card score-card">
        <div className="score-card__number">
          <span className="score-card__points">{results.points}</span>
          <span className="score-card__max">/ {results.auto_max}</span>
        </div>
        <div className="score-card__text">
          <div className="dk-progressbar score-card__bar" aria-hidden>
            <span style={{ width: `${share * 100}%` }} />
          </div>
          <p>
            Points on the {graded} questions graded automatically. The other {results.total_max - results.auto_max}{" "}
            points come from running hidden tests on your code, or from your instructor.
          </p>
        </div>
      </section>

      <div className="split">
        <section className="dk-card split__main">
          <div className="dk-card__head">
            <span className="dk-card__title">
              <Icon name="list-ordered" />
              By question
            </span>
          </div>
          <table className="results-table">
            <tbody>
              {results.questions.map((q) => (
                <tr key={q.id}>
                  <td className="mono muted">{q.number}</td>
                  <td>{q.title ?? `Question ${q.number}`}</td>
                  <td>{outcomeCell(q.outcome, q.max_points)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
        <aside className="split__side">
          <section className="dk-card home__card">
            <h2 className="section-title">Submission receipt</h2>
            <ReceiptCard receipt={results.receipt} />
            <p className="muted small">In a real exam, the same fingerprint appears on your instructor's screen.</p>
          </section>
          <div className="page-actions page-actions--stack">
            <Button variant="primary" block onClick={onAgain}>
              {againLabel}
            </Button>
            <Button block onClick={onHome}>
              {homeLabel}
            </Button>
          </div>
        </aside>
      </div>

      {showActivity && (
        <section className="dk-card home__card">
          <h2 className="section-title">Activity log</h2>
          <p className="muted small">
            What your dashboard would show for this attempt. Students never see this, during the exam or after it.
          </p>
          {results.timeline.length === 0 ? (
            <div className="timeline-empty">
              <Icon name="pass" /> Nothing was recorded during this attempt.
            </div>
          ) : (
            <ol className="timeline">
              {results.timeline.map((t, i) => (
                <li key={i} className="timeline__item">
                  <span className="mono muted timeline__time">{clock(t.at, startedAt)}</span>
                  <Tag tone={LEVEL_TAG[t.level].tone}>{LEVEL_TAG[t.level].text}</Tag>
                  <span>{t.summary}</span>
                </li>
              ))}
            </ol>
          )}
          {flagged > 0 && (
            <p className="muted small">
              {flagged} {flagged === 1 ? "item" : "items"} would be highlighted on your dashboard.
            </p>
          )}
        </section>
      )}
    </div>
  );
}
