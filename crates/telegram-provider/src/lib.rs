//! # rustidrive-telegram-provider
//!
//! Telegram MTProto storage backend built on `grammers` (pure Rust, actively maintained).
//!
//! * [`auth`] — account lifecycle (phone code, QR login, two-step verification, sessions).
//! * [`provider`] — [`StorageProvider`] over a private channel: streamed, resumable part
//!   uploads in 512 KiB chunks, ranged downloads, flood-wait handling, deletion.
//! * [`limits`] — verified per-account limits (never "unlimited").
//!
//! Telegram is a transport. Nothing else in the workspace knows about it.

pub mod auth;
pub mod flood;
pub mod limits;
pub mod provider;
pub mod session;

pub use auth::{AccountState, SessionInfo, TelegramSession, UserInfo};
pub use limits::{part_limit, DEFAULT_PART_BYTES};
pub use provider::{TelegramProvider, UploadResume};
