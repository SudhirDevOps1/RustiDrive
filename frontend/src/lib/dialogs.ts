import { open } from "@tauri-apps/plugin-dialog";
import { toast } from "../hooks/useToast";
import { errMsg } from "./utils";

async function guard<T>(fn: () => Promise<T>, what: string): Promise<T | null> {
  try {
    return await fn();
  } catch (e) {
    toast("error", `${what} could not be opened`, errMsg(e));
    return null;
  }
}

/** Multi-select file picker. Returns null when cancelled or unavailable. */
export async function pickFiles(title: string): Promise<string[] | null> {
  const r = await guard(() => open({ multiple: true, directory: false, title }), "The file picker");
  if (r === null) return null;
  return Array.isArray(r) ? r : [r];
}

/** Folder picker. Returns null when cancelled or unavailable. */
export async function pickFolder(title: string): Promise<string | null> {
  const r = await guard(() => open({ multiple: false, directory: true, title }), "The folder picker");
  if (r === null) return null;
  return Array.isArray(r) ? (r[0] ?? null) : r;
}
