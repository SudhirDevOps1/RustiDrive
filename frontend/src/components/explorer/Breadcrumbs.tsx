import { ChevronRight, Home } from "lucide-react";
import { cn } from "../../lib/utils";
import { pathSegments } from "../../lib/format";

/** Breadcrumb trail; each crumb is a button. The last one is the current folder. */
export function Breadcrumbs({ path, onNavigate }: { path: string; onNavigate: (path: string) => void }) {
  const segments = pathSegments(path);
  return (
    <nav aria-label="Folder path" className="no-scrollbar flex min-w-0 items-center gap-0.5 overflow-x-auto">
      {segments.map((seg, i) => {
        const last = i === segments.length - 1;
        const Icon = i === 0 ? Home : undefined;
        return (
          <span key={seg.path} className="flex shrink-0 items-center gap-0.5">
            {i > 0 && <ChevronRight size={14} className="text-muted/70" />}
            <button
              type="button"
              onClick={() => !last && onNavigate(seg.path)}
              aria-current={last ? "page" : undefined}
              disabled={last}
              title={seg.path}
              className={cn(
                "flex h-7 items-center gap-1.5 rounded-md px-2 text-sm transition duration-150",
                "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70",
                last ? "font-medium text-text" : "text-muted hover:bg-panel-2 hover:text-text",
              )}
            >
              {Icon && <Icon size={16} />}
              {seg.label}
            </button>
          </span>
        );
      })}
    </nav>
  );
}
