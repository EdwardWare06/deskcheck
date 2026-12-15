import { useState } from "react";
import { Banner, Button, Dialog, Icon, Progress, TextField, toast } from "@deskcheck/ui";
import { useResource } from "../data";
import { canvasApi } from "./api";
import { canvasCoursesResource, canvasStatusResource } from "./data";

/** Connect or disconnect the instructor's Canvas account. */
export function CanvasSettings() {
  const status = useResource(canvasStatusResource);
  const [busy, setBusy] = useState(false);
  const [replacing, setReplacing] = useState(false);

  if (!status.data) return <Progress label="Checking Canvas" />;

  if (status.data.connected && !replacing) {
    const host = status.data.base_url?.replace(/^https?:\/\//, "") ?? "Canvas";
    return (
      <div className="settings__row">
        <div>
          <div className="settings__label">
            <Icon name="pass-filled" className="settings__ok" /> Connected to {host}
          </div>
          <div className="muted small">
            {status.data.user_name ? `As ${status.data.user_name}. ` : ""}
            The token is kept in this computer's {navigator.userAgent.includes("Mac") ? "Keychain" : "credential store"}
            , not in Deskcheck's files.
          </div>
        </div>
        <Button size="sm" icon="key" disabled={busy} onClick={() => setReplacing(true)}>
          Replace token
        </Button>
        <Button
          size="sm"
          icon="debug-disconnect"
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            try {
              await canvasApi.disconnect();
              await status.refresh();
              toast("Disconnected from Canvas.");
            } catch (e) {
              toast(String(e), "danger");
            } finally {
              setBusy(false);
            }
          }}
        >
          Disconnect
        </Button>
      </div>
    );
  }

  return (
    <div className="settings__pad">
      <CanvasConnectForm initialUrl={status.data.base_url ?? ""} onConnected={() => setReplacing(false)} />
      {replacing && (
        <Button variant="ghost" size="sm" onClick={() => setReplacing(false)}>
          Keep the current token
        </Button>
      )}
    </div>
  );
}

/**
 * The steps to make a Canvas access token, and the fields to paste it in.
 * Checks the token with Canvas, stores it, and reloads the Canvas data.
 */
export function CanvasConnectForm({ initialUrl, onConnected }: { initialUrl: string; onConnected(): void }) {
  const [url, setUrl] = useState(initialUrl.replace(/^https:\/\//, ""));
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const connect = async () => {
    setBusy(true);
    setError(null);
    try {
      await canvasApi.connect(url.trim(), token.trim());
      setToken("");
      await canvasStatusResource.refresh();
      void canvasCoursesResource.refresh();
      toast("Connected to Canvas.");
      onConnected();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void connect();
      }}
    >
      <ol className="settings__steps small">
        <li>In Canvas, open Account, then Settings.</li>
        <li>
          Under Approved Integrations, click New Access Token. Name it “Deskcheck” and set the expiry date as far ahead
          as Canvas lets you. Canvas tokens can last 90 days at most. When the token expires, Deskcheck asks you for a
          new one.
        </li>
        <li>Copy the token and paste it below. Canvas only shows it once.</li>
      </ol>
      <TextField
        label="Canvas address"
        placeholder="yourschool.instructure.com"
        hint="The address you see in the browser when you're in Canvas."
        value={url}
        onChange={(e) => setUrl(e.target.value)}
      />
      <TextField
        label="Access token"
        type="password"
        autoComplete="off"
        className="dk-input--mono"
        value={token}
        onChange={(e) => setToken(e.target.value)}
      />
      {error && (
        <Banner tone="danger" title="Couldn't connect">
          {error}
        </Banner>
      )}
      <div className="settings__actions">
        <Button type="submit" variant="primary" icon="plug" disabled={busy || !url.trim() || !token.trim()}>
          {busy ? "Connecting…" : "Connect"}
        </Button>
        <span className="muted small">
          Deskcheck only reads your courses and rosters and writes the grades you send.
        </span>
      </div>
    </form>
  );
}

/**
 * Asks for a Canvas access token when there is none ("missing"), or when
 * Canvas refused the stored one, usually because it expired ("rejected").
 */
export function CanvasTokenDialog({
  open,
  reason,
  onConnected,
  onClose,
}: {
  open: boolean;
  reason: "missing" | "rejected";
  onConnected(): void;
  onClose(): void;
}) {
  const status = useResource(canvasStatusResource);
  return (
    <Dialog
      open={open}
      title={reason === "missing" ? "Connect to Canvas" : "Your Canvas token needs to be replaced"}
      onClose={onClose}
      width={560}
      footer={<Button onClick={onClose}>Cancel</Button>}
    >
      <div className="canvas-export">
        <p className="muted">
          {reason === "missing"
            ? "To send grades to Canvas, Deskcheck needs an access token from your Canvas account. You do this once on each computer."
            : "Canvas didn't accept the access token Deskcheck has. It has probably expired: Canvas tokens can last 90 days at most. Make a new token and paste it below."}
        </p>
        {/* Mounted only while open, so the fields start empty each time. */}
        {open && <CanvasConnectForm initialUrl={status.data?.base_url ?? ""} onConnected={onConnected} />}
      </div>
    </Dialog>
  );
}
