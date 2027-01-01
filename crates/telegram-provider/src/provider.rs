//! `StorageProvider` implementation backed by a private Telegram channel.
//!
//! Layout on Telegram: every stored part is one document message in the private storage
//! channel. Small tagged blobs (index snapshots, thumbnails) are captioned with their tag so
//! they can be found later. Uploads stream in 512 KiB chunks with bounded parallelism and are
//! resumable through an opaque `resume_state` (`file_id` + completed chunk ids).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine;
use grammers_client::{message::InputMessage, Client};
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;
use rustidrive_app_core::{RustDriveError, Result};
use rustidrive_storage_engine::provider::{checksum, Capabilities, HealthStatus, PartProgress, StorageProvider, StoredPart};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncRead;
use tracing::{debug, info, warn};

use crate::auth::TelegramSession;
use crate::flood::{classify, FloodGate};
use crate::limits::{self, STREAM_CHUNK_BYTES};
use rand::RngCore;

/// Opaque per-upload resume state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UploadResume {
    pub file_id: i64,
    pub done: Vec<i32>,
}

/// Number of concurrent `saveBigFilePart` workers per upload.
pub const UPLOAD_WORKERS: usize = 4;

pub struct TelegramProvider {
    session: Arc<TelegramSession>,
    channel: tokio::sync::RwLock<Option<PeerRef>>,
    premium: AtomicBool,
    used_bytes: AtomicU64,
}

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

impl TelegramProvider {
    pub async fn new(session: Arc<TelegramSession>, stored_channel: Option<&str>) -> Result<Self> {
        let premium = session.me().await.map(|u| u.premium).unwrap_or(false);
        let channel = stored_channel.map(crate::auth::parse_peer_ref).transpose()?;
        Ok(Self { session, channel: tokio::sync::RwLock::new(channel), premium: AtomicBool::new(premium), used_bytes: AtomicU64::new(0) })
    }

    pub fn client(&self) -> &Client {
        self.session.client()
    }

    pub fn flood(&self) -> Arc<FloodGate> {
        self.session.flood_gate()
    }

    pub fn is_premium(&self) -> bool {
        self.premium.load(Ordering::SeqCst)
    }

    /// Finds (or creates) the private storage channel and returns its serialized reference
    /// so the caller can persist it.
    pub async fn ensure_channel(&self, title: &str) -> Result<String> {
        if let Some(c) = self.channel.read().await.clone() {
            return Ok(serde_json::to_string(&c)?);
        }
        let flood = self.flood();
        flood.wait_turn().await?;
        let mut iter = self.client().iter_dialogs();
        let mut found: Option<PeerRef> = None;
        while let Some(d) = iter.next().await.map_err(|e| classify(&e, &flood))? {
            let is_channel = d.peer.id().kind() == grammers_session::types::PeerKind::Channel;
            let title_matches = d.peer.name().map(|n| n.eq_ignore_ascii_case(title)).unwrap_or(false);
            if is_channel && title_matches {
                found = d.peer.to_ref().await.map_err(|e| RustDriveError::Provider(e.to_string()))?;
                break;
            }
        }
        let peer = match found {
            Some(p) => p,
            None => {
                info!("creating private storage channel {title:?}");
                let res = self.client().invoke(&tl::functions::channels::CreateChannel { broadcast: false, megagroup: true, for_import: false, forum: false, title: title.to_string(), about: "RustiDrive private storage. Do not delete.".into(), geo_point: None, address: None, ttl_period: None }).await.map_err(|e| classify(&e, &flood))?;
                let mut created: Option<(i64, i64)> = None;
                match &res {
                    tl::enums::Updates::Updates(u) => {
                        for c in &u.chats {
                            if let tl::enums::Chat::Channel(c) = c {
                                created = Some((c.id, c.access_hash.unwrap_or(0)));
                            }
                        }
                    }
                    tl::enums::Updates::UpdatesCombined(u) => {
                        for c in &u.chats {
                            if let tl::enums::Chat::Channel(c) = c {
                                created = Some((c.id, c.access_hash.unwrap_or(0)));
                            }
                        }
                    }
                    _ => {}
                }
                let (id, hash) = created.ok_or_else(|| RustDriveError::Provider("could not create the storage channel".into()))?;
                self.cache_channel_peer(id, hash).await?
            }
        };
        *self.channel.write().await = Some(peer);
        Ok(serde_json::to_string(&peer)?)
    }

    /// Builds a `PeerRef` for a channel and asks the session to cache it.
    async fn cache_channel_peer(&self, id: i64, access_hash: i64) -> Result<PeerRef> {
        use grammers_session::types::{PeerAuth, PeerId};
        let pid = PeerId::channel(id).ok_or_else(|| RustDriveError::Provider("invalid channel id".into()))?;
        Ok(PeerRef { id: pid, auth: PeerAuth::from_hash(access_hash) })
    }

    pub async fn channel(&self) -> Result<PeerRef> {
        self.channel.read().await.clone().ok_or_else(|| RustDriveError::InvalidArgument("storage channel is not configured".into()))
    }

    pub fn set_channel(&self, json: &str) -> Result<()> {
        let peer = crate::auth::parse_peer_ref(json)?;
        self.channel.try_write().map_err(|_| RustDriveError::Other("channel lock".into()))?.replace(peer);
        Ok(())
    }

    /// Re-fetches the message to renew an expired file reference.
    async fn refresh_part(&self, part: &StoredPart, peer: &PeerRef) -> Result<StoredPart> {
        let msg_id: i32 = part.id.parse().map_err(|_| RustDriveError::Integrity("bad message id".into()))?;
        let res = self.client().invoke(&tl::functions::channels::GetMessages { channel: tl::enums::InputChannel::from(peer), id: vec![tl::enums::InputMessage::Id { id: msg_id }] }).await.map_err(|e| classify(&e, &self.flood()))?;
        let messages = match res {
            tl::enums::messages::Messages::Messages(m) => m.messages,
            tl::enums::messages::Messages::ChannelMessages(m) => m.messages,
            tl::enums::messages::Messages::MessagesNotModified(_) => return Err(RustDriveError::NotFound(format!("message {msg_id} no longer exists"))),
        };
        let msg = messages.into_iter().next().ok_or_else(|| RustDriveError::NotFound(format!("message {msg_id} no longer exists")))?;
        let tl::enums::Message::Message(m) = msg else { return Err(RustDriveError::NotFound(format!("message {msg_id} is empty"))) };
        let media = m.media.ok_or_else(|| RustDriveError::NotFound("message has no media".into()))?;
        extract_document(&media, msg_id, &part.access.get("name").cloned().unwrap_or_default(), peer)
    }

    async fn document_location(&self, part: &StoredPart, peer: &PeerRef) -> Result<(tl::enums::InputFileLocation, i32)> {
        let get_loc = |p: &StoredPart| -> Result<(tl::enums::InputFileLocation, i32)> {
            let id: i64 = p.access.get("doc_id").and_then(|v| v.parse().ok()).ok_or_else(|| RustDriveError::Integrity("missing doc_id".into()))?;
            let hash: i64 = p.access.get("access_hash").and_then(|v| v.parse().ok()).ok_or_else(|| RustDriveError::Integrity("missing access_hash".into()))?;
            let file_ref = b64().decode(p.access.get("file_ref").cloned().unwrap_or_default()).map_err(|_| RustDriveError::Integrity("bad file_ref".into()))?;
            let dc: i32 = p.access.get("dc").and_then(|v| v.parse().ok()).unwrap_or(0);
            Ok((
                tl::enums::InputFileLocation::Document(tl::types::InputDocumentFileLocation { id, access_hash: hash, file_reference: file_ref, thumb_size: String::new() }),
                dc,
            ))
        };
        get_loc(part)
    }

    /// Reads a raw aligned window `[start, end)` of a stored document.
    async fn read_window(&self, part: &StoredPart, peer: &PeerRef, start: u64, end: u64) -> Result<Vec<u8>> {
        let mut current = part.clone();
        for attempt in 0..3 {
            let (loc, _dc) = self.document_location(&current, peer).await?;
            let mut pos = start;
            let mut out = Vec::with_capacity((end - start) as usize);
            let mut expired = false;
            while pos < end {
                let limit = ((end - pos) as u32).min(STREAM_CHUNK_BYTES);
                self.flood().wait_turn().await?;
                match self.client().invoke(&tl::functions::upload::GetFile { precise: true, cdn_supported: false, location: loc.clone(), offset: pos as i64, limit: limit as i32 }).await {
                    Ok(tl::enums::upload::File::File(f)) => {
                        if f.bytes.is_empty() {
                            return Err(RustDriveError::Integrity(format!("Telegram returned no data for part {} at {pos}", part.id)));
                        }
                        pos += f.bytes.len() as u64;
                        out.extend_from_slice(&f.bytes);
                    }
                    Ok(tl::enums::upload::File::CdnRedirect(_)) => return Err(RustDriveError::Provider("CDN redirect is not supported".into())),
                    Err(e) => {
                        let msg = e.to_string();
                        if msg.contains("FILE_REFERENCE") || msg.contains("LOCATION_INVALID") {
                            expired = true;
                            break;
                        }
                        return Err(classify(&e, &self.flood()));
                    }
                }
            }
            if !expired {
                return Ok(out);
            }
            warn!(attempt, "file reference expired; refreshing");
            current = self.refresh_part(&current, peer).await?;
        }
        Err(RustDriveError::Provider("file reference kept expiring".into()))
    }

    fn part_from_document(d: &tl::types::Document, msg_id: i32, peer: &PeerRef) -> StoredPart {
        let mut access = std::collections::HashMap::new();
        access.insert("doc_id".into(), d.id.to_string());
        access.insert("access_hash".into(), d.access_hash.to_string());
        access.insert("file_ref".into(), b64().encode(&d.file_reference));
        access.insert("dc".into(), d.dc_id.to_string());
        access.insert("channel".into(), serde_json::to_string(peer).unwrap_or_default());
        let name = d.attributes.iter().find_map(|a| match a {
            tl::enums::DocumentAttribute::Filename(f) => Some(f.file_name.clone()),
            _ => None,
        });
        if let Some(n) = name {
            access.insert("name".into(), n);
        }
        StoredPart { provider: "telegram".into(), id: msg_id.to_string(), access, size: d.size as u64, checksum: None }
    }

    async fn send_document(&self, peer: &PeerRef, file: tl::enums::InputFile, name: &str, mime: &str, caption: &str) -> Result<StoredPart> {
        let uploaded = grammers_client::media::Uploaded { raw: file };
        let msg = InputMessage::new().document(uploaded).text(caption);
        self.flood().wait_turn().await?;
        let sent = self.client().send_message(*peer, msg).await.map_err(|e| classify(&e, &self.flood()))?;
        let media = sent.media().ok_or_else(|| RustDriveError::Provider("sent message has no media".into()))?;
        let doc = match media {
            grammers_client::media::Media::Document(d) => d,
            _ => return Err(RustDriveError::Provider("sent message is not a document".into())),
        };
        let tl::enums::Document::Document(d) = doc.raw.document else { return Err(RustDriveError::Provider("empty document".into())) };
        let mut part = Self::part_from_document(&d, sent.id(), peer);
        part.access.insert("name".into(), name.to_string());
        part.access.insert("mime".into(), mime.to_string());
        self.used_bytes.fetch_add(part.size, Ordering::SeqCst);
        Ok(part)
    }

    /// Total bytes stored so far in this process (the authoritative figure is the index).
    pub fn used_bytes(&self) -> u64 {
        self.used_bytes.load(Ordering::SeqCst)
    }
}

fn extract_document(media: &tl::enums::MessageMedia, msg_id: i32, name: &str, peer: &PeerRef) -> Result<StoredPart> {
    match media {
        tl::enums::MessageMedia::Document(d) => match &d.document {
            tl::enums::Document::Document(doc) => {
                let mut p = TelegramProvider::part_from_document(doc, msg_id, peer);
                p.access.insert("name".into(), name.to_string());
                p.access.insert("mime".into(), doc.mime_type.clone());
                Ok(p)
            }
            _ => Err(RustDriveError::NotFound("document is empty".into())),
        },
        _ => Err(RustDriveError::NotFound("message has no document".into())),
    }
}

#[async_trait]
impl StorageProvider for TelegramProvider {
    fn name(&self) -> &'static str {
        "telegram"
    }

    async fn capabilities(&self) -> Result<Capabilities> {
        let premium = self.is_premium();
        Ok(Capabilities {
            max_part_bytes: limits::clamp_part_size(limits::DEFAULT_PART_BYTES, premium),
            premium,
            note: format!("Telegram {} account: up to {} MiB per stored part; total space is whatever your account can store (no fixed quota is published).", if premium { "Premium" } else { "standard" }, limits::part_limit(premium) / (1024 * 1024)),
            stream_chunk_bytes: STREAM_CHUNK_BYTES,
            range_reads: true,
        })
    }

    async fn put_blob(&self, data: &[u8], name: &str, tag: &str) -> Result<StoredPart> {
        let peer = self.channel().await?;
        let total = ((data.len() as u64).max(1) + STREAM_CHUNK_BYTES as u64 - 1) / STREAM_CHUNK_BYTES as u64;
        let file_id = rand_file_id();
        let mut cursor = std::io::Cursor::new(data);
        let mut offset = 0usize;
        let mut idx = 0i32;
        while offset < data.len() {
            let end = (offset + STREAM_CHUNK_BYTES as usize).min(data.len());
            let mut chunk = vec![0u8; end - offset];
            tokio::io::AsyncReadExt::read_exact(&mut cursor, &mut chunk).await?;
            self.flood().wait_turn().await?;
            self.client().invoke(&tl::functions::upload::SaveBigFilePart { file_id, file_part: idx, file_total_parts: total as i32, bytes: chunk }).await.map_err(|e| classify(&e, &self.flood()))?;
            offset = end;
            idx += 1;
        }
        let mime = mime_guess::from_path(name).first_or_octet_stream().to_string();
        let file = tl::enums::InputFile::FileBig(tl::types::InputFileBig { id: file_id, parts: total as i32, name: name.to_string() });
        let part = self.send_document(&peer, file, name, &mime, tag).await?;
        let part = StoredPart { checksum: Some(checksum(data)), ..part };
        if tag == "rustidrive-index" {
            let _ = self.client().pin_message(peer, part.id.parse::<i32>().unwrap_or(0)).await;
        }
        Ok(part)
    }

    async fn get_blob(&self, part: &StoredPart) -> Result<Vec<u8>> {
        let peer = self.channel().await?;
        let data = self.read_window(part, &peer, 0, part.size).await?;
        if let Some(expected) = &part.checksum {
            if checksum(&data) != *expected {
                return Err(RustDriveError::Integrity(format!("blob {} failed BLAKE3 verification", part.id)));
            }
        }
        Ok(data)
    }

    async fn put_part_stream(
        &self,
        data: &mut (dyn AsyncRead + Unpin + Send),
        size: u64,
        name: &str,
        resume_state: Option<serde_json::Value>,
        progress: Option<PartProgress>,
    ) -> Result<(StoredPart, Option<serde_json::Value>)> {
        let peer = self.channel().await?;
        let total_parts = size.div_ceil(STREAM_CHUNK_BYTES as u64) as i32;
        if total_parts as u64 > limits::MAX_PARTS_PER_FILE {
            return Err(RustDriveError::InvalidArgument(format!("part needs {total_parts} chunks; Telegram accepts at most {}", limits::MAX_PARTS_PER_FILE)));
        }
        let resume: UploadResume = resume_state.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        let file_id = if resume.file_id == 0 { rand_file_id() } else { resume.file_id };
        let confirmed: HashSet<i32> = resume.done.iter().copied().collect();
        let acked = Arc::new(AtomicU64::new(confirmed.iter().map(|i| chunk_len(*i, size) as u64).sum()));
        let stopped = Arc::new(AtomicBool::new(false));
        let done_set = Arc::new(std::sync::Mutex::new(confirmed.clone()));

        // Bounded work queue feeding N workers; the producer below applies backpressure.
        let (tx, rx) = tokio::sync::mpsc::channel::<(i32, Vec<u8>)>(UPLOAD_WORKERS * 2);
        let rx = Arc::new(tokio::sync::Mutex::new(rx));
        let mut workers = Vec::new();
        for _ in 0..UPLOAD_WORKERS {
            let client = self.client().clone();
            let flood = self.flood();
            let acked = Arc::clone(&acked);
            let stopped = Arc::clone(&stopped);
            let done_set = Arc::clone(&done_set);
            let rx = Arc::clone(&rx);
            workers.push(tokio::spawn(async move {
                loop {
                    let item = rx.lock().await.recv().await;
                    let Some((idx, chunk)) = item else { return Ok(()) };
                    if stopped.load(Ordering::SeqCst) {
                        return Err(RustDriveError::Cancelled);
                    }
                    let mut attempt = 0u32;
                    loop {
                        flood.wait_turn().await?;
                        match client.invoke(&tl::functions::upload::SaveBigFilePart { file_id, file_part: idx, file_total_parts: total_parts, bytes: chunk.clone() }).await {
                            Ok(_) => break,
                            Err(e) => {
                                let err = classify(&e, &flood);
                                attempt += 1;
                                let retryable = matches!(err, RustDriveError::FloodWait(_)) || attempt < 5;
                                if !retryable {
                                    stopped.store(true, Ordering::SeqCst);
                                    return Err(err);
                                }
                                let wait = match &err {
                                    RustDriveError::FloodWait(s) => *s + 1,
                                    _ => 2u64.pow(attempt.min(5)),
                                };
                                tokio::time::sleep(std::time::Duration::from_secs(wait.min(60))).await;
                            }
                        }
                    }
                    done_set.lock().expect("done set").insert(idx);
                    acked.fetch_add(chunk.len() as u64, Ordering::SeqCst);
                    if let Some(p) = &progress {
                        p(acked.load(Ordering::SeqCst), size);
                    }
                }
            }));
        }

        // Producer: sequential chunk reads (streaming, one chunk in memory per queue slot).
        let mut reader = data;
        let mut producer_err: Option<RustDriveError> = None;
        for idx in 0..total_parts {
            let n = chunk_len(idx, size) as usize;
            if confirmed.contains(&idx) {
                // Skip bytes already stored without materialising them.
                let mut remaining = n;
                let mut sink = vec![0u8; 64 * 1024];
                while remaining > 0 {
                    let want = remaining.min(sink.len());
                    if let Err(e) = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut sink[..want]).await {
                        producer_err = Some(e.into());
                        break;
                    }
                    remaining -= want;
                }
                if producer_err.is_some() {
                    break;
                }
                continue;
            }
            let mut buf = vec![0u8; n];
            if let Err(e) = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut buf).await {
                producer_err = Some(e.into());
                break;
            }
            if stopped.load(Ordering::SeqCst) {
                break;
            }
            if tx.send((idx, buf)).await.is_err() {
                break; // all workers exited
            }
        }
        drop(tx);
        let mut first_err = producer_err;
        for w in workers {
            match w.await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => first_err = first_err.or(Some(e)),
                Err(j) => first_err = first_err.or(Some(RustDriveError::Io(j.to_string()))),
            }
        }
        let done_now: Vec<i32> = {
            let mut v: Vec<i32> = done_set.lock().expect("done set").iter().copied().collect();
            v.sort_unstable();
            v
        };
        if let Some(e) = first_err {
            // Surface the confirmed chunks so the caller can resume exactly where we stopped.
            let state = serde_json::to_value(UploadResume { file_id, done: done_now }).ok();
            return Err(RustDriveError::Provider(format!("{}|resume:{}", e, state.map(|s| s.to_string()).unwrap_or_default())));
        }
        if done_now.len() as i32 != total_parts {
            let state = serde_json::to_value(UploadResume { file_id, done: done_now }).ok();
            return Err(RustDriveError::Provider(format!("upload interrupted|resume:{}", state.map(|s| s.to_string()).unwrap_or_default())));
        }
        let mime = mime_guess::from_path(name).first_or_octet_stream().to_string();
        let file = tl::enums::InputFile::FileBig(tl::types::InputFileBig { id: file_id, parts: total_parts, name: name.to_string() });
        let part = self.send_document(&peer, file, name, &mime, "rustidrive-part").await?;
        let state = serde_json::to_value(UploadResume { file_id, done: (0..total_parts).collect() }).ok();
        Ok((part, state))
    }

    async fn get_range(&self, part: &StoredPart, offset: u64, len: u64) -> Result<Vec<u8>> {
        let peer = self.channel().await?;
        if offset >= part.size {
            return Ok(Vec::new());
        }
        let end = (offset + len).min(part.size);
        let start_aligned = offset & !4095;
        let end_aligned = end.div_ceil(4096) * 4096;
        let data = self.read_window(part, &peer, start_aligned, end_aligned.min(part.size.max(end_aligned))).await?;
        let skip = (offset - start_aligned) as usize;
        let take = (end - offset) as usize;
        Ok(data[skip..skip + take].to_vec())
    }

    async fn delete_parts(&self, parts: &[StoredPart]) -> Result<()> {
        let peer = self.channel().await?;
        for batch in parts.chunks(100) {
            let ids: Vec<i32> = batch.iter().filter_map(|p| p.id.parse().ok()).collect();
            if ids.is_empty() {
                continue;
            }
            self.flood().wait_turn().await?;
            self.client().invoke(&tl::functions::channels::DeleteMessages { channel: tl::enums::InputChannel::from(&peer), id: ids }).await.map_err(|e| classify(&e, &self.flood()))?;
        }
        Ok(())
    }

    async fn find_latest_tagged(&self, tag: &str) -> Result<Option<StoredPart>> {
        let peer = self.channel().await?;
        let mut iter = self.client().iter_messages(peer);
        iter = iter.limit(100);
        while let Some(msg) = iter.next().await.map_err(|e| classify(&e, &self.flood()))? {
            if msg.text().contains(tag) {
                match msg.media() {
                    Some(grammers_client::media::Media::Document(d)) => match &d.raw.document {
                        tl::enums::Document::Document(doc) => return Ok(Some(TelegramProvider::part_from_document(doc, msg.id(), &peer))),
                        _ => continue,
                    },
                    _ => continue,
                }
            }
        }
        Ok(None)
    }

    async fn health(&self) -> Result<HealthStatus> {
        let t0 = std::time::Instant::now();
        match self.session.me().await {
            Ok(_) => Ok(HealthStatus { ok: true, latency_ms: Some(t0.elapsed().as_millis() as u64), detail: "Telegram reachable".into() }),
            Err(e) => Ok(HealthStatus { ok: false, latency_ms: Some(t0.elapsed().as_millis() as u64), detail: rustidrive_app_core::redact::redact(&e.to_string()) }),
        }
    }
}

fn chunk_len(idx: i32, size: u64) -> u32 {
    let start = idx as u64 * STREAM_CHUNK_BYTES as u64;
    (size - start).min(STREAM_CHUNK_BYTES as u64) as u32
}

fn rand_file_id() -> i64 {
    use rand::RngCore;
    let mut b = [0u8; 8];
    rand::thread_rng().fill_bytes(&mut b);
    i64::from_le_bytes(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_lengths_are_bounded() {
        assert_eq!(chunk_len(0, 100), 100);
        assert_eq!(chunk_len(0, STREAM_CHUNK_BYTES as u64 + 5), STREAM_CHUNK_BYTES);
        assert_eq!(chunk_len(1, STREAM_CHUNK_BYTES as u64 + 5), 5);
    }

    #[test]
    fn resume_state_roundtrip() {
        let r = UploadResume { file_id: 7, done: vec![0, 1, 2] };
        let v = serde_json::to_value(&r).unwrap();
        let back: UploadResume = serde_json::from_value(v).unwrap();
        assert_eq!(back, r);
    }

    #[test]
    fn part_access_map_is_complete() {
        let peer = PeerRef { id: grammers_session::types::PeerId::channel(1).unwrap(), auth: grammers_session::types::PeerAuth::from_hash(2) };
        let doc = tl::types::Document { id: 5, access_hash: 9, file_reference: vec![1, 2, 3], date: 0, mime_type: "application/octet-stream".into(), size: 10, dc_id: 2, attributes: vec![tl::types::DocumentAttributeFilename { file_name: "x.bin".into() }.into()], ..Default::default() };
        let p = TelegramProvider::part_from_document(&doc, 42, &peer);
        assert_eq!(p.id, "42");
        assert_eq!(p.access["doc_id"], "5");
        assert_eq!(p.access["name"], "x.bin");
        assert_eq!(p.size, 10);
    }
}
