import { useState } from "react";
import { Icon, useTheme } from "@deskcheck/ui";
import { StudentApp } from "./student/StudentApp";
import { InstructorApp } from "./instructor/InstructorApp";
import { UpdatePrompt } from "./updates/UpdatePrompt";
import { useUpdateChecks } from "./updates/updater";
import { prefs, zoomStep } from "./settings/prefs";
import { useKeybinds } from "./settings/keys";

prefs.init();

type Role = "student" | "instructor";
const ROLE_KEY = "deskcheck.role";

function savedRole(): Role | null {
  const v = localStorage.getItem(ROLE_KEY);
  return v === "student" || v === "instructor" ? v : null;
}

/**
 * One app for both roles. The choice is remembered; students can only switch
 * from the home screen, never during an exam.
 */
export function App() {
  const [role, setRole] = useState<Role | null>(savedRole);

  // Text size works everywhere, exams included.
  useKeybinds({
    zoomIn: () => prefs.set({ zoom: zoomStep(prefs.get().zoom, 1) }),
    zoomOut: () => prefs.set({ zoom: zoomStep(prefs.get().zoom, -1) }),
    zoomReset: () => prefs.set({ zoom: 1 }),
  });

  const choose = (next: Role | null) => {
    if (next) localStorage.setItem(ROLE_KEY, next);
    else localStorage.removeItem(ROLE_KEY);
    setRole(next);
  };

  if (role === "student") return <StudentApp onSwitchRole={() => choose(null)} />;
  if (role === "instructor") return <InstructorApp onSwitchRole={() => choose(null)} />;
  return <RolePicker onPick={choose} />;
}

function RolePicker({ onPick }: { onPick(role: Role): void }) {
  // Applies the saved theme before either mode loads.
  useTheme();
  useUpdateChecks(false);
  return (
    <main className="role-picker">
      <div className="role-picker__inner">
        <div className="role-picker__brand">
          <img src="/icon.svg" alt="" width={32} height={32} />
          <h1>Deskcheck</h1>
        </div>
        <p className="page-lede">Programming exams in a real code editor, on a locked-down computer.</p>
        <div className="role-picker__options">
          <button type="button" className="role-option" onClick={() => onPick("student")}>
            <Icon name="edit" />
            <span className="role-option__title">I'm taking an exam</span>
            <span className="muted">Join with the code your instructor shows, or try a practice exam.</span>
          </button>
          <button type="button" className="role-option" onClick={() => onPick("instructor")}>
            <Icon name="mortar-board" />
            <span className="role-option__title">I'm teaching</span>
            <span className="muted">Write exams, host them for your class, and see the results.</span>
          </button>
        </div>
        <p className="muted small">You can switch modes later.</p>
      </div>
      <UpdatePrompt />
    </main>
  );
}
