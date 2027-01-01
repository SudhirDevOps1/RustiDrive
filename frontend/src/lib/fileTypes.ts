import {
  Archive,
  Braces,
  File,
  FileText,
  Folder,
  type LucideIcon,
  Music,
  ScrollText,
  Table,
  Video,
  Image as ImageIcon,
} from "lucide-react";
import type { NodeDto, NodeStatus } from "./types";
import { baseName } from "./format";

export type FileCategory =
  | "image"
  | "video"
  | "audio"
  | "pdf"
  | "document"
  | "spreadsheet"
  | "archive"
  | "code"
  | "text"
  | "other";

interface CategoryMeta {
  label: string;
  color: string;
  icon: LucideIcon;
}

const SETS: [FileCategory, string][] = [
  ["image", "jpg jpeg png gif webp svg bmp tif tiff ico avif heic heif"],
  ["video", "mp4 mkv mov avi webm m4v mpg mpeg wmv 3gp"],
  ["audio", "mp3 wav flac ogg oga m4a aac opus wma"],
  ["pdf", "pdf"],
  ["document", "doc docx ppt pptx pps odp odt pages numbers key rtf"],
  ["spreadsheet", "xlsx xls xlsm csv ods tsv numbers"],
  ["archive", "zip rar 7z tar gz bz2 xz zst iso tgz"],
  ["code", "js jsx ts tsx json yaml yml toml rs py go java kt kts c cpp h hpp cs rb php swift sh ps1 lua sql html css xml ini conf lock"],
  ["text", "md markdown txt log nfo"],
];

const MAP = new Map<string, FileCategory>();
for (const [cat, exts] of SETS) for (const e of exts.split(" ")) MAP.set(e, cat);

export const CATEGORIES: Record<FileCategory, CategoryMeta> = {
  image: { label: "Image", color: "#a78bfa", icon: ImageIcon },
  video: { label: "Video", color: "#f472b6", icon: Video },
  audio: { label: "Audio", color: "#22d3ee", icon: Music },
  pdf: { label: "PDF", color: "#f87171", icon: ScrollText },
  document: { label: "Document", color: "#60a5fa", icon: FileText },
  spreadsheet: { label: "Spreadsheet", color: "#34d399", icon: Table },
  archive: { label: "Archive", color: "#fbbf24", icon: Archive },
  code: { label: "Code", color: "#c084fc", icon: Braces },
  text: { label: "Text", color: "#94a3b8", icon: FileText },
  other: { label: "File", color: "#8a90ad", icon: File },
};

export function extOf(name: string): string {
  const base = baseName(name);
  const i = base.lastIndexOf(".");
  return i > 0 ? base.slice(i + 1).toLowerCase() : "";
}

export function categoryOf(name: string): FileCategory {
  return MAP.get(extOf(name)) ?? "other";
}

export function categoryMeta(node: Pick<NodeDto, "kind" | "name">): CategoryMeta {
  return node.kind === "folder"
    ? { label: "Folder", color: "#7c3aed", icon: Folder }
    : CATEGORIES[categoryOf(node.name)];
}

export const STATUS_META: Record<string, { label: string; tone: "success" | "warning" | "danger" | "muted" | "accent" }> = {
  synced: { label: "Synced", tone: "success" },
  pending: { label: "Pending upload", tone: "warning" },
  uploading: { label: "Uploading", tone: "accent" },
  conflict: { label: "Conflict", tone: "danger" },
  unavailable: { label: "Unavailable offline", tone: "muted" },
};

export function statusMeta(status: NodeStatus | string) {
  return STATUS_META[status] ?? { label: status || "Unknown", tone: "muted" as const };
}
