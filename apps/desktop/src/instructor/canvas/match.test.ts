import { describe, expect, it } from "vitest";
import type { CanvasStudent } from "@deskcheck/protocol";
import { bestIdField, matchStudents, rosterIds } from "./match";

const c = (id: string, name: string, extra: Partial<CanvasStudent> = {}): CanvasStudent => ({
  id,
  name,
  sortable_name: null,
  sis_user_id: null,
  login_id: null,
  email: null,
  ...extra,
});

describe("matching Deskcheck students to Canvas", () => {
  it("matches by SIS ID, login or email, ignoring case and spaces", () => {
    const canvas = [
      c("1", "Ada Lovelace", { sis_user_id: "10234567" }),
      c("2", "Alan Turing", { login_id: "AMT001" }),
      c("3", "Grace Hopper", { email: "gmh012@school.edu" }),
    ];
    const m = matchStudents(
      [
        { key: "a", name: "Ada", student_id: " 10234567 " },
        { key: "b", name: "Alan", student_id: "amt001" },
        { key: "c", name: "Grace", student_id: "gmh012" },
      ],
      canvas,
    );
    expect(m.get("a")).toEqual({ canvasId: "1", via: "id" });
    expect(m.get("b")).toEqual({ canvasId: "2", via: "id" });
    expect(m.get("c")).toEqual({ canvasId: "3", via: "id" });
  });

  it("falls back to a unique name, in either order", () => {
    const canvas = [c("1", "José Núñez", { sortable_name: "Núñez, José" }), c("2", "Alex Kim"), c("3", "Alex Kim")];
    const m = matchStudents(
      [
        { key: "a", name: "jose nunez", student_id: "typo" },
        { key: "b", name: "Alex Kim", student_id: "nope" },
      ],
      canvas,
    );
    expect(m.get("a")).toEqual({ canvasId: "1", via: "name" });
    expect(m.get("b")).toBeNull();
  });

  it("doesn't guess when an ID belongs to two Canvas students", () => {
    const canvas = [c("1", "A", { login_id: "x" }), c("2", "B", { sis_user_id: "x" })];
    expect(matchStudents([{ key: "a", name: "Zed", student_id: "x" }], canvas).get("a")).toBeNull();
  });
});

describe("rosters from Canvas", () => {
  it("uses the ID field most students have and lists who lacks it", () => {
    const canvas = [
      c("1", "A", { sis_user_id: "1", login_id: "a" }),
      c("2", "B", { login_id: "b" }),
      c("3", "C", { sis_user_id: "3" }),
    ];
    expect(bestIdField(canvas)).toBe("sis_user_id");
    const r = rosterIds(canvas, "sis_user_id");
    expect(r.ids).toEqual(["1", "3"]);
    expect(r.missing.map((s) => s.name)).toEqual(["B"]);
    expect(bestIdField([c("1", "A", { login_id: "a" })])).toBe("login_id");
  });
});
