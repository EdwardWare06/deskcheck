import { Fragment, useEffect, useState } from "react";
import type { ExamStats, QuestionStats, ResultsTable } from "@deskcheck/protocol";
import { TYPE_LABELS } from "@deskcheck/exam-ui";
import { Banner, Button, Icon, Progress, Tag, cx } from "@deskcheck/ui";
import { instructorApi } from "../api";
import { formatPoints } from "../workspace";
import "./stats.css";

const pct = (n: number) => `${Math.round(n)}%`;

/** Plain-language reading of the discrimination figure. */
function discriminationLabel(d: number): { text: string; tone: "ok" | "warn" | "danger" | undefined } {
  if (d < 0) return { text: "Backwards", tone: "danger" };
  if (d < 0.15) return { text: "Weak", tone: "warn" };
  if (d < 0.3) return { text: "Fair", tone: undefined };
  return { text: "Good", tone: "ok" };
}

/** Things worth a second look, most serious first. */
export function questionWarnings(q: QuestionStats): string[] {
  const out: string[] = [];
  if (q.discrimination !== undefined && q.discrimination < 0) {
    out.push("Students who did well overall did worse on this question. Check the answer key and the wording.");
  }
  const right = q.options.filter((o) => o.correct);
  const topWrong = q.options.filter((o) => !o.correct).sort((a, b) => b.count - a.count)[0];
  if (topWrong && right.length > 0 && topWrong.count > Math.max(...right.map((o) => o.count))) {
    out.push(`More students chose “${topWrong.text}” than the correct answer.`);
  }
  if (q.mean !== undefined && q.points > 0 && q.graded >= 3 && q.mean / q.points < 0.4) {
    out.push("Most students lost most of the points.");
  }
  if (q.given > 0 && q.answered / q.given < 0.8) {
    out.push(`${q.given - q.answered} of ${q.given} students left it blank.`);
  }
  return out;
}

export function QuestionStatsView({
  sessionId,
  table,
  onGrade,
}: {
  sessionId: string;
  table: ResultsTable;
  onGrade?: (questionId?: string) => void;
}) {
  const [stats, setStats] = useState<ExamStats | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(null);

  // The results table reloads when grades change; the statistics follow it.
  useEffect(() => {
    let stale = false;
    instructorApi.sessionStats(sessionId).then(
      (s) => !stale && setStats(s),
      (e) => !stale && setError(String(e)),
    );
    return () => {
      stale = true;
    };
  }, [sessionId, table]);

  if (error) {
    return (
      <Banner tone="danger" title="Couldn't work out the statistics">
        {error}
      </Banner>
    );
  }
  if (!stats) return <Progress label="Working out the statistics" />;

  const s = stats.scores;
  const most = Math.max(1, ...stats.histogram);

  return (
    <div className="stats">
      <div className="stats__top">
        <div className="stats__figures">
          <Figure label="Average" value={s ? pct(s.mean) : "–"} />
          <Figure label="Median" value={s ? pct(s.median) : "–"} />
          <Figure label="Lowest – highest" value={s ? `${pct(s.min)} – ${pct(s.max)}` : "–"} />
          <Figure label="Spread (std. dev.)" value={s ? `${s.std_dev.toFixed(1)} pts` : "–"} />
        </div>
        <figure className="stats__hist" aria-label="How many students scored in each range">
          <div className="stats__bars">
            {stats.histogram.map((n, i) => (
              <div
                key={i}
                className="stats__bar"
                title={`${i * 10}–${i === 9 ? 100 : i * 10 + 9}%: ${n} ${n === 1 ? "student" : "students"}`}
              >
                <span className="stats__bar-n">{n > 0 ? n : ""}</span>
                <span className="stats__bar-fill" style={{ height: `${(n / most) * 100}%` }} />
              </div>
            ))}
          </div>
          <figcaption className="stats__axis muted small">
            <span>0%</span>
            <span>50%</span>
            <span>100%</span>
          </figcaption>
        </figure>
      </div>
      <p className="muted small">
        {stats.fully_graded === stats.students
          ? `Scores of all ${stats.students} students, as a percentage of their exam.`
          : `Scores of the ${stats.fully_graded} of ${stats.students} students whose answers all have points. Grade the rest to include them.`}
      </p>

      <table className="data-table stats__table">
        <thead>
          <tr>
            <th scope="col">Question</th>
            <th scope="col" className="num">
              Average
            </th>
            <th scope="col" className="num">
              Full points
            </th>
            <th scope="col" className="num">
              Zero
            </th>
            <th scope="col" title="Whether students who did well overall also did well on this question">
              Separates strong and weak
            </th>
            <th />
          </tr>
        </thead>
        <tbody>
          {stats.questions.map((q, i) => {
            const warnings = questionWarnings(q);
            const expandable = q.options.length > 0 || q.answers.length > 0 || warnings.length > 0;
            const isOpen = open === q.question_id;
            const d = q.discrimination !== undefined ? discriminationLabel(q.discrimination) : null;
            return (
              <Fragment key={q.question_id}>
                <tr className={cx(expandable && "stats__row", isOpen && "stats__row--open")}>
                  <td>
                    <button
                      className="stats__q"
                      disabled={!expandable}
                      aria-expanded={expandable ? isOpen : undefined}
                      onClick={() => setOpen(isOpen ? null : q.question_id)}
                    >
                      {expandable && <Icon name={isOpen ? "chevron-down" : "chevron-right"} />}
                      <span>
                        <strong>Q{i + 1}</strong> {q.title ?? ""}
                        <span className="muted small">
                          {" "}
                          · {TYPE_LABELS[q.kind as keyof typeof TYPE_LABELS] ?? q.kind}
                          {q.given < stats.students ? ` · given to ${q.given}` : ""}
                        </span>
                      </span>
                      {warnings.length > 0 && <Icon name="warning" className="stats__warn" label="Worth a look" />}
                    </button>
                  </td>
                  <td className="num mono">
                    {q.mean !== undefined ? (
                      <>
                        {formatPoints(Math.round(q.mean * 10) / 10)}
                        <span className="muted"> / {formatPoints(q.points)}</span>
                        <span className="stats__meter" aria-hidden>
                          <span style={{ width: `${q.points ? (q.mean / q.points) * 100 : 0}%` }} />
                        </span>
                      </>
                    ) : (
                      <span className="muted">not graded</span>
                    )}
                  </td>
                  <td className="num mono">{q.graded ? pct((q.full_credit / q.graded) * 100) : "–"}</td>
                  <td className="num mono">{q.graded ? pct((q.zero / q.graded) * 100) : "–"}</td>
                  <td>
                    {d ? (
                      <Tag tone={d.tone}>{d.text}</Tag>
                    ) : (
                      <span className="muted small" title="Needs at least 5 fully graded students who were given it">
                        Too few students
                      </span>
                    )}
                  </td>
                  <td className="num">
                    {onGrade && (
                      <Button size="sm" variant="ghost" onClick={() => onGrade(q.question_id)}>
                        Grade
                      </Button>
                    )}
                  </td>
                </tr>
                {isOpen && (
                  <tr className="stats__detail">
                    <td colSpan={6}>
                      {warnings.map((w) => (
                        <p key={w} className="stats__warning small">
                          <Icon name="warning" /> {w}
                        </p>
                      ))}
                      {q.options.length > 0 && <Options q={q} />}
                      {q.answers.length > 0 && (
                        <>
                          <div className="dk-kicker">Most common answers</div>
                          <ol className="stats__answers">
                            {q.answers.map((a) => (
                              <li key={a.text}>
                                <span className="mono">{a.text}</span>
                                <span className="muted small"> · {a.count}</span>
                              </li>
                            ))}
                          </ol>
                        </>
                      )}
                    </td>
                  </tr>
                )}
              </Fragment>
            );
          })}
        </tbody>
      </table>
      <p className="muted small">
        “Separates strong and weak” compares each question with the rest of the exam. Backwards usually means a wrong
        answer key or a misleading question.
      </p>
    </div>
  );
}

function Figure({ label, value }: { label: string; value: string }) {
  return (
    <div className="stats__figure">
      <div className="dk-kicker">{label}</div>
      <div className="stats__value mono">{value}</div>
    </div>
  );
}

function Options({ q }: { q: QuestionStats }) {
  const total = Math.max(1, q.answered);
  return (
    <ul className="stats__options">
      {q.options.map((o) => (
        <li key={o.id} className={cx("stats__option", o.correct && "stats__option--right")}>
          <span className="stats__option-text">
            {o.correct ? <Icon name="pass-filled" label="Correct" /> : <Icon name="circle-large" />}
            {o.text}
          </span>
          <span className="stats__meter stats__meter--wide" aria-hidden>
            <span style={{ width: `${(o.count / total) * 100}%` }} />
          </span>
          <span className="mono small">
            {o.count} <span className="muted">({pct((o.count / total) * 100)})</span>
          </span>
        </li>
      ))}
    </ul>
  );
}
