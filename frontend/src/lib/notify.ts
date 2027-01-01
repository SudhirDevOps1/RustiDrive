import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";

/** OS-level notification; resolves to false when unavailable or not permitted. */
export async function notifySystem(title: string, body: string): Promise<boolean> {
  try {
    let granted = await isPermissionGranted();
    if (!granted) granted = (await requestPermission()) === "granted";
    if (!granted) return false;
    await sendNotification({ title, body });
    return true;
  } catch {
    return false;
  }
}
