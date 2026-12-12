import { open, save } from "@tauri-apps/plugin-dialog";

const EXAM_FILTER = [{ name: "Deskcheck exam", extensions: ["toml"] }];

export async function pickExamFile(): Promise<string | null> {
  const path = await open({ title: "Import an exam", multiple: false, directory: false, filters: EXAM_FILTER });
  return typeof path === "string" ? path : null;
}

export async function pickExportPath(id: string): Promise<string | null> {
  return save({ title: "Export exam", defaultPath: `${id}.deskcheck.toml`, filters: EXAM_FILTER });
}

export async function pickCsvPath(name: string): Promise<string | null> {
  return save({ title: "Save results", defaultPath: `${name}.csv`, filters: [{ name: "CSV", extensions: ["csv"] }] });
}
