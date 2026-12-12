import { useEffect, useRef, useState } from "react";
import { Icon, cx, formatCountdown } from "@deskcheck/ui";

const ANNOUNCE_AT_MINUTES = [10, 5, 1];

/**
 * The exam clock. Turns amber at five minutes and red at one, and announces
 * those moments to screen readers (the visual countdown itself is not
 * announced every second).
 */
export function Timer({ remaining }: { remaining: () => number | null }) {
  const [ms, setMs] = useState(remaining);
  const [announcement, setAnnouncement] = useState("");
  const announced = useRef(new Set<number>());

  useEffect(() => {
    const tick = () => {
      const r = remaining();
      setMs(r);
      if (r === null) return;
      for (const m of ANNOUNCE_AT_MINUTES) {
        if (r <= m * 60_000 && r > m * 60_000 - 5_000 && !announced.current.has(m)) {
          announced.current.add(m);
          setAnnouncement(`${m} ${m === 1 ? "minute" : "minutes"} remaining`);
        }
      }
    };
    tick();
    const id = window.setInterval(tick, 250);
    return () => window.clearInterval(id);
  }, [remaining]);

  if (ms === null) return null;
  const tone = ms <= 60_000 ? "danger" : ms <= 5 * 60_000 ? "warn" : null;

  return (
    <div className={cx("dk-timer", tone && `dk-timer--${tone}`)} title="Time remaining">
      <Icon name="clock" />
      <span className="dk-timer__value">{formatCountdown(ms)}</span>
      <span className="dk-visually-hidden" aria-live="assertive">
        {announcement}
      </span>
    </div>
  );
}
