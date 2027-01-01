import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Check, RotateCcw } from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { useHotkeys } from "../hooks/useHotkeys";
import { toast } from "../hooks/useToast";
import { ipc } from "../lib/ipc";
import nav, { errMsg } from "../lib/utils";
import { Button } from "../components/Button";
import { SectionCard, SETTINGS_SECTIONS, SettingsEditorContext, type SettingsEditor } from "../components/settings/common";
import {
  AboutSection,
  AdvancedSection,
  CacheSection,
  EncryptionSection,
  NotificationsSection,
  PrivacySection,
  SyncSection,
  TransfersSection,
  UpdatesSection,
  VirtualDriveSection,
} from "../components/settings/SystemSections";
import { AppearanceSection, GeneralSection, StorageSection } from "../components/settings/GeneralSections";
import { TelegramAccount } from "../components/settings/TelegramAccount";
import { UpdateBadge } from "../components/UpdateBadge";
import type { AppSettings } from "../lib/types";

/** All settings on one scrollable page with section links and a single Save / Reset bar. */
export function SettingsPage() {
  const d = useAppData();
  const saved = d.settings;
  const [draft, setDraft] = useState<AppSettings | null>(null);
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const [issues, setIssues] = useState<string[]>([]);

  // Follow the backend unless the user has unsaved edits.
  useEffect(() => {
    if (saved && !dirty) setDraft(saved);
  }, [saved, dirty]);

  // Deep links from other pages (account chip, mount pill, diagnostics).
  useEffect(() => {
    const target = nav.pendingSettingsSection;
    if (!target) return;
    nav.pendingSettingsSection = null;
    const id = window.setTimeout(() => document.getElementById(`settings-${target}`)?.scrollIntoView({ block: "start" }), 50);
    return () => window.clearTimeout(id);
  }, []);

  const editor = useMemo<SettingsEditor | null>(
    () =>
      draft
        ? {
            draft,
            dirty,
            saving,
            update: (patch) => {
              setDraft((prev) => (prev ? { ...prev, ...patch } : prev));
              setDirty(true);
            },
            reset: () => {
              setDraft(saved);
              setDirty(false);
              setIssues([]);
            },
          }
        : null,
    [draft, dirty, saving, saved],
  );

  const save = async () => {
    if (!draft) return;
    setSaving(true);
    setIssues([]);
    try {
      const result = await ipc.settingsSet(draft);
      if (result.length === 0) {
        setDirty(false);
        await d.reloadSettings();
        toast("success", "Settings saved");
      } else {
        setIssues(result);
        toast("error", "Settings were not saved", `${result.length} validation issue${result.length === 1 ? "" : "s"} reported.`);
      }
    } catch (e) {
      const message = errMsg(e);
      setIssues([message]);
      toast("error", "Settings were not saved", message);
    } finally {
      setSaving(false);
    }
  };

  useHotkeys((e, { mod }) => {
    if (mod && e.key.toLowerCase() === "s" && dirty) {
      e.preventDefault();
      void save();
    }
  });

  if (!editor || !draft) {
    return (
      <div className="space-y-3 p-1" aria-busy="true">
        {Array.from({ length: 6 }, (_, i) => (
          <div key={i} className="skeleton h-24 w-full" />
        ))}
      </div>
    );
  }

  return (
    <SettingsEditorContext.Provider value={editor}>
      <div className="relative flex h-full">
        <nav className="mr-5 hidden w-44 shrink-0 border-r border-border pr-3 lg:block" aria-label="Settings sections">
          <ul className="sticky top-0 space-y-0.5 py-1">
            {SETTINGS_SECTIONS.map((s) => (
              <li key={s.id}>
                <a
                  href={`#settings-${s.id}`}
                  className="block rounded-md px-2.5 py-1.5 text-sm text-muted transition duration-150 hover:bg-panel-2 hover:text-text focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70"
                >
                  {s.title}
                </a>
              </li>
            ))}
          </ul>
        </nav>

        <div className="min-w-0 flex-1 space-y-4 overflow-y-auto pb-24">
          <div>
            <h1 className="text-xl font-semibold tracking-tight">Settings</h1>
            <p className="mt-1 text-sm text-muted">Changes take effect after you save.</p>
          </div>

          {issues.length > 0 && (
            <div className="rounded-xl border border-danger/30 bg-danger/10 p-4" role="alert">
              <div className="text-sm font-semibold text-danger">These values were not accepted</div>
              <ul className="mt-2 list-disc space-y-1 pl-5 text-sm text-danger">
                {issues.map((issue, idx) => (
                  <li key={idx}>{issue}</li>
                ))}
              </ul>
            </div>
          )}

          <Section id="general" title="General" description="Startup, tray behavior and language.">
            <GeneralSection />
          </Section>
          <Section id="appearance" title="Appearance" description="Theme and on-screen privacy.">
            <AppearanceSection />
          </Section>
          <Section id="storage" title="Storage" description="Where files live and how they are split into parts.">
            <StorageSection />
          </Section>
          <Section id="account" title="Telegram account" description="Sign in to use your private channel as the drive.">
            <TelegramAccount />
          </Section>
          <Section id="virtual-drive" title="Virtual drive" description="Mount the drive as a folder or drive letter.">
            <VirtualDriveSection />
          </Section>
          <Section id="sync" title="Synchronization" description="How local changes reach the channel.">
            <SyncSection />
          </Section>
          <Section id="encryption" title="Encryption" description="Vault, name protection and auto-lock.">
            <EncryptionSection />
          </Section>
          <Section id="cache" title="Cache" description="Local copies of drive files.">
            <CacheSection />
          </Section>
          <Section id="transfers" title="Transfers" description="Concurrency, bandwidth and network rules.">
            <TransfersSection />
          </Section>
          <Section id="notifications" title="Notifications" description="What RustiDrive tells you about.">
            <NotificationsSection />
          </Section>
          <Section id="privacy" title="Privacy" description="What is shown on screen and when the vault locks.">
            <PrivacySection />
          </Section>
          <Section id="updates" title="Updates" description="Release checks and installation.">
            <UpdatesSection />
            <UpdateBadge />
          </Section>
          <Section id="advanced" title="Advanced" description="Export or import settings as JSON.">
            <AdvancedSection />
          </Section>
          <Section id="about" title="About" description="Version, platform and licenses.">
            <AboutSection />
          </Section>
        </div>

        {dirty && (
          <div className="absolute inset-x-0 bottom-0 z-10 flex animate-rise items-center justify-end gap-2 border-t border-border bg-panel/95 px-5 py-3 backdrop-blur">
            <span className="mr-auto text-sm text-muted">Unsaved changes</span>
            <Button icon={<RotateCcw size={16} />} onClick={editor.reset} disabled={saving}>
              Reset
            </Button>
            <Button variant="primary" icon={<Check size={16} />} onClick={() => void save()} loading={saving}>
              Save changes
            </Button>
          </div>
        )}
      </div>
    </SettingsEditorContext.Provider>
  );
}

function Section({ id, title, description, children }: { id: string; title: string; description: string; children: ReactNode }) {
  return (
    <SectionCard id={id} title={title} description={description}>
      {children}
    </SectionCard>
  );
}
