import { useState } from "react";
import type { SessionRecord } from "@deskcheck/protocol";
import { Button, Dialog, EmptyState, MenuButton, Progress, Segmented, Tag, toast } from "@deskcheck/ui";
import { instructorApi } from "../api";
import { sessionsChanged, sessionsResource, useResource } from "../data";
import { formatDateTime, useWorkspace } from "../workspace";

type Filter = "all" | "open";

export function SessionsPage({ liveSessionId }: { liveSessionId: string | null }) {
  const w = useWorkspace();
  const sessions = useResource(sessionsResource);
  const [filter, setFilter] = useState<Filter>("all");
  const [deleting, setDeleting] = useState<SessionRecord | null>(null);
  const [closing, setClosing] = useState<SessionRecord | null>(null);

  if (!sessions.data) return <Progress label="Loading sessions" />;
  const open = sessions.data.filter((s) => !s.closed);
  const shown = filter === "open" ? open : sessions.data;

  return (
    <div className="page-wide">
      <div className="page-head">
        <div>
          <h1 className="dk-page-title">Sessions</h1>
          <p className="page-head__lede">
            Every exam you've hosted on this computer, with each student's answers and activity.
          </p>
        </div>
        {sessions.data.length > 0 && (
          <Segmented<Filter>
            label="Show"
            value={filter}
            onChange={setFilter}
            options={[
              { value: "all", label: `All ${sessions.data.length}` },
              { value: "open", label: `Can resume ${open.length}` },
            ]}
          />
        )}
      </div>

      <div className="dk-card">
        {shown.length === 0 ? (
          <EmptyState
            icon="history"
            title={filter === "open" ? "Nothing to resume" : "No sessions yet"}
            actions={
              filter === "all" && (
                <Button variant="primary" icon="file-code" onClick={() => w.go("exams")}>
                  Choose an exam to host
                </Button>
              )
            }
          >
            {filter === "open"
              ? "Sessions you stop without closing appear here, so students can reconnect where they left off."
              : "When you host an exam, its results stay here after class, ready to review or export."}
          </EmptyState>
        ) : (
          <table className="data-table sessions-table">
            <thead>
              <tr>
                <th scope="col">Exam</th>
                <th scope="col">Hosted</th>
                <th scope="col" className="num">
                  Students
                </th>
                <th scope="col" className="num">
                  Submitted
                </th>
                <th scope="col">Flags</th>
                <th scope="col">State</th>
                <th scope="col" aria-label="Actions" />
              </tr>
            </thead>
            <tbody>
              {shown.map((s) => {
                const isLive = s.id === liveSessionId;
                return (
                  <tr key={s.id} className="students-table__row" onClick={() => w.openSession(s)}>
                    <td>
                      <div className="sessions-table__title">
                        {s.exam_title}
                        {s.makeup_of && <Tag>Makeup</Tag>}
                      </div>
                      <div className="muted small">
                        {s.course ? `${s.course} · ` : ""}
                        {s.instructor}
                      </div>
                    </td>
                    <td className="small">{formatDateTime(s.created_at)}</td>
                    <td className="num mono">{s.stats?.students ?? "–"}</td>
                    <td className="num mono">{s.stats ? s.stats.submitted : "–"}</td>
                    <td>
                      {s.stats && s.stats.flagged > 0 ? (
                        <Tag tone="danger" icon="warning">
                          {s.stats.flagged} flagged
                        </Tag>
                      ) : (
                        <span className="muted small">None</span>
                      )}
                    </td>
                    <td>
                      {isLive && w.live?.phase === "ended" ? (
                        <Tag>Ended, still open</Tag>
                      ) : isLive ? (
                        <Tag tone="accent">
                          <span className="live-dot live-dot--sm" aria-hidden /> Live
                        </Tag>
                      ) : !s.closed ? (
                        <Tag tone="warn">Can resume</Tag>
                      ) : (
                        <span className="muted small">Closed</span>
                      )}
                    </td>
                    <td className="row-actions" onClick={(e) => e.stopPropagation()}>
                      {!isLive && !s.closed && (
                        <Button size="sm" disabled={liveSessionId !== null} onClick={() => w.resumeSession(s)}>
                          Resume
                        </Button>
                      )}
                      <MenuButton
                        label={`Actions for ${s.exam_title}`}
                        items={[
                          { label: "Open results", icon: "graph", onSelect: () => w.openSession(s) },
                          ...(!s.closed && !isLive
                            ? [
                                {
                                  label: "Close session",
                                  icon: "circle-slash",
                                  hint: "Students can no longer reconnect",
                                  onSelect: () => setClosing(s),
                                },
                              ]
                            : []),
                          "separator" as const,
                          {
                            label: "Delete…",
                            icon: "trash",
                            danger: true,
                            disabled: isLive,
                            onSelect: () => setDeleting(s),
                          },
                        ]}
                      />
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </div>

      <Dialog
        open={closing !== null}
        title={`Close “${closing?.exam_title ?? ""}”?`}
        onClose={() => setClosing(null)}
        footer={
          <>
            <Button onClick={() => setClosing(null)}>Cancel</Button>
            <Button
              variant="danger"
              onClick={async () => {
                const s = closing;
                setClosing(null);
                if (!s) return;
                try {
                  await instructorApi.hostDiscard(s.id);
                  sessionsChanged();
                } catch (e) {
                  toast(String(e), "danger");
                }
              }}
            >
              Close session
            </Button>
          </>
        }
      >
        <p>
          Anyone who hadn't submitted is submitted with the answers they'd saved, and students can no longer reconnect.
          Its results stay here.
        </p>
      </Dialog>

      <Dialog
        open={deleting !== null}
        title={`Delete this session of “${deleting?.exam_title ?? ""}”?`}
        onClose={() => setDeleting(null)}
        footer={
          <>
            <Button onClick={() => setDeleting(null)}>Cancel</Button>
            <Button
              variant="danger"
              onClick={async () => {
                const s = deleting;
                setDeleting(null);
                if (!s) return;
                try {
                  await instructorApi.sessionDelete(s.id);
                  sessionsChanged();
                  toast("Session deleted.");
                } catch (e) {
                  toast(String(e), "danger");
                }
              }}
            >
              Delete session
            </Button>
          </>
        }
      >
        <p>
          Its answers, activity and messages are removed from this list. Export the results first if you need them. (The
          files are moved to a trash folder in Deskcheck's data folder, not erased.)
        </p>
      </Dialog>
    </div>
  );
}
