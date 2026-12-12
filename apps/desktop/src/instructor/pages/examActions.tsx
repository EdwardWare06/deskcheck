import { useState, type ReactNode } from "react";
import type { ExamSummary } from "@deskcheck/protocol";
import { Button, Dialog, toast, type MenuItem } from "@deskcheck/ui";
import { instructorApi } from "../api";
import { examsChanged } from "../data";
import { pickExportPath } from "../dialogs";
import { useWorkspace } from "../workspace";

/** Duplicate, export and delete, with the confirmation dialog delete needs. */
export function useExamActions(): { menu(exam: ExamSummary): MenuItem[]; dialogs: ReactNode } {
  const w = useWorkspace();
  const [deleting, setDeleting] = useState<ExamSummary | null>(null);

  const menu = (exam: ExamSummary): MenuItem[] => [
    { label: "Edit", icon: "edit", onSelect: () => w.openExam(exam.id) },
    {
      label: "Preview as student",
      icon: "eye",
      disabled: exam.errors > 0 || !!exam.unreadable,
      onSelect: () => w.previewExam(exam.id),
    },
    {
      label: "Duplicate",
      icon: "copy",
      hint: "A copy to adapt for another section or semester",
      onSelect: async () => {
        try {
          const id = await instructorApi.libraryDuplicate(exam.id);
          examsChanged();
          toast(`Made a copy of “${exam.title}”.`);
          w.openExam(id);
        } catch (e) {
          toast(`Couldn't duplicate: ${String(e)}`, "danger");
        }
      },
    },
    {
      label: "Export…",
      icon: "export",
      hint: "Save the exam file to share it or keep a copy",
      onSelect: async () => {
        try {
          const path = await pickExportPath(exam.id);
          if (!path) return;
          await instructorApi.libraryExport(exam.id, path);
          toast(`Exported “${exam.title}”.`);
        } catch (e) {
          toast(`Couldn't export: ${String(e)}`, "danger");
        }
      },
    },
    "separator",
    { label: "Delete…", icon: "trash", danger: true, onSelect: () => setDeleting(exam) },
  ];

  const dialogs = (
    <Dialog
      open={deleting !== null}
      title={`Delete “${deleting?.title ?? ""}”?`}
      onClose={() => setDeleting(null)}
      footer={
        <>
          <Button onClick={() => setDeleting(null)}>Cancel</Button>
          <Button
            variant="danger"
            onClick={async () => {
              const exam = deleting;
              setDeleting(null);
              if (!exam) return;
              try {
                await instructorApi.libraryDelete(exam.id);
                examsChanged();
                toast(`Deleted “${exam.title}”.`);
              } catch (e) {
                toast(`Couldn't delete: ${String(e)}`, "danger");
              }
            }}
          >
            Delete exam
          </Button>
        </>
      }
    >
      <p>
        The exam file is removed from this computer. Results of sessions you've already hosted are kept. Export it first
        if you might want it again.
      </p>
    </Dialog>
  );

  return { menu, dialogs };
}
