import { useEffect, useState, type ReactElement } from "react";
import { AppDataContext, useAppDataState } from "./hooks/useAppData";
import { useHotkeys } from "./hooks/useHotkeys";
import { TransfersContext } from "./hooks/useTransfers";
import { focusSearch, setNavigator, type PageId } from "./lib/utils";
import { Sidebar } from "./components/Sidebar";
import { TopBar } from "./components/TopBar";
import { Toaster } from "./components/Toaster";
import { VaultOverlay } from "./components/VaultOverlay";
import { HomePage } from "./pages/HomePage";
import { DrivePage } from "./pages/DrivePage";
import { FavoritesPage, OfflinePage, RecentPage, SharedPage } from "./pages/CollectionPages";
import { TransfersPage } from "./pages/TransfersPage";
import { DevicesPage, SyncPage } from "./pages/SyncPage";
import { StoragePage } from "./pages/StoragePage";
import { SettingsPage } from "./pages/SettingsPage";
import { DiagnosticsPage } from "./pages/DiagnosticsPage";

const PAGES: Record<PageId, () => ReactElement> = {
  home: HomePage,
  drive: DrivePage,
  recent: RecentPage,
  favorites: FavoritesPage,
  shared: SharedPage,
  offline: OfflinePage,
  transfers: TransfersPage,
  sync: SyncPage,
  devices: DevicesPage,
  storage: StoragePage,
  settings: SettingsPage,
  help: DiagnosticsPage,
};

/** Single-window shell: sidebar navigation, top bar, the active page, the vault gate and toasts. */
export default function App() {
  const data = useAppDataState();
  const [page, setPage] = useState<PageId>("home");

  useEffect(() => {
    setNavigator(setPage);
    return () => setNavigator(() => undefined);
  }, []);

  useHotkeys((e, { mod }) => {
    if (mod && e.key.toLowerCase() === "k") {
      e.preventDefault();
      focusSearch();
    }
  });

  const Page = PAGES[page] ?? HomePage;

  return (
    <AppDataContext.Provider value={data}>
      <TransfersContext.Provider value={data.feed}>
        <div className="flex h-full w-full overflow-hidden">
          <Sidebar page={page} onNavigate={setPage} />
          <div className="flex min-w-0 flex-1 flex-col">
            <TopBar />
            <main className="relative min-h-0 flex-1 overflow-hidden p-5">
              <Page />
            </main>
          </div>
        </div>
        <VaultOverlay />
        <Toaster />
      </TransfersContext.Provider>
    </AppDataContext.Provider>
  );
}

