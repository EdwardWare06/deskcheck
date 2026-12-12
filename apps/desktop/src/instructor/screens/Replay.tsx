import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { EditReplay, ReplayAway, ReplayStep } from "@deskcheck/protocol";
import { languageForFence, monaco, useColorizeVersion } from "@deskcheck/exam-ui";
import { Banner, Button, Dialog, Icon, Progress, cx, pluralize } from "@deskcheck/ui";
import { instructorApi } from "../api";
import "../replay.css";

/** What to replay: one student's answer to one question (one file of it, for code). */
export type ReplayTarget = {
  studentKey: string;
  studentName: string;
  questionId: string;
  /** "Question 3" or its title, for the dialog's title. */
  questionLabel: string;
  /** The code file, or "" for a written answer. */
  file: string;
};

const SPEEDS = [1, 2, 5, 10, 20] as const;
/** During playback, a longer pause (on the student's clock) is cut to this. */
const MAX_PAUSE_MS = 2_000;
/** Text is kept every this many steps, so scrubbing never replays more than this. */
const CHECKPOINT_EVERY = 200;

/**
 * Play back how a student wrote an answer: the instructor scrubs or plays
 * the edits the student's editor recorded, with the moments the exam lost
 * focus and the text that appeared all at once marked on the timeline.
 * Only the instructor ever sees this, like the activity log.
 */
export function ReplayDialog({
  sessionId,
  target,
  onClose,
}: {
  sessionId: string;
  target: ReplayTarget | null;
  onClose(): void;
}) {
  const [state, setState] = useState<
    { kind: "loading" } | { kind: "ready"; replay: EditReplay | null } | { kind: "failed"; message: string }
  >({ kind: "loading" });

  useEffect(() => {
    if (!target) return;
    let cancelled = false;
    setState({ kind: "loading" });
    instructorApi.sessionReplay(sessionId, target.studentKey, target.questionId, target.file).then(
      (replay) => !cancelled && setState({ kind: "ready", replay }),
      (e: unknown) => !cancelled && setState({ kind: "failed", message: String(e) }),
    );
    return () => {
      cancelled = true;
    };
  }, [sessionId, target]);

  const title = target
    ? `${target.studentName} · ${target.questionLabel}${target.file ? ` · ${target.file}` : ""}`
    : "";

  return (
    <Dialog open={target !== null} title={`Replay: ${title}`} width={900} onClose={onClose}>
      {state.kind === "loading" ? (
        <Progress label="Loading the edit history" />
      ) : state.kind === "failed" ? (
        <Banner tone="danger" title="Couldn't load the edit history">
          {state.message}
        </Banner>
      ) : !state.replay || state.replay.steps.length === 0 ? (
        <p className="muted">Nothing was typed in this answer.</p>
      ) : (
        <ReplayPlayer key={`${target?.studentKey}/${target?.questionId}/${target?.file}`} replay={state.replay} />
      )}
    </Dialog>
  );
}

/** Apply one step. Offsets are UTF-16 code units, the same as JavaScript strings. */
function applyStep(text: string, step: ReplayStep): string {
  return text.slice(0, step.offset) + step.text + text.slice(step.offset + step.deleted);
}

/** The text after the first `position` steps, from the nearest checkpoint. */
function useTextAt(replay: EditReplay): (position: number) => string {
  const checkpoints = useMemo(() => {
    const out = [replay.initial];
    let text = replay.initial;
    replay.steps.forEach((step, i) => {
      text = applyStep(text, step);
      if ((i + 1) % CHECKPOINT_EVERY === 0) out.push(text);
    });
    return out;
  }, [replay]);
  return useCallback(
    (position: number) => {
      const base = Math.floor(position / CHECKPOINT_EVERY);
      let text = checkpoints[base] ?? replay.initial;
      for (let i = base * CHECKPOINT_EVERY; i < position; i++) text = applyStep(text, replay.steps[i]!);
      return text;
    },
    [checkpoints, replay],
  );
}

type Marker = {
  /** Timeline position: the number of steps applied. */
  position: number;
  kind: "away" | "large" | "saved";
  tone: "info" | "warn" | "danger" | "muted";
  label: string;
};

/** How many steps had happened by `at`: where something at that time sits on the timeline. */
function positionAt(steps: ReplayStep[], at: number): number {
  let lo = 0;
  let hi = steps.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (steps[mid]!.at <= at) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

function seconds(ms: number): string {
  return ms < 60_000 ? `${(ms / 1000).toFixed(ms < 10_000 ? 1 : 0)} s` : `${Math.round(ms / 60_000)} min`;
}

function markersOf(replay: EditReplay): Marker[] {
  const out: Marker[] = [];
  replay.steps.forEach((s, i) => {
    if (s.large) {
      out.push({
        position: i + 1,
        kind: "large",
        tone: "danger",
        label: `${pluralize(s.text.length, "character")} appeared at once`,
      });
    } else if (s.source === "saved_answer" && replay.edits_recorded) {
      out.push({ position: i + 1, kind: "saved", tone: "muted", label: "Jumped to the answer the student saved" });
    }
  });
  for (const a of replay.away) {
    out.push({
      position: positionAt(replay.steps, a.at),
      kind: "away",
      tone: a.level === "flag" ? "danger" : a.level === "notice" ? "warn" : "info",
      label: awayLabel(a),
    });
  }
  return out;
}

function awayLabel(a: ReplayAway): string {
  return `Left the exam for ${seconds(a.duration_ms)}: ${a.summary}`;
}

function quoted(text: string): string {
  const shown = text.replace(/\n/g, "↵").replace(/\t/g, "⇥");
  return `“${shown.length > 40 ? `${shown.slice(0, 39)}…` : shown}”`;
}

function describe(step: ReplayStep, editsRecorded: boolean): string {
  switch (step.source) {
    case "saved_answer":
      return editsRecorded ? "Jumped to the answer the student saved" : "A version the student saved";
    case "internal_paste":
      return `Pasted ${pluralize(step.text.length, "character")} copied inside the exam`;
    case "suggestion":
      return `Accepted a suggestion: ${quoted(step.text)}`;
    case "editor":
      return `Inserted by the editor: ${quoted(step.text)}`;
    case "typed":
      if (step.large) return `${pluralize(step.text.length, "character")} appeared at once`;
      if (step.text === "") return `Deleted ${pluralize(step.deleted, "character")}`;
      return step.deleted > 0
        ? `Replaced ${pluralize(step.deleted, "character")} with ${quoted(step.text)}`
        : `Typed ${quoted(step.text)}`;
  }
}

function clockTime(ms: number): string {
  return new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit", second: "2-digit" });
}

function ReplayPlayer({ replay }: { replay: EditReplay }) {
  const steps = replay.steps;
  const count = steps.length;
  const [position, setPosition] = useState(count);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState<(typeof SPEEDS)[number]>(5);
  const textAt = useTextAt(replay);
  const text = useMemo(() => textAt(position), [textAt, position]);
  const markers = useMemo(() => markersOf(replay), [replay]);
  const step = position > 0 ? steps[position - 1] : undefined;

  // Playback runs on the student's clock, scaled by the speed.
  const clock = useRef({ position, studentTime: 0, frameAt: 0 });
  clock.current.position = position;
  useEffect(() => {
    if (!playing) return;
    const c = clock.current;
    c.studentTime = c.position > 0 ? steps[c.position - 1]!.at : steps[0]!.at;
    c.frameAt = performance.now();
    let frame = 0;
    const tick = (now: number) => {
      c.studentTime += (now - c.frameAt) * speed;
      c.frameAt = now;
      const next = steps[c.position];
      if (next && next.at - c.studentTime > MAX_PAUSE_MS) c.studentTime = next.at - MAX_PAUSE_MS;
      let p = c.position;
      while (p < count && steps[p]!.at <= c.studentTime) p++;
      if (p !== c.position) {
        c.position = p;
        setPosition(p);
      }
      if (p >= count) {
        setPlaying(false);
        return;
      }
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [playing, speed, steps, count]);

  const scrubTo = (p: number) => {
    setPlaying(false);
    setPosition(Math.max(0, Math.min(count, p)));
  };

  const resyncs = steps.filter((s) => s.source === "saved_answer").length;
  const large = markers.filter((m) => m.kind === "large").length;
  const away = markers.filter((m) => m.kind === "away" && m.tone !== "info");
  const awayTone = away.some((m) => m.tone === "danger") ? "danger" : "warn";

  return (
    <div className="replay">
      {!replay.edits_recorded ? (
        <p className="muted small replay__note">
          Individual keystrokes weren't recorded for this answer, so the replay steps through each version the student
          saved, a few seconds apart.
        </p>
      ) : (
        resyncs > 0 && (
          <p className="muted small replay__note">
            {resyncs === 1 ? "Once" : `${resyncs} times`}, the recorded keystrokes didn't add up to the answer the
            student saved; the replay jumps to the saved answer there.
          </p>
        )
      )}

      <ReplayText
        text={text}
        language={replay.language}
        changedAt={step ? step.offset + step.text.length : 0}
        changed={step && step.text.length > 0 ? { offset: step.offset, length: step.text.length } : null}
      />

      <div className="replay__timeline">
        <div className="replay__markers" aria-label="Marked moments">
          {markers.map((m, i) => (
            <button
              key={i}
              type="button"
              className={cx("replay__marker", `replay__marker--${m.kind}`, `replay__marker--${m.tone}`)}
              style={{ left: `${(m.position / count) * 100}%` }}
              title={m.label}
              aria-label={m.label}
              onClick={() => scrubTo(m.position)}
            />
          ))}
        </div>
        <input
          type="range"
          className="replay__slider"
          min={0}
          max={count}
          step={1}
          value={position}
          aria-label="Replay position"
          aria-valuetext={`Step ${position} of ${count}`}
          onChange={(e) => scrubTo(Number(e.target.value))}
        />
      </div>

      <div className="replay__controls">
        <Button
          size="sm"
          variant="primary"
          icon={playing ? "debug-pause" : "play"}
          onClick={() => {
            if (!playing && position >= count) setPosition(0);
            setPlaying(!playing);
          }}
        >
          {playing ? "Pause" : position >= count ? "Play from start" : "Play"}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          iconOnly
          icon="chevron-left"
          aria-label="Previous step"
          disabled={position === 0}
          onClick={() => scrubTo(position - 1)}
        />
        <Button
          size="sm"
          variant="ghost"
          iconOnly
          icon="chevron-right"
          aria-label="Next step"
          disabled={position >= count}
          onClick={() => scrubTo(position + 1)}
        />
        <label className="replay__speed small muted">
          Speed
          <select
            className="dk-input dk-select"
            value={speed}
            onChange={(e) => setSpeed(Number(e.target.value) as (typeof SPEEDS)[number])}
          >
            {SPEEDS.map((s) => (
              <option key={s} value={s}>
                {s}×
              </option>
            ))}
          </select>
        </label>
        <span className="replay__where small">
          <span className="mono">
            {position} / {count}
          </span>
          {step && (
            <>
              <span className="muted mono">{clockTime(step.at)}</span>
              <span className={cx(step.large && "danger")}>{describe(step, replay.edits_recorded)}</span>
            </>
          )}
          {!step && <span className="muted">The starting text</span>}
        </span>
      </div>

      <div className="replay__legend small muted">
        {large > 0 && (
          <span>
            <span className="replay__key replay__key--large" /> {pluralize(large, "large insertion")}
          </span>
        )}
        {away.length > 0 && (
          <span>
            <span className={`replay__key replay__key--away replay__key--${awayTone}`} /> Left the exam{" "}
            {away.length === 1 ? "once" : `${away.length} times`} with this question open
          </span>
        )}
        <span>Playback shortens pauses to {MAX_PAUSE_MS / 1000} seconds.</span>
      </div>
    </div>
  );
}

/**
 * The text at the current step, read-only: highlighted for code, plain for a
 * written answer, with the latest change kept in view.
 */
function ReplayText({
  text,
  language,
  changedAt,
  changed,
}: {
  text: string;
  language?: string;
  /** Offset just after the latest change, to keep in view. */
  changedAt: number;
  /** The text the latest step inserted, highlighted in written answers. */
  changed: { offset: number; length: number } | null;
}) {
  const lang = useMemo(() => (language ? languageForFence(language) : null), [language]);
  const html = useColorized(text, lang);
  const ref = useRef<HTMLPreElement>(null);

  // Keep the line with the latest change visible.
  useLayoutEffect(() => {
    const pre = ref.current;
    if (!pre) return;
    const mark = pre.querySelector<HTMLElement>(".replay__changed");
    if (mark) {
      mark.scrollIntoView({ block: "nearest" });
      return;
    }
    const line = text.slice(0, changedAt).split("\n").length - 1;
    const lineHeight = parseFloat(getComputedStyle(pre).lineHeight) || 20;
    const padding = parseFloat(getComputedStyle(pre).paddingTop) || 0;
    const top = padding + line * lineHeight;
    if (top < pre.scrollTop) pre.scrollTop = Math.max(0, top - lineHeight * 2);
    else if (top + lineHeight > pre.scrollTop + pre.clientHeight)
      pre.scrollTop = top - pre.clientHeight + lineHeight * 3;
  }, [text, changedAt, html]);

  if (text === "") {
    return (
      <pre ref={ref} className="replay__text replay__text--empty">
        Empty
      </pre>
    );
  }
  if (language === undefined) {
    return (
      <pre ref={ref} className="replay__text replay__text--prose dk-selectable">
        {changed ? (
          <>
            {text.slice(0, changed.offset)}
            <mark className="replay__changed">{text.slice(changed.offset, changed.offset + changed.length)}</mark>
            {text.slice(changed.offset + changed.length)}
          </>
        ) : (
          text
        )}
      </pre>
    );
  }
  return html ? (
    <pre ref={ref} className="replay__text dk-selectable" dangerouslySetInnerHTML={{ __html: html }} />
  ) : (
    <pre ref={ref} className="replay__text dk-selectable">
      {text}
    </pre>
  );
}

/**
 * Highlighted HTML for `text`. Playback can change the text every frame and
 * highlighting is asynchronous, so only one runs at a time; when it finishes
 * it starts again if the text moved on. The HTML can lag the text by a frame.
 */
function useColorized(text: string, lang: string | null): string | null {
  const theme = useColorizeVersion();
  const [html, setHtml] = useState<string | null>(null);
  const wanted = useRef({ text, lang, theme });
  wanted.current = { text, lang, theme };
  const busy = useRef(false);
  const alive = useRef(true);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  useEffect(() => {
    if (!lang) {
      setHtml(null);
      return;
    }
    if (busy.current) return;
    const run = () => {
      const job = wanted.current;
      if (!job.lang) return;
      busy.current = true;
      monaco.editor.colorize(job.text, job.lang, { tabSize: 4 }).then(
        (h) => {
          busy.current = false;
          if (!alive.current) return;
          setHtml(h);
          const now = wanted.current;
          if (now.text !== job.text || now.lang !== job.lang || now.theme !== job.theme) run();
        },
        () => {
          // Leave the plain text showing.
          busy.current = false;
        },
      );
    };
    run();
  }, [text, lang, theme]);

  return html;
}

/** A small button that opens the replay. */
export function ReplayButton({ onClick, label }: { onClick(): void; label: string }) {
  return (
    <button type="button" className="replay-open" onClick={onClick} aria-label={label} title={label}>
      <Icon name="history" /> Replay
    </button>
  );
}
