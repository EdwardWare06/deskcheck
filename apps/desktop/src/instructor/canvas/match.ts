import type { CanvasStudent } from "@deskcheck/protocol";

/** Which Canvas field holds the ID students type when they join. */
export type IdField = "sis_user_id" | "login_id";

const norm = (s: string | null | undefined) => (s ?? "").trim().toLowerCase();
const normName = (s: string | null | undefined) =>
  norm(s)
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/[^a-z0-9 ]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();

/** The ID field most of the class has: SIS ID if it's filled in, else login. */
export function bestIdField(students: CanvasStudent[]): IdField {
  const sis = students.filter((s) => norm(s.sis_user_id)).length;
  const login = students.filter((s) => norm(s.login_id)).length;
  return sis >= login && sis > 0 ? "sis_user_id" : "login_id";
}

export function rosterIds(students: CanvasStudent[], field: IdField): { ids: string[]; missing: CanvasStudent[] } {
  const ids: string[] = [];
  const missing: CanvasStudent[] = [];
  for (const s of students) {
    const id = (s[field] ?? "").trim();
    if (id) ids.push(id);
    else missing.push(s);
  }
  return { ids: [...new Set(ids)], missing };
}

export type Match = { canvasId: string; via: "id" | "name" } | null;

/**
 * Find each Deskcheck student in the Canvas roster: by the ID they typed
 * (against SIS ID, login, email or the part of the email before the @), and
 * failing that by an exact name. Names only count when they're unique on both
 * sides, so two "Alex Kim"s are left for the instructor to pair by hand.
 */
export function matchStudents(
  students: ReadonlyArray<{ key: string; name: string; student_id: string }>,
  canvas: CanvasStudent[],
): Map<string, Match> {
  const byId = new Map<string, string>();
  const add = (k: string, id: string) => {
    if (!k) return;
    // An ambiguous key matches nobody.
    byId.set(k, byId.has(k) && byId.get(k) !== id ? "" : id);
  };
  for (const c of canvas) {
    add(norm(c.sis_user_id), c.id);
    add(norm(c.login_id), c.id);
    add(norm(c.email), c.id);
    add(norm(c.email?.split("@")[0]), c.id);
  }
  const names = new Map<string, string[]>();
  for (const c of canvas) {
    for (const n of new Set([normName(c.name), normName(flip(c.sortable_name))])) {
      if (n) names.set(n, [...(names.get(n) ?? []), c.id]);
    }
  }
  const studentNames = new Map<string, number>();
  for (const s of students) studentNames.set(normName(s.name), (studentNames.get(normName(s.name)) ?? 0) + 1);

  const out = new Map<string, Match>();
  for (const s of students) {
    const id = byId.get(norm(s.student_id));
    if (id) {
      out.set(s.key, { canvasId: id, via: "id" });
      continue;
    }
    const n = normName(s.name);
    const candidates = [...new Set(names.get(n) ?? [])];
    out.set(
      s.key,
      candidates.length === 1 && studentNames.get(n) === 1 ? { canvasId: candidates[0]!, via: "name" } : null,
    );
  }
  return out;
}

/** "Lovelace, Ada" → "Ada Lovelace" */
function flip(sortable: string | null | undefined): string {
  const [last, first] = (sortable ?? "").split(",").map((x) => x.trim());
  return first ? `${first} ${last}` : (last ?? "");
}
