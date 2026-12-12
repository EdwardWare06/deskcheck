import { useEffect, useState } from "react";
import type { RelayStatus } from "@deskcheck/protocol";
import { Dot } from "@deskcheck/ui";
import { instructorApi } from "../api";
import "./relay.css";

/** How often the session asks whether the relay connection is up. */
const POLL_MS = 3000;

/** The relay connection of the running session, polled while shown. */
export function useRelayStatus(): RelayStatus | null {
  const [status, setStatus] = useState<RelayStatus | null>(null);
  useEffect(() => {
    let live = true;
    const check = () =>
      instructorApi
        .hostRelayStatus()
        .then((s) => live && setStatus(s))
        .catch(() => {});
    void check();
    const id = window.setInterval(check, POLL_MS);
    return () => {
      live = false;
      window.clearInterval(id);
    };
  }, []);
  return status;
}

/** One line under the join code: can students on other networks join? */
export function RelayLine({ status }: { status: RelayStatus | null }) {
  if (!status || status.state === "off") return null;
  switch (status.state) {
    case "connecting":
      return (
        <p className="relay-line small">
          <Dot tone="idle" />
          <span>Connecting to the relay…</span>
        </p>
      );
    case "connected":
      return (
        <p className="relay-line small">
          <Dot tone="ok" />
          <span>Relay connected. Students on other networks can join with the code too.</span>
        </p>
      );
    case "retrying":
      return (
        <p className="relay-line small">
          <Dot tone="warn" />
          <span>{status.problem} Students on this network can still join; trying the relay again.</span>
        </p>
      );
    case "refused":
      return (
        <p className="relay-line small">
          <Dot tone="danger" />
          <span>{status.problem} Only students on this network can join.</span>
        </p>
      );
  }
}
