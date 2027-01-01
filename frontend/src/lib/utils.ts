import type { LucideIcon } from "lucide-react";
import {
  Archive,
  Braces,
  Clock,
  FolderOpen,
  HardDriveDownload,
  Home,
  LifeBuoy,
  MonitorSmartphone,
  PieChart,
  RefreshCw,
  Settings,
  Star,
  TriangleAlert,
  Users,
} from "lucide-react";
import type { ThemeMode } from "./types";

export function cn(...parts: Array<string | number | false | null | undefined>): string {
  return parts.filter((p) => p !== false && p !== null && p !== undefined && p !== "").join(" ");
}

export function errMsg(e: unknown): string {
  if (e instanceof Error) return e.message;
  if (typeof e === "string") return e;
  return String(e);
}

/** Returns true when the copy reached the clipboard. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    try {
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand("copy");
      document.body.removeChild(ta);
      return ok;
    } catch {
      return false;
    }
  }
}

export function nextTheme(mode: string | undefined): ThemeMode {
  if (mode === "dark") return "light";
  if (mode === "light") return "system";
  return "dark";
}

// ---------------------------------------------------------------- navigation

export type PageId =
  | "home"
  | "drive"
  | "recent"
  | "favorites"
  | "shared"
  | "offline"
  | "transfers"
  | "sync"
  | "devices"
  | "storage"
  | "settings"
  | "help";

export interface NavItem {
  id: PageId;
  label: string;
  icon: LucideIcon;
}

export const NAV_ITEMS: NavItem[] = [
  { id: "home", label: "Home", icon: Home },
  { id: "drive", label: "My Drive", icon: FolderOpen },
  { id: "recent", label: "Recent", icon: Clock },
  { id: "favorites", label: "Favorites", icon: Star },
  { id: "shared", label: "Shared", icon: Users },
  { id: "offline", label: "Offline Files", icon: HardDriveDownload },
  { id: "transfers", label: "Transfers", icon: RefreshCw },
  { id: "sync", label: "Sync", icon: TriangleAlert },
  { id: "devices", label: "Devices", icon: MonitorSmartphone },
  { id: "storage", label: "Storage Analytics", icon: PieChart },
  { id: "settings", label: "Settings", icon: Settings },
  { id: "help", label: "Help & Diagnostics", icon: LifeBuoy },
];

export const PAGE_TITLES: Record<PageId, string> = Object.fromEntries(
  NAV_ITEMS.map((n) => [n.id, n.label]),
) as Record<PageId, string>;

/** Cross-module navigation registry so non-React code (toasts, hooks) can switch pages. */
const nav = {
  go: null as ((page: PageId) => void) | null,
  searchFocus: null as (() => void) | null,
  /** Set by other pages to ask My Drive to open a given folder or focus search on mount. */
  pendingDrivePath: null as string | null,
  pendingSearchFocus: false,
  pendingSettingsSection: null as string | null,
};

export function setNavigator(fn: (page: PageId) => void): void {
  nav.go = fn;
}

export function navigate(page: PageId): void {
  nav.go?.(page);
}

export function registerSearchFocus(fn: (() => void) | null): void {
  nav.searchFocus = fn;
}

/** Focuses the drive search box, navigating to My Drive first when needed. */
export function focusSearch(): void {
  if (nav.searchFocus) {
    nav.searchFocus();
    return;
  }
  nav.pendingSearchFocus = true;
  navigate("drive");
}

export function goToFolder(path: string): void {
  nav.pendingDrivePath = path || "/";
  navigate("drive");
}

export function goToSettings(section: string): void {
  nav.pendingSettingsSection = section;
  navigate("settings");
}

export default nav;
