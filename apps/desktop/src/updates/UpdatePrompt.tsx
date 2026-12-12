import { useEffect } from "react";
import { Button, Icon, cx } from "@deskcheck/ui";
import { promptView, type PromptAction } from "./model";
import { closeUpdateMessage, dismissUpdate, downloadAndInstall, restartToUpdate, useUpdates } from "./updater";
import "./UpdatePrompt.css";

const ICONS = { info: "cloud-download", ok: "pass", danger: "error" } as const;

const LABELS: Record<PromptAction, string> = {
  update: "Update",
  restart: "Restart",
  retry: "Try again",
  later: "Later",
  close: "Close",
};

const RUN: Record<PromptAction, () => void> = {
  update: () => void downloadAndInstall(),
  restart: () => void restartToUpdate(),
  retry: () => void downloadAndInstall(),
  later: dismissUpdate,
  close: closeUpdateMessage,
};

/** How long "Deskcheck is up to date" stays before it closes itself. */
const UP_TO_DATE_MS = 4000;

/**
 * A small, non-blocking notice about app updates. `floating` sits in the
 * bottom corner of the window; `inline` fills its container (the instructor
 * sidebar). Renders nothing while the current screen is busy.
 */
export function UpdatePrompt({ placement = "floating" }: { placement?: "floating" | "inline" }) {
  const { state, busy } = useUpdates();
  const view = promptView(state, busy);

  useEffect(() => {
    if (state.kind !== "up-to-date") return;
    const t = window.setTimeout(closeUpdateMessage, UP_TO_DATE_MS);
    return () => window.clearTimeout(t);
  }, [state]);

  if (!view) return null;
  return (
    <div
      className={cx("update-prompt", `update-prompt--${placement}`, `update-prompt--${view.tone}`)}
      role={view.tone === "danger" ? "alert" : "status"}
      aria-busy={view.busy || undefined}
    >
      <div className="update-prompt__body">
        <Icon name={view.busy ? "loading" : ICONS[view.tone]} className={cx(view.busy && "codicon-modifier-spin")} />
        <span className="update-prompt__message">
          {view.message}
          {view.percent !== undefined && <span className="update-prompt__percent"> {view.percent}%</span>}
        </span>
      </div>
      {view.percent !== undefined && (
        <div className="update-prompt__bar" aria-hidden>
          <div className="update-prompt__fill" style={{ width: `${view.percent}%` }} />
        </div>
      )}
      {view.actions.length > 0 && (
        <div className="update-prompt__actions">
          {view.actions.map((action, i) => (
            <Button
              key={action}
              size="sm"
              variant={i === 0 && action !== "close" ? "primary" : "ghost"}
              onClick={RUN[action]}
            >
              {LABELS[action]}
            </Button>
          ))}
        </div>
      )}
    </div>
  );
}
