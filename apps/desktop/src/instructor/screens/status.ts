import type { StudentStatus } from "@deskcheck/protocol";

export const STATUS: Record<StudentStatus, { label: string; tone: "ok" | "warn" | "danger" | "idle" | "accent" }> = {
  lobby: { label: "Waiting", tone: "idle" },
  working: { label: "Working", tone: "ok" },
  held: { label: "On hold", tone: "warn" },
  offline: { label: "Offline", tone: "danger" },
  submitted: { label: "Submitted", tone: "accent" },
  removed: { label: "Removed", tone: "idle" },
};
