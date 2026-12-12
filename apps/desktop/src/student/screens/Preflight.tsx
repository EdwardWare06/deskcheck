import { useCallback, useEffect, useState } from "react";
import type { Preflight } from "@deskcheck/protocol";
import { Button, Icon, Progress, cx } from "@deskcheck/ui";
import { api } from "../tauri";

type Row = { ok: boolean; title: string; detail?: string };

function rows(p: Preflight): Row[] {
  const out: Row[] = [
    p.displays <= 1
      ? { ok: true, title: "One display" }
      : {
          ok: false,
          title: `${p.displays} displays connected`,
          detail: "Disconnect extra monitors and projectors. Only one display is allowed during an exam.",
        },
    p.blocked_apps.length === 0
      ? { ok: true, title: "No blocked apps running" }
      : {
          ok: false,
          title: `${p.blocked_apps.join(", ")} ${p.blocked_apps.length === 1 ? "is" : "are"} running`,
          detail:
            "Quit these apps completely (not just their windows). Screen sharing, chat and AI apps aren't allowed.",
        },
  ];
  if (p.remote_session) {
    out.push({
      ok: false,
      title: "Remote desktop session",
      detail: "Exams have to be taken on the computer in front of you, not through a remote connection.",
    });
  }
  out.push(
    p.lockdown_supported
      ? { ok: true, title: "Lockdown is supported on this computer" }
      : {
          ok: false,
          title: "Full lockdown isn't available on this system",
          detail: "You can still take exams here. Leaving the exam is recorded, but other apps can't be blocked.",
        },
  );
  return out;
}

/** The pre-exam checklist. Problems are listed with how to fix them. */
export function PreflightChecklist({
  blockedApps,
  onResult,
}: {
  blockedApps?: string[];
  onResult?(ready: boolean): void;
}) {
  const [result, setResult] = useState<Preflight | null>(null);
  const [checking, setChecking] = useState(false);

  const check = useCallback(async () => {
    setChecking(true);
    try {
      const p = await api.preflight(blockedApps);
      setResult(p);
      onResult?.(rows(p).every((r) => r.ok));
    } finally {
      setChecking(false);
    }
  }, [blockedApps, onResult]);

  useEffect(() => {
    void check();
  }, [check]);

  return (
    <div className="preflight">
      <div className="preflight__head">
        <h3 className="section-title">Computer check</h3>
        <Button variant="ghost" size="sm" icon="refresh" onClick={check} disabled={checking}>
          Check again
        </Button>
      </div>
      {!result ? (
        <Progress label="Checking this computer" />
      ) : (
        <ul className="preflight__list">
          {rows(result).map((r) => (
            <li key={r.title} className={cx("preflight__row", !r.ok && "preflight__row--problem")}>
              <Icon name={r.ok ? "pass-filled" : "warning"} />
              <div>
                <div>{r.title}</div>
                {r.detail && <div className="muted small">{r.detail}</div>}
              </div>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
