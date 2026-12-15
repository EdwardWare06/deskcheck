import { Icon, formatCountdown, pluralize } from "@deskcheck/ui";
import { formatJoinCode } from "../../student/joinCode";
import { environmentResource, useResource } from "../data";
import { useCountdown, useWorkspace, type LiveStatus } from "../workspace";

const PHASE = { lobby: "Waiting room", running: "In progress", paused: "Paused", ended: "Ended" } as const;

/** One line at the bottom: the live session if there is one, else this computer's address. */
export function StatusBar({ live }: { live: LiveStatus | null }) {
  const env = useResource(environmentResource);
  return (
    <footer className="statusbar">
      {live ? <LiveSegment live={live} /> : <span className="statusbar__item muted">No exam live</span>}
      <span className="statusbar__spacer" />
      {env.data && (
        <span className="statusbar__item" title="Students on the same network connect to this address">
          <Icon name="radio-tower" />
          {env.data.lan_addresses[0] ? `${env.data.lan_addresses[0]}:${env.data.port}` : "Not on a network"}
        </span>
      )}
    </footer>
  );
}

function LiveSegment({ live }: { live: LiveStatus }) {
  const w = useWorkspace();
  const clock = useCountdown(live.remainingMs, live.reportedAt, live.phase === "running");
  return (
    <button type="button" className="statusbar__item statusbar__live" onClick={w.openLive}>
      <span className={live.phase === "ended" ? "live-dot live-dot--ended" : "live-dot"} aria-hidden />
      <span>{PHASE[live.phase]}</span>
      <span className="mono">{formatJoinCode(live.joinCode)}</span>
      {live.phase !== "lobby" && live.phase !== "ended" && clock !== undefined && (
        <span className="mono">{formatCountdown(clock)}</span>
      )}
      <span>
        {live.phase === "lobby"
          ? `${pluralize(live.students, "student")} waiting`
          : `${live.submitted}/${live.students} submitted`}
      </span>
      {live.attention > 0 && (
        <span className="statusbar__attention">
          <Icon name="bell-dot" /> {pluralize(live.attention, "student needs", "students need")} you
        </span>
      )}
    </button>
  );
}
