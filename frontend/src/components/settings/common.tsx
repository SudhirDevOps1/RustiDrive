import { createContext, useContext, type ReactNode } from "react";
import { Toggle } from "../Input";
import type { AppSettings } from "../../lib/types";

export interface SettingsEditor {
  /** Working copy; equals the saved settings until the user changes something. */
  draft: AppSettings;
  dirty: boolean;
  saving: boolean;
  update: (patch: Partial<AppSettings>) => void;
  reset: () => void;
}

/** Provided by SettingsPage so every section edits the same draft and the single Save button persists it. */
export const SettingsEditorContext = createContext<SettingsEditor | null>(null);

export function useSettingsEditor(): SettingsEditor {
  const value = useContext(SettingsEditorContext);
  if (!value) throw new Error("Settings sections must be rendered inside SettingsPage");
  return value;
}

export const SETTINGS_SECTIONS: Array<{ id: string; title: string }> = [
  { id: "general", title: "General" },
  { id: "appearance", title: "Appearance" },
  { id: "storage", title: "Storage" },
  { id: "account", title: "Telegram account" },
  { id: "virtual-drive", title: "Virtual drive" },
  { id: "sync", title: "Synchronization" },
  { id: "encryption", title: "Encryption" },
  { id: "cache", title: "Cache" },
  { id: "transfers", title: "Transfers" },
  { id: "notifications", title: "Notifications" },
  { id: "privacy", title: "Privacy" },
  { id: "updates", title: "Updates" },
  { id: "advanced", title: "Advanced" },
  { id: "about", title: "About" },
];

export function SectionCard({ id, title, description, children, actions }: { id: string; title: string; description?: string; children: ReactNode; actions?: ReactNode }) {
  return (
    <section id={`settings-${id}`} className="card scroll-mt-4 p-5">
      <div className="mb-4 flex items-start justify-between gap-4">
        <div>
          <h2 className="text-md font-semibold">{title}</h2>
          {description && <p className="mt-0.5 text-sm text-muted">{description}</p>}
        </div>
        {actions}
      </div>
      <div className="space-y-4">{children}</div>
    </section>
  );
}

/** Labelled setting row with the control on the right. */
export function SettingRow({ title, description, children, stack }: { title: string; description?: string; children: ReactNode; stack?: boolean }) {
  return (
    <div className={`flex gap-4 ${stack ? "flex-col" : "items-center justify-between"}`}>
      <div className="min-w-0 flex-1">
        <div className="text-sm font-medium">{title}</div>
        {description && <div className="mt-0.5 text-xs leading-relaxed text-muted">{description}</div>}
      </div>
      <div className={`shrink-0 ${stack ? "w-full" : ""}`}>{children}</div>
    </div>
  );
}

export function ToggleRow(props: { title: string; description?: string; checked: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <SettingRow title={props.title} description={props.description}>
      <Toggle checked={props.checked} onChange={props.onChange} label={props.title} disabled={props.disabled} />
    </SettingRow>
  );
}


/** Read-only value row (e.g. provider name). */
export function ValueRow({ title, value }: { title: string; value: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4">
      <div className="text-sm font-medium">{title}</div>
      <div className="shrink-0 text-sm text-muted">{value}</div>
    </div>
  );
}
