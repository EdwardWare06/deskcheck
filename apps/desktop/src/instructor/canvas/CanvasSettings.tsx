import { useState } from "react";
import { Banner, Button, Icon, Progress, TextField, toast } from "@deskcheck/ui";
import { useResource } from "../data";
import { canvasApi } from "./api";
import { canvasCoursesResource, canvasStatusResource } from "./data";

/** Connect or disconnect the instructor's Canvas account. */
export function CanvasSettings() {
  const status = useResource(canvasStatusResource);
  const [url, setUrl] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (!status.data) return <Progress label="Checking Canvas" />;

  if (status.data.connected) {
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

  const connect = async () => {
    setBusy(true);
    setError(null);
    try {
      await canvasApi.connect(url.trim(), token.trim());
      setToken("");
      await status.refresh();
      void canvasCoursesResource.refresh();
      toast("Connected to Canvas.");
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form
      className="settings__pad"
      onSubmit={(e) => {
        e.preventDefault();
        void connect();
      }}
    >
      <ol className="settings__steps small">
        <li>In Canvas, open Account, then Settings.</li>
        <li>
          Under Approved Integrations, click New Access Token. Name it “Deskcheck” and leave the expiry date empty (or
          pick the end of the term).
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
