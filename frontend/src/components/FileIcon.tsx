import { Star } from "lucide-react";
import { cn } from "../lib/utils";
import { categoryMeta } from "../lib/fileTypes";
import type { NodeDto } from "../lib/types";

/** Icon for a node, colored by file category. Favorite folders are filled with the accent color. */
export function FileIcon({ node, size = 20, className }: { node: Pick<NodeDto, "kind" | "name" | "favorite">; size?: number; className?: string }) {
  const meta = categoryMeta(node);
  const Icon = meta.icon;
  const isFolder = node.kind === "folder";
  return (
    <span className={cn("inline-flex shrink-0 items-center justify-center", className)} aria-hidden="true">
      <Icon
        size={size}
        style={{ color: meta.color }}
        fill={isFolder ? (node.favorite ? "#7c3aed" : "currentColor") : "none"}
        fillOpacity={isFolder ? (node.favorite ? 0.9 : 0.22) : 0}
        strokeWidth={1.75}
      />
    </span>
  );
}

/** Tiny star shown next to favorited files. */
export function FavoriteMark({ className, size = 12 }: { className?: string; size?: number }) {
  return <Star size={size} className={cn("shrink-0 text-warning", className)} fill="currentColor" aria-label="Favorite" />;
}

