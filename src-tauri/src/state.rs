//! Application state shared by all Tauri commands.

use std::sync::{Arc, Mutex, RwLock};

use rustidrive_app_core::{config::AppSettings, device, paths::AppPaths, Result};
use rustidrive_cache_engine::CacheEngine;
use rustidrive_encryption::MasterKey;
use rustidrive_metadata_store::{MetadataRepository, SqliteRepository};
use rustidrive_storage_engine::{local::LocalProvider, ObjectStore, StorageProvider};
use rustidrive_transfer_engine::{TransferEngine, TransferEngineConfig};

/// Slot holding the unlocked master key. Cloned into key sources used by the engines.
pub type KeySlot = Arc<Mutex<Option<MasterKey>>>;

pub struct AppState {
    pub paths: AppPaths,
    pub settings: RwLock<AppSettings>,
    pub repo: Arc<dyn MetadataRepository>,
    pub store: RwLock<Arc<ObjectStore>>,
    /// `"local"`, `"telegram"` or `"memory"`.
    pub provider_kind: RwLock<&'static str>,
    pub transfers: Arc<TransferEngine>,
    pub cache: RwLock<Arc<CacheEngine>>,
    pub vault: RwLock<Option<rustidrive_encryption::Vault>>,
    pub key: KeySlot,
    pub device: rustidrive_app_core::device::Device,
    pub mount: Mutex<Option<rustidrive_filesystem::MountedFs>>,
    pub mount_error: RwLock<Option<String>>,
    pub telegram: RwLock<Option<Arc<rustidrive_telegram_provider::TelegramSession>>>,
    pub telegram_provider: RwLock<Option<Arc<rustidrive_telegram_provider::TelegramProvider>>>,
    pub sync_revision: RwLock<Option<u64>>,
    pub last_sync: RwLock<Option<i64>>,
    pub qr_cancel: Mutex<Option<tokio_util::sync::CancellationToken>>,
    pub last_update: RwLock<Option<rustidrive_update_engine::UpdateInfo>>,
    pub vault_created_at_boot: bool,
}

pub fn key_source(slot: &KeySlot) -> rustidrive_transfer_engine::engine::KeySource {
    let slot = Arc::clone(slot);
    Arc::new(move || slot.lock().expect("key slot").clone())
}

impl AppState {
    /// Opens settings, the metadata database, the local fallback provider, the cache and the
    /// transfer engine. The vault file is read but never unlocked automatically.
    pub async fn bootstrap() -> Result<Self> {
        let paths = AppPaths::resolve()?;
        rustidrive_app_core::logging::init(&paths.log_dir)?;
        let settings = AppSettings::load(&paths.settings_file())?;
        let repo: Arc<dyn MetadataRepository> = Arc::new(SqliteRepository::open(&paths.database_file())?);
        let device = device::load_or_create(&paths.device_id_file())?;
        let now = chrono::Utc::now().timestamp_millis();
        repo.upsert_device(&rustidrive_metadata_store::Device { id: device.id.clone(), name: device.name.clone(), os: device::os_name(), created_at: now, last_seen: now, removed: false, session_hint: "RustiDrive".into() }).await?;

        // Until a Telegram account is connected, a local folder inside the data directory is the
        // storage backend: fully functional, private, and clearly labelled in the UI.
        let local = Arc::new(LocalProvider::new(paths.data_dir.join("local-store"))?);
        let store = Arc::new(ObjectStore::new(local as Arc<dyn StorageProvider>));
        let key: KeySlot = Arc::new(Mutex::new(None));
        let transfers = TransferEngine::new(Arc::clone(&repo), Arc::clone(&store), key_source(&key), device.id.clone());
        transfers.set_config(TransferEngineConfig { max_concurrent: settings.max_concurrent as usize, requested_part_bytes: settings.part_size_mib * 1024 * 1024 });
        transfers.start().await;
        let cache_key = cache_key(&paths).await?;
        let cache = Arc::new(CacheEngine::new(paths.cache_dir.clone(), Arc::clone(&repo), settings.cache_limit_bytes, cache_key)?);
        let vault = rustidrive_encryption::Vault::load(&paths.vault_file()).map_err(|e| rustidrive_app_core::RustDriveError::Other(e.to_string()))?;
        let vault_created_at_boot = vault.is_none();
        Ok(Self {
            paths,
            settings: RwLock::new(settings),
            repo,
            store: RwLock::new(store),
            provider_kind: RwLock::new("local"),
            transfers,
            cache: RwLock::new(cache),
            vault: RwLock::new(vault),
            key,
            device,
            mount: Mutex::new(None),
            mount_error: RwLock::new(None),
            telegram: RwLock::new(None),
            telegram_provider: RwLock::new(None),
            sync_revision: RwLock::new(None),
            last_sync: RwLock::new(None),
            qr_cancel: Mutex::new(None),
            last_update: RwLock::new(None),
            vault_created_at_boot,
        })
    }

    pub fn is_unlocked(&self) -> bool {
        self.key.lock().expect("key slot").is_some()
    }

    pub fn master_key(&self) -> Option<MasterKey> {
        self.key.lock().expect("key slot").clone()
    }

    /// Rebuilds the object store around `provider` (used when the Telegram account connects).
    pub fn set_provider(&self, provider: Arc<dyn StorageProvider>, kind: &'static str) {
        *self.store.write().expect("store") = Arc::new(ObjectStore::new(provider));
        *self.provider_kind.write().expect("kind") = kind;
    }
}

/// Cache encryption key: random, stored in the OS credential store when available, otherwise in
/// a 0600 file next to the database.
async fn cache_key(paths: &AppPaths) -> Result<Option<MasterKey>> {
    let file = paths.cache_key_file();
    if let Ok(bytes) = tokio::fs::read(&file).await {
        if bytes.len() == 32 {
            let mut k = [0u8; 32];
            k.copy_from_slice(&bytes);
            return Ok(Some(MasterKey::from_bytes(k)));
        }
    }
    let k = MasterKey::generate();
    rustidrive_app_core::paths::atomic_write(&file, k.expose())?;
    Ok(Some(k))
}
