import { useEffect, useState } from "react";
import type { Accommodation } from "@deskcheck/protocol";
import { Button, EmptyState, Progress, toast } from "@deskcheck/ui";
import { instructorApi } from "../api";

type Draft = { student_id: string; name: string; amount: string; unit: "minutes" | "percent"; note: string };

const toDraft = (a: Accommodation): Draft => ({
  student_id: a.student_id,
  name: a.name ?? "",
  amount: String(a.extra.kind === "minutes" ? a.extra.minutes : a.extra.percent),
  unit: a.extra.kind,
  note: a.note ?? "",
});

function fromDraft(d: Draft): Accommodation | null {
  const n = Number(d.amount);
  if (!d.student_id.trim() || !Number.isInteger(n) || n <= 0) return null;
  return {
    student_id: d.student_id.trim(),
    name: d.name.trim() || undefined,
    extra: d.unit === "minutes" ? { kind: "minutes", minutes: n } : { kind: "percent", percent: n },
    note: d.note.trim() || undefined,
  };
}

/** Describes extra time the way it's usually said: "time and a half", "+20 min". */
export function describeExtra(a: Accommodation): string {
  if (a.extra.kind === "minutes") return `+${a.extra.minutes} min`;
  if (a.extra.percent === 50) return "Time and a half";
  if (a.extra.percent === 100) return "Double time";
  return `+${a.extra.percent}%`;
}

export function AccommodationsEditor() {
  const [saved, setSaved] = useState<Accommodation[] | null>(null);
  const [rows, setRows] = useState<Draft[]>([]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    instructorApi.accommodationsGet().then(
      (list) => {
        setSaved(list);
        setRows(list.map(toDraft));
      },
      (e) => toast(String(e), "danger"),
    );
  }, []);

  if (!saved) return <Progress label="Loading" />;

  const parsed = rows.map(fromDraft);
  const invalid = rows.some((r, i) => parsed[i] === null && (r.student_id.trim() || r.amount.trim()));
  const dirty = JSON.stringify(parsed.filter(Boolean)) !== JSON.stringify(saved);

  const update = (i: number, patch: Partial<Draft>) => setRows(rows.map((r, j) => (j === i ? { ...r, ...patch } : r)));

  const save = async () => {
    setBusy(true);
    try {
      const list = await instructorApi.accommodationsSet(parsed.filter((a): a is Accommodation => a !== null));
      setSaved(list);
      setRows(list.map(toDraft));
      toast("Extra time saved. It applies from the next exam you host.");
    } catch (e) {
      toast(String(e), "danger");
    } finally {
      setBusy(false);
    }
  };

  const add = () => setRows([...rows, { student_id: "", name: "", amount: "50", unit: "percent", note: "" }]);

  return (
    <>
      {rows.length === 0 ? (
        <EmptyState icon="watch" title="No one has extra time">
          Add students who should always get more time, by their student ID.
        </EmptyState>
      ) : (
        <table className="acc__table">
          <thead>
            <tr>
              <th scope="col">Student ID</th>
              <th scope="col">Name</th>
              <th scope="col">Extra time</th>
              <th scope="col">Note (only you see it)</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {rows.map((r, i) => (
              <tr key={i}>
                <td>
                  <input
                    className="dk-input mono"
                    aria-label="Student ID"
                    value={r.student_id}
                    autoFocus={r.student_id === "" && i === rows.length - 1}
                    onChange={(e) => update(i, { student_id: e.target.value })}
                  />
                </td>
                <td>
                  <input
                    className="dk-input"
                    aria-label="Name"
                    value={r.name}
                    onChange={(e) => update(i, { name: e.target.value })}
                  />
                </td>
                <td>
                  <div className="acc__extra">
                    <input
                      className="dk-input mono"
                      inputMode="numeric"
                      aria-label="Amount"
                      aria-invalid={parsed[i] === null && r.amount.trim() !== ""}
                      value={r.amount}
                      onChange={(e) => update(i, { amount: e.target.value })}
                    />
                    <select
                      className="dk-input dk-select"
                      aria-label="Unit"
                      value={r.unit}
                      onChange={(e) => update(i, { unit: e.target.value as Draft["unit"] })}
                    >
                      <option value="percent">% of the exam</option>
                      <option value="minutes">minutes</option>
                    </select>
                  </div>
                </td>
                <td>
                  <input
                    className="dk-input"
                    aria-label="Note"
                    value={r.note}
                    onChange={(e) => update(i, { note: e.target.value })}
                  />
                </td>
                <td>
                  <Button
                    size="sm"
                    variant="ghost"
                    iconOnly
                    icon="trash"
                    aria-label={`Remove ${r.name || r.student_id || "this row"}`}
                    onClick={() => setRows(rows.filter((_, j) => j !== i))}
                  />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <div className="acc__foot">
        <Button size="sm" icon="add" onClick={add}>
          Add a student
        </Button>
        <span className="grow muted small">
          {invalid ? "Each row needs a student ID and a whole number." : "50% of a 60-minute exam is 30 extra minutes."}
        </span>
        <Button size="sm" variant="primary" disabled={!dirty || invalid || busy} onClick={() => void save()}>
          Save
        </Button>
      </div>
    </>
  );
}
