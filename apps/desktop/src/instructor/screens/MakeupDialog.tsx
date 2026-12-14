import { useEffect, useState } from "react";
import type { SessionRecord, SessionSnapshot } from "@deskcheck/protocol";
import { Button, Dialog, Progress, TextAreaField, pluralize } from "@deskcheck/ui";
import { useResource } from "../data";
import { canvasApi } from "../canvas/api";
import { canvasStatusResource } from "../canvas/data";
import { bestIdField, matchStudents } from "../canvas/match";
import { useWorkspace } from "../workspace";
import { parseRoster } from "./HostDialog";

/**
 * Choose who takes a makeup of a past session. When the session came from a
 * Canvas roster, students on it who never joined are filled in.
 */
export function MakeupDialog({
  record,
  snap,
  open,
  onClose,
}: {
  record: SessionRecord;
  snap: SessionSnapshot;
  open: boolean;
  onClose(): void;
}) {
  const w = useWorkspace();
  const canvas = useResource(canvasStatusResource);
  const [ids, setIds] = useState("");
  const [loading, setLoading] = useState(false);
  const [hint, setHint] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setIds("");
    setHint(null);
    if (!canvas.data?.connected) return;
    let stale = false;
    setLoading(true);
    void (async () => {
      const link = await canvasApi.sessionLink(record.id);
      if (!link) return;
      const roster = await canvasApi.students(link.course_id);
      const joined = new Set(
        [...matchStudents(snap.students, roster).values()].flatMap((m) => (m ? [m.canvasId] : [])),
      );
      const field = bestIdField(roster);
      const absent = roster.filter((s) => !joined.has(s.id) && s[field]);
      if (stale) return;
      setIds(absent.map((s) => s[field]).join("\n"));
      setHint(
        absent.length > 0
          ? `${pluralize(absent.length, "student")} in ${link.course_name} didn't take this exam: ${absent.map((s) => s.name).join(", ")}.`
          : `Everyone in ${link.course_name} took this exam.`,
      );
    })()
      .catch(() => {})
      .finally(() => !stale && setLoading(false));
    return () => {
      stale = true;
    };
  }, [open, record.id, snap.students, canvas.data?.connected]);

  const list = parseRoster(ids);
  return (
    <Dialog
      open={open}
      title="Host a makeup"
      onClose={onClose}
      width={520}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            icon="broadcast"
            disabled={list.length === 0 || w.live !== null}
            title={w.live ? "Another exam is live" : undefined}
            onClick={() => {
              onClose();
              w.hostMakeup(record, list);
            }}
          >
            Continue
          </Button>
        </>
      }
    >
      <div className="host-dialog">
        <p className="muted">
          The same exam, exactly as it was given, for students who missed it. Only the students you list can join, and
          they get the full time from when you click Start.
        </p>
        {loading ? (
          <Progress label="Checking the class list" />
        ) : (
          <TextAreaField
            label="Student IDs"
            className="dk-input--mono"
            rows={5}
            value={ids}
            placeholder={"10234567\n10234568"}
            hint={hint ?? "One per line, or separated by commas."}
            onChange={(e) => setIds(e.target.value)}
          />
        )}
      </div>
    </Dialog>
  );
}
