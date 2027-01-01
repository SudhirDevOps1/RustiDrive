import { Download, Star, X } from "lucide-react";
import { Badge, KeyValue, Skeleton, type Tone } from "../Card";
import { Button, IconButton } from "../Button";
import { FileIcon } from "../FileIcon";
import { categoryOf, CATEGORIES, extOf, statusMeta } from "../../lib/fileTypes";
import { fmtBytes, fmtDate, parentOf, relTime, shortHash } from "../../lib/format";
import { useAsync } from "../../hooks/useAsync";
import { ipc } from "../../lib/ipc";
import type { NodeDto } from "../../lib/types";

export interface DetailsPanelProps {
  node: NodeDto;
  busy: boolean;
  privacyMode: boolean;
  restrictPreviews: boolean;
  encryptedCache: boolean;
  protectNames: boolean;
  onClose: () => void;
  onDownload: () => void;
  onToggleFavorite: () => void;
  onTogglePin: () => void;
}

/** Metadata and preview for a single node. Remounted per node (key = path) so its state resets. */
export function DetailsPanel(p: DetailsPanelProps) {
  const { node } = p;
  const isFolder = node.kind === "folder";
  const category = categoryOf(node.name);
  const canPreview = !isFolder && category === "image" && !p.privacyMode && !p.restrictPreviews && node.cached;
  const thumb = useAsync(() => ipc.previewThumbnail(node.path), [node.path, canPreview]);
  const status = statusMeta(node.status);

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center justify-between border-b border-border px-4 py-3">
        <h2 className="truncate text-sm font-semibold">Details</h2>
        <IconButton label="Close details" icon={<X size={16} />} onClick={p.onClose} />
      </div>

      <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-4 py-4">
        <div className="flex flex-col items-center rounded-xl border border-border bg-panel-2/50 p-4 text-center">
          {canPreview && thumb.loading && <Skeleton className="mb-3 h-40 w-full" />}
          {canPreview && !thumb.loading && thumb.data ? (
            <img src={thumb.data} alt={p.privacyMode ? "Preview" : node.name} className="mb-3 max-h-40 w-full rounded-lg object-contain" />
          ) : (
            <div className="mb-3 flex h-28 w-full items-center justify-center">
              <FileIcon node={node} size={44} />
            </div>
          )}
          {canPreview && !thumb.loading && !thumb.data && (
            <p className="mb-2 text-xs text-muted">No preview available{thumb.error ? `: ${thumb.error}` : " for this file"}.</p>
          )}
          {!isFolder && category === "image" && !canPreview && (
            <p className="mb-2 text-xs text-muted">
              {p.privacyMode ? "Previews are hidden while privacy mode is on." : p.restrictPreviews ? "Previews are disabled in Settings → Privacy." : "Download the file once to enable a preview."}
            </p>
          )}
          <div className="w-full truncate px-1 text-sm font-medium" title={node.name}>
            {p.privacyMode ? "••••••••" : node.name}
          </div>
          <div className="mt-1 flex flex-wrap justify-center gap-1.5">
            <Badge tone={status.tone as Tone} dot>
              {status.label}
            </Badge>
            {node.favorite && <Badge tone="warning">Favorite</Badge>}
            {node.offline && <Badge tone="success">Available offline</Badge>}
            {node.cached && <Badge tone="accent">Cached</Badge>}
            {p.protectNames && <Badge tone="neutral">Name protected</Badge>}
          </div>
        </div>

        {!p.privacyMode && (
          <div className="grid grid-cols-2 gap-2">
            <Button icon={<Download size={16} />} onClick={p.onDownload} disabled={p.busy}>
              Download
            </Button>
            <Button icon={<Star size={16} />} onClick={p.onToggleFavorite} disabled={p.busy}>
              {node.favorite ? "Unfavorite" : "Favorite"}
            </Button>
            <Button className="col-span-2" onClick={p.onTogglePin} disabled={p.busy}>
              {node.offline ? "Remove offline pin" : "Pin for offline use"}
            </Button>
          </div>
        )}

        <section>
          <h3 className="mb-2 text-xs font-semibold tracking-wider text-muted uppercase">Properties</h3>
          <KeyValue
            items={[
              { label: "Type", value: isFolder ? "Folder" : `${CATEGORIES[category].label}${extOf(node.name) ? ` (.${extOf(node.name)})` : ""}` },
              { label: "Size", value: isFolder ? "—" : fmtBytes(node.size) },
              { label: "Location", value: <span className="font-mono text-xs break-all">{parentOf(node.path) || "/"}</span> },
              { label: "Modified", value: <span>{fmtDate(node.mtime)}<span className="text-muted"> · {relTime(node.mtime)}</span></span> },
              { label: "Created", value: fmtDate(node.ctime) },
              { label: "Version", value: node.version },
              { label: "Modified by", value: node.modifiedBy || "—" },
            ]}
          />
        </section>

        <section>
          <h3 className="mb-2 text-xs font-semibold tracking-wider text-muted uppercase">Security</h3>
          <KeyValue
            items={[
              { label: "Cache", value: p.encryptedCache ? "Encrypted at rest" : "Not encrypted" },
              { label: "Names", value: p.protectNames ? "Protected by vault" : "Stored as plain text" },
              ...(isFolder
                ? []
                : [{ label: "Checksum", value: <span className="font-mono text-xs">{shortHash(node.checksum)}</span> }]),
            ]}
          />
          {!isFolder && <ChecksumVerifier path={node.path} disabled={p.busy} />}
        </section>
      </div>
    </div>
  );
}

/** Verifies the stored content against its checksum via drive_check_checksum. */
function ChecksumVerifier({ path, disabled }: { path: string; disabled: boolean }) {
  const check = useAsync(() => ipc.driveCheckChecksum(path), []);
  return (
    <div className="mt-3">
      <Button size="sm" loading={check.loading} disabled={disabled || check.loading} onClick={() => void check.reload()}>
        Verify checksum
      </Button>
      {check.error && <p className="mt-2 text-xs text-danger">Verification failed: {check.error}</p>}
      {check.data && (
        <div className={`mt-2 rounded-lg border p-3 text-xs ${check.data.ok ? "border-success/30 bg-success/10" : "border-danger/30 bg-danger/10"}`}>
          <div className={`font-semibold ${check.data.ok ? "text-success" : "text-danger"}`}>
            {check.data.ok ? "Checksum matches" : "Checksum mismatch"}
          </div>
          <dl className="mt-1 grid grid-cols-[64px_minmax(0,1fr)] gap-y-1">
            <dt className="text-muted">Actual</dt>
            <dd className="font-mono break-all">{check.data.actual}</dd>
            <dt className="text-muted">Expected</dt>
            <dd className="font-mono break-all">{check.data.expected ?? "Not recorded"}</dd>
          </dl>
        </div>
      )}
    </div>
  );
}

