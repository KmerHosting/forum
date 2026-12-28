//! Keeps the embedding of each public topic and turns a question into one. Without the model
//! (no directory, a wrong file, the setting `embeddings_enabled` off) the search uses words only.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use sha2::Digest;
use tokio::sync::{Semaphore, mpsc};

use crate::app::Shared;
use crate::config::Config;
use crate::error::ApiError;

pub const DIMENSIONS: usize = 384;
/// Topics that wait for a new embedding. Over it they wait for the hourly look at every topic.
const QUEUE: usize = 256;
const SWEEP_EVERY: Duration = Duration::from_secs(3600);
/// A search does not wait longer than this for the model.
const PATIENCE: Duration = Duration::from_millis(1500);

/// The model was trained with these two kinds of texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    Query,
    Passage,
}

/// Turns a text into `DIMENSIONS` numbers of length 1. Blocking: called on a thread of its own.
pub trait Embedder: Send + Sync + 'static {
    /// Stored with each embedding: those of another model are made again.
    fn name(&self) -> &str;
    fn embed(&self, kind: Text, text: &str) -> Result<Vec<f32>, String>;
}

pub struct Vector {
    pub model: String,
    values: Vec<f32>,
}

impl Vector {
    /// As pgvector reads it.
    pub fn literal(&self) -> String {
        let numbers: Vec<String> = self.values.iter().map(f32::to_string).collect();
        format!("[{}]", numbers.join(","))
    }
}

pub struct Engine {
    directory: Option<PathBuf>,
    embedder: OnceLock<Arc<dyn Embedder>>,
    enabled: AtomicBool,
    /// One text at a time, so that a search never waits behind a pile of work.
    turn: Arc<Semaphore>,
    changes: mpsc::Sender<i64>,
    inbox: Mutex<Option<mpsc::Receiver<i64>>>,
}

impl Engine {
    /// Reads nothing: the model is loaded after the start, by `spawn`.
    pub fn load(config: &Config) -> Self {
        let (changes, inbox) = mpsc::channel(QUEUE);
        Self {
            directory: config.embeddings_dir.clone(),
            embedder: OnceLock::new(),
            enabled: AtomicBool::new(true),
            turn: Arc::new(Semaphore::new(1)),
            changes,
            inbox: Mutex::new(Some(inbox)),
        }
    }

    /// Uses this embedder from now on. The first one stays.
    pub fn install(&self, embedder: Arc<dyn Embedder>) {
        let _ = self.embedder.set(embedder);
    }

    /// The administrator turned the search by meaning on or off.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    fn active(&self) -> Option<Arc<dyn Embedder>> {
        self.enabled
            .load(Ordering::Relaxed)
            .then(|| self.embedder.get().cloned())
            .flatten()
    }

    pub(super) fn note_change(&self, topic: i64) {
        // A full queue is no loss: the hourly look finds the topic.
        if self.active().is_some() {
            let _ = self.changes.try_send(topic);
        }
    }

    /// None: no model, too busy or an error. The search then goes by words.
    pub(super) async fn embed_query(&self, text: &str) -> Option<Vector> {
        let embedder = self.active()?;
        let work = self.embed(embedder, Text::Query, text.to_string());
        match tokio::time::timeout(PATIENCE, work).await {
            Ok(Ok(vector)) => Some(vector),
            Ok(Err(error)) => {
                tracing::warn!(%error, "a question was not turned into an embedding");
                None
            }
            Err(_) => {
                tracing::warn!("the model is busy, this search goes by words");
                None
            }
        }
    }

    async fn embed(
        &self,
        embedder: Arc<dyn Embedder>,
        kind: Text,
        text: String,
    ) -> Result<Vector, String> {
        let permit = self
            .turn
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| e.to_string())?;
        tokio::task::spawn_blocking(move || {
            // Kept until the work ends, also when nobody waits for it any more.
            let _permit = permit;
            let values = embedder.embed(kind, &text)?;
            if values.len() != DIMENSIONS || values.iter().any(|value| !value.is_finite()) {
                return Err(format!("the model gave {} numbers", values.len()));
            }
            Ok(Vector {
                model: embedder.name().to_string(),
                values,
            })
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

pub fn spawn(state: &Shared) {
    let Some(inbox) = state.search.inbox.lock().ok().and_then(|mut i| i.take()) else {
        return;
    };
    let state = state.clone();
    tokio::spawn(async move {
        if state.search.embedder.get().is_none() {
            let Some(directory) = state.search.directory.clone() else {
                tracing::info!("no model directory: the search goes by words");
                return;
            };
            match tokio::task::spawn_blocking(move || load(&directory)).await {
                Ok(Ok(embedder)) => state.search.install(embedder),
                Ok(Err(error)) => {
                    tracing::error!(%error, "the model was not loaded: the search goes by words");
                    return;
                }
                Err(error) => {
                    tracing::error!(%error, "the model was not loaded: the search goes by words");
                    return;
                }
            }
        }
        work(&state, inbox).await;
    });
}

#[cfg(feature = "semantic")]
fn load(directory: &std::path::Path) -> Result<Arc<dyn Embedder>, String> {
    let before = memory();
    let started = std::time::Instant::now();
    let model = super::model::Model::load(directory)?;
    tracing::info!(
        seconds = started.elapsed().as_secs_f32(),
        megabytes = memory().saturating_sub(before) / 1_000_000,
        process_megabytes = memory() / 1_000_000,
        "the model for the search by meaning is ready"
    );
    Ok(Arc::new(model))
}

#[cfg(not(feature = "semantic"))]
fn load(_directory: &std::path::Path) -> Result<Arc<dyn Embedder>, String> {
    Err("this build has no model support (cargo feature `semantic`)".into())
}

/// Bytes of memory this process holds.
#[cfg(feature = "semantic")]
fn memory() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
            line.split_whitespace().nth(1)?.parse::<u64>().ok()
        })
        .map_or(0, |kilobytes| kilobytes * 1024)
}

async fn work(state: &Shared, mut inbox: mpsc::Receiver<i64>) {
    let mut hourly = tokio::time::interval(SWEEP_EVERY);
    hourly.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let result = tokio::select! {
            _ = hourly.tick() => refresh_all(state).await.map(|_| ()),
            topic = inbox.recv() => match topic {
                Some(topic) => refresh(state, 0, Some(topic)).await.map(|_| ()),
                None => return,
            },
        };
        if let Err(error) = result {
            tracing::warn!(%error, "embeddings were not updated");
        }
    }
}

fn plain(error: ApiError) -> String {
    error.code.to_string()
}

/// Every topic without an embedding, or changed since. Returns how many were made.
pub async fn refresh_all(state: &Shared) -> Result<usize, String> {
    let enabled: Option<serde_json::Value> =
        sqlx::query_scalar("select forum.setting('embeddings_enabled')")
            .fetch_one(state.db.pool())
            .await
            .map_err(|e| plain(e.into()))?;
    state
        .search
        .set_enabled(enabled != Some(serde_json::Value::Bool(false)));
    let (mut after, mut made) = (0, 0);
    loop {
        let (last, count) = refresh(state, after, None).await?;
        made += count;
        match last {
            Some(last) => after = last,
            None => break,
        }
    }
    if made > 0 {
        tracing::info!(made, "embeddings updated");
    }
    Ok(made)
}

/// Up to 50 topics after `after`, or this one. Returns the last topic seen and how many
/// embeddings were made.
async fn refresh(
    state: &Shared,
    after: i64,
    topic: Option<i64>,
) -> Result<(Option<i64>, usize), String> {
    let Some(embedder) = state.search.active() else {
        return Ok((None, 0));
    };
    let model = embedder.name().to_string();
    let rows: Vec<(i64, String, String)> = {
        let mut tx = state.db.begin_server().await.map_err(plain)?;
        sqlx::query_as("select * from forum.server_embedding_texts($1, $2, $3, 50)")
            .bind(&model)
            .bind(after)
            .bind(topic)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| plain(e.into()))?
    };
    let last = rows.last().map(|(id, _, _)| *id);
    let mut made = 0;
    for (id, title, body) in rows {
        let text = format!("{title}\n{body}");
        let hash = sha2::Sha256::digest(text.as_bytes()).to_vec();
        // A reply or a pin changes the topic's date, not its text.
        if save(state, id, &model, &hash, None).await? {
            continue;
        }
        let vector = state
            .search
            .embed(embedder.clone(), Text::Passage, text)
            .await?;
        save(state, id, &model, &hash, Some(vector.values)).await?;
        made += 1;
    }
    Ok((last, made))
}

async fn save(
    state: &Shared,
    topic: i64,
    model: &str,
    hash: &[u8],
    values: Option<Vec<f32>>,
) -> Result<bool, String> {
    let result = async {
        let mut tx = state.db.begin_server().await?;
        let saved: bool =
            sqlx::query_scalar("select forum.server_save_embedding($1, $2, $3, $4)")
                .bind(topic)
                .bind(model)
                .bind(hash)
                .bind(values)
                .fetch_one(&mut *tx)
                .await?;
        tx.commit().await?;
        Ok(saved)
    };
    result.await.map_err(plain)
}
