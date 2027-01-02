/* RustiDrive UI preview harness: mocks the Tauri IPC bridge so the built frontend can be
 * rendered in a normal browser (screenshots, visual review, smoke tests).
 * Loaded before the app bundle by scripts/ui-preview/preview.mjs. Never shipped in the app. */
(() => {
  const callbacks = new Map();
  let nextId = 1;
  const listeners = new Map();

  const now = Date.now();
  const day = 86400000;
  const node = (id, name, parent, kind, size, agoDays, extra = {}) => ({
    id,
    path: (parent === "/" ? "" : parent) + "/" + name,
    name,
    parent,
    kind,
    size,
    mtime: now - agoDays * day,
    ctime: now - (agoDays + 30) * day,
    favorite: false,
    offline: false,
    cached: false,
    status: "synced",
    version: 1,
    modifiedBy: "desktop-7f3a",
    checksum: null,
    ...extra,
  });

  const ROOT = [
    node(2, "Documents", "/", "folder", 0, 0.2),
    node(3, "Photos", "/", "folder", 0, 1.4, { favorite: true }),
    node(4, "Projects", "/", "folder", 0, 3.1),
    node(5, "Backups", "/", "folder", 0, 12),
    node(6, "Design", "/", "folder", 0, 6.5),
    node(7, "Invoices 2026", "/", "folder", 0, 40),
    node(8, "RustiDrive Roadmap.pdf", "/", "file", 2_411_520, 0.1, { favorite: true, offline: true, cached: true }),
    node(9, "Meeting notes.md", "/", "file", 18_204, 0.6),
    node(10, "Budget Q4.xlsx", "/", "file", 842_112, 2.2),
    node(11, "Keynote final.mp4", "/", "file", 1_741_822_976, 4.8, { offline: true, cached: true }),
    node(12, "Contracts.zip", "/", "file", 64_851_200, 9, { status: "uploading" }),
  ];
  const FOLDERS = {
    "/Documents": [
      node(21, "Passport scan.pdf", "/Documents", "file", 3_145_728, 5, { favorite: true }),
      node(22, "Resume.pdf", "/Documents", "file", 412_672, 20),
      node(23, "Insurance", "/Documents", "folder", 0, 60),
      node(24, "Tax returns", "/Documents", "folder", 0, 95),
    ],
    "/Photos": [
      node(31, "IMG_0421.jpg", "/Photos", "file", 4_718_592, 1.4, { favorite: true, cached: true }),
      node(32, "IMG_0422.jpg", "/Photos", "file", 5_032_960, 1.4, { cached: true }),
      node(33, "IMG_0423.jpg", "/Photos", "file", 4_404_019, 1.5, { cached: true }),
      node(34, "Iceland trip", "/Photos", "folder", 0, 3),
      node(35, "Family", "/Photos", "folder", 0, 30),
    ],
  };
  for (const [parent, kids] of Object.entries(FOLDERS)) {
    for (const k of kids) FOLDERS[k.path] = FOLDERS[k.path] ?? (k.kind === "folder" ? [node(k.id * 10 + 1, "Readme.txt", k.path, "file", 1024, 9)] : []);
  }

  const transfers = [
    { id: "t-1", kind: "upload", path: "/Contracts.zip", local: "C:\\Users\\Asha\\Documents\\Contracts.zip", state: "active", bytesDone: 41_943_040, total: 64_851_200, error: null, createdAt: now - 90_000, finishedAt: null, priority: 1, attempts: 1 },
    { id: "t-2", kind: "download", path: "/Keynote final.mp4", local: "C:\\Users\\Asha\\Downloads\\Keynote final.mp4", state: "active", bytesDone: 1_289_748_992, total: 1_741_822_976, error: null, createdAt: now - 240_000, finishedAt: null, priority: 0, attempts: 1 },
    { id: "t-3", kind: "upload", path: "/Photos/Iceland trip/IMG_0911.jpg", local: "C:\\Users\\Asha\\Pictures\\IMG_0911.jpg", state: "queued", bytesDone: 0, total: 5_554_176, error: null, createdAt: now - 30_000, finishedAt: null, priority: 0, attempts: 0 },
    { id: "t-4", kind: "upload", path: "/Projects/website-v2.tar", local: "D:\\work\\website-v2.tar", state: "paused", bytesDone: 734_003_200, total: 1_932_735_283, error: null, createdAt: now - 3600_000, finishedAt: null, priority: 2, attempts: 2 },
    { id: "t-5", kind: "download", path: "/Documents/Passport scan.pdf", local: "C:\\Users\\Asha\\Downloads\\Passport scan.pdf", state: "failed", bytesDone: 1_048_576, total: 3_145_728, error: "Network unreachable", createdAt: now - 7200_000, finishedAt: null, priority: 1, attempts: 3 },
    { id: "t-6", kind: "upload", path: "/Photos/IMG_0421.jpg", local: "C:\\Users\\Asha\\Pictures\\IMG_0421.jpg", state: "done", bytesDone: 4_718_592, total: 4_718_592, error: null, createdAt: now - day, finishedAt: now - day + 40_000, priority: 0, attempts: 1 },
    { id: "t-7", kind: "download", path: "/Budget Q4.xlsx", local: "C:\\Users\\Asha\\Downloads\\Budget Q4.xlsx", state: "done", bytesDone: 842_112, total: 842_112, error: null, createdAt: now - 2 * day, finishedAt: now - 2 * day + 9_000, priority: 0, attempts: 1 },
  ];

  const settings = {
    theme: "dark",
    startMinimized: false,
    closeToTray: true,
    showNotifications: true,
    language: "en",
    autoMount: true,
    driveLetter: "T",
    mountPoint: "T:",
    driveLabel: "RustiDrive",
    autoLockSecs: 900,
    lockOnSleep: true,
    protectNames: true,
    encryptedCache: true,
    privacyMode: false,
    restrictPreviews: false,
    cacheLimitBytes: 2 * 1024 ** 3,
    autoSync: true,
    syncIntervalSecs: 300,
    maxConcurrent: 3,
    uploadLimitBps: null,
    downloadLimitBps: null,
    meteredNetworkAllowed: false,
    pauseOnBattery: false,
    notifyOnComplete: true,
    apiId: 1234567,
    channelTitle: "RustiDrive Vault",
    partSizeMib: 1900,
    checkUpdates: true,
    skippedUpdateVersion: null,
  };

  const data = {
    account_status: { state: "ready", phone: "+91 ••••• •48213", user: { id: 1, name: "Asha Verma", username: "ashaverma", premium: false }, apiId: 1234567, provider: "telegram", channelTitle: "RustiDrive Vault", premium: false },
    vault_status: { created: true, unlocked: true, keyId: "k-9f2c1a", protectNames: true, autoLockSecs: 900 },
    drive_list: (a) => (a?.path === "/" || !a?.path ? ROOT : (FOLDERS[a.path] ?? [])),
    drive_recent: () => [ROOT[6], ROOT[7], ROOT[8], ROOT[10], ROOT[0]],
    drive_favorites: () => [ROOT[1], ROOT[6], ...FOLDERS["/Photos"].slice(0, 1)],
    drive_offline: () => [ROOT[6], ROOT[9]],
    drive_conflicts: () => [],
    drive_duplicates: () => [],
    drive_search: () => [],
    storage_overview: { usedBytes: 18_446_744_073, fileCount: 1284, folderCount: 96, provider: "telegram", partLimitBytes: 1992294400, premium: false, note: "Telegram premium account: files up to 4 GiB per part are not assumed; uploads are split in 1900 MiB parts." },
    transfers_list: () => transfers,
    transfers_speed_history: () => Array.from({ length: 24 }, (_, i) => ({ t: now - (23 - i) * 3600_000, up: Math.round(4e6 + 3e6 * Math.abs(Math.sin(i / 3))), down: Math.round(9e6 + 6e6 * Math.abs(Math.cos(i / 4))) })),
    cache_stats: { usedBytes: 3_221_225_472, maxBytes: 2 * 1024 ** 3, entries: 412, pinnedBytes: 1_741_822_976, dirtyBytes: 0, encrypted: true },
    sync_status: { lastSync: now - 95_000, inProgress: false, pendingChanges: 2, devices: [
      { id: "desktop-7f3a", name: "Asha Desktop", os: "Windows 11", createdAt: now - 90 * day, lastSeen: now - 60_000, removed: false, sessionHint: "RustiDrive" },
      { id: "laptop-c21d", name: "Work laptop", os: "Windows 11", createdAt: now - 40 * day, lastSeen: now - 3 * 3600_000, removed: false, sessionHint: "RustiDrive" },
      { id: "phone-9ab0", name: "Phone", os: "Android", createdAt: now - 12 * day, lastSeen: now - 2 * day, removed: false, sessionHint: "RustiDrive" },
    ], revision: 184, provider: "telegram" },
    mount_status: { mounted: true, mountPoint: "T:\\", backend: "winfsp", error: null },
    mount_health: { winfspFound: true, fuseAvailable: false, detail: "WinFsp detected" },
    settings_get: settings,
    app_info: { version: "1.0.0-rc.3", os: "Windows 11 (26100)", arch: "x86_64", provider: "telegram", deviceId: "desktop-7f3a" },
    update_check: { currentVersion: "1.0.0-rc.3", update: null },
    account_sessions: { sessions: [
      { hash: 1, appName: "RustiDrive", deviceModel: "Desktop", created: now - 90 * day, isCurrent: true },
      { hash: 2, appName: "Telegram Web", deviceModel: "Chrome", created: now - 4 * day, isCurrent: false },
    ], note: "2 sessions" },
    diag_report: "RustiDrive diagnostics 1.0.0-rc.3\nOS: Windows 11 (26100) x86_64\nProvider: telegram (premium: false)\nMount: T:\\ via winfsp\nCache: 3.0 GiB / 2.0 GiB limit (encrypted)\nRecent log (redacted):\n  INFO sync complete applied=0 published=false revision=184\n  INFO transfer finished id=t-6\n  WARN flood wait 7s (provider)\n",
    preview_thumbnail: () => null,
    account_qr_stop: () => null,
  };

  // `?fresh` renders the first-run state: no Telegram account, no vault, local-only storage.
  if (location.search.includes("fresh")) {
    Object.assign(data, {
      account_status: { state: "logged_out", phone: null, user: null, apiId: null, provider: "local", channelTitle: "", premium: false },
      vault_status: { created: false, unlocked: false, keyId: null, protectNames: false, autoLockSecs: null },
      storage_overview: { usedBytes: 0, fileCount: 0, folderCount: 0, provider: "local", partLimitBytes: 0, premium: false, note: "Local folder (size limited only by free disk space). Sign in to Telegram to use your channel as cloud storage." },
      sync_status: { lastSync: null, inProgress: false, pendingChanges: 0, devices: [{ id: "desktop-7f3a", name: "DESKTOP-7F3A", os: "Windows", createdAt: now - 60000, lastSeen: now, removed: false, sessionHint: "RustiDrive" }], revision: null, provider: "local" },
      mount_status: { mounted: false, mountPoint: "T:\\", backend: "winfsp", error: "Drive not mounted" },
      mount_health: { winfspFound: true, fuseAvailable: false, detail: "WinFsp detected" },
      transfers_list: () => [],
      transfers_speed_history: () => [],
      drive_recent: () => [],
      drive_favorites: () => [],
      drive_offline: () => [],
      drive_list: () => [],
      app_info: { version: "1.0.0", os: "Windows 11 (26100)", arch: "x86_64", provider: "local", deviceId: "desktop-7f3a" },
      update_check: { currentVersion: "1.0.0", update: null },
    });
    settings.apiId = null;
    settings.protectNames = false;
    settings.encryptedCache = false;
    settings.autoLockSecs = null;
    data.cache_stats = { usedBytes: 0, maxBytes: 2 * 1024 ** 3, entries: 0, pinnedBytes: 0, dirtyBytes: 0, encrypted: false };
  }

  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback(cb, once = false) {
      const id = nextId++;
      callbacks.set(id, cb);
      return id;
    },
    unregisterListener() {},
    unregisterCallback(id) {
      callbacks.delete(id);
    },
    convertFileSrc: (p) => p,
    invoke: async (cmd, args) => {
      if (cmd === "plugin:event|listen") {
        const id = nextId++;
        listeners.set(id, { event: args?.event, handler: args?.handler });
        return id;
      }
      if (cmd === "plugin:event|unlisten") {
        listeners.delete(args?.eventId);
        return null;
      }
      if (cmd === "plugin:event|emit") {
        for (const l of listeners.values()) if (l.event === args?.event) callbacks.get(l.handler)?.({ event: l.event, id: 1, payload: args?.payload });
        return null;
      }
      if (cmd === "plugin:event|listen") return nextId++;
      if (cmd.startsWith("plugin:notification|")) return cmd.endsWith("is_permission_granted") ? true : null;
      if (cmd === "plugin:dialog|open") return null;
      if (cmd.startsWith("plugin:window|")) {
        if (cmd.endsWith("inner_size")) return { width: 1380, height: 900 };
        if (cmd.endsWith("scale_factor")) return 1;
        if (cmd.endsWith("inner_position") || cmd.endsWith("cursor_position")) return { x: 0, y: 0 };
        return null;
      }
      const fn = data[cmd];
      if (!fn) {
        console.warn("[preview] unmocked command", cmd);
        return null;
      }
      // Small delay so loading skeletons are exercised the same way as in the app.
      await new Promise((r) => setTimeout(r, 60));
      return typeof fn === "function" ? fn(args) : structuredClone(fn);
    },
  };
})();
