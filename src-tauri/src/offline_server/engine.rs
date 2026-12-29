//! State shared by all requests of one offline server: database, uploads in progress, jobs and live events.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::broadcast;
use uuid::Uuid;

use super::fault::{Fault, Outcome};
use super::media::Upload;
use super::store::{Store, now_millis};
use super::transit::Transit;

/// Largest upload that is sent in chunks (fonts, images and `.penpot` archives).
pub const MAX_UPLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_CHUNKS: usize = 2000;
/// Finished jobs and their download stay available this long.
const JOB_TTL_MILLIS: i64 = 60 * 60 * 1000;
/// Uploads that nobody continues are dropped after this time.
const UPLOAD_TTL_MILLIS: i64 = 6 * 60 * 60 * 1000;

/// A message for open windows. A window receives it when it follows `topic`, unless it sent the change itself.
#[derive(Debug, Clone)]
pub struct Event {
    pub topic: Uuid,
    pub session_id: Option<Uuid>,
    pub message: Arc<Transit>,
}

struct UploadSession {
    total: usize,
    received: HashMap<usize, u64>,
    created_at: i64,
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: Uuid,
    pub name: &'static str,
    /// `pending`, `running`, `completed`, `failed` or `cancelled`.
    pub status: &'static str,
    pub result: Option<Transit>,
    pub error: Option<Transit>,
    pub created_at: i64,
    pub modified_at: i64,
}

/// A file made for one download, for example an export.
#[derive(Debug, Clone)]
pub struct Artifact {
    pub path: PathBuf,
    pub content_type: &'static str,
    created_at: i64,
}

pub struct Engine {
    pub store: Store,
    pub events: broadcast::Sender<Event>,
    work_dir: PathBuf,
    uploads: Mutex<HashMap<Uuid, UploadSession>>,
    jobs: Mutex<HashMap<Uuid, Job>>,
    artifacts: Mutex<HashMap<Uuid, Artifact>>,
    reported: Mutex<Vec<String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Engine {
    /// `work_dir` holds temporary files. It lies inside the blob folder, whose cleanup empties it on every start.
    pub fn new(store: Store, work_dir: PathBuf) -> Outcome<Self> {
        std::fs::create_dir_all(&work_dir)?;
        Ok(Self {
            store,
            events: broadcast::channel(256).0,
            work_dir,
            uploads: Mutex::default(),
            jobs: Mutex::default(),
            artifacts: Mutex::default(),
            reported: Mutex::default(),
        })
    }

    pub fn publish(&self, topic: Uuid, session_id: Option<Uuid>, mut message: Transit) {
        // The frontend ignores messages that do not name their topic.
        message.set("topic", topic);
        // An error only says that no window is connected.
        let _ = self.events.send(Event { topic, session_id, message: Arc::new(message) });
    }

    /// Logs a method that this server does not have, once per method.
    pub fn report_unsupported(&self, method: &str) {
        let mut reported = lock(&self.reported);
        if reported.len() < 500 && !reported.iter().any(|known| known == method) {
            tracing::warn!(method, "Penpot method is not supported offline");
            reported.push(method.to_owned());
        }
    }

    // --- chunked uploads

    fn chunk_path(&self, session: Uuid, index: usize) -> PathBuf {
        self.work_dir.join(format!("{session}-{index}"))
    }

    pub fn create_upload(&self, total: usize) -> Outcome<Uuid> {
        if total == 0 || total > MAX_CHUNKS {
            return Err(Fault::validation("invalid-upload", "the number of chunks is out of range"));
        }
        let now = now_millis();
        let mut uploads = lock(&self.uploads);
        let expired: Vec<Uuid> = uploads
            .iter()
            .filter(|(_, session)| now - session.created_at > UPLOAD_TTL_MILLIS)
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            if let Some(session) = uploads.remove(&id) {
                self.remove_chunks(id, &session);
            }
        }
        let id = Uuid::new_v4();
        uploads.insert(id, UploadSession { total, received: HashMap::new(), created_at: now });
        Ok(id)
    }

    fn remove_chunks(&self, id: Uuid, session: &UploadSession) {
        for index in session.received.keys() {
            // Leftovers are removed on the next start.
            let _ = std::fs::remove_file(self.chunk_path(id, *index));
        }
    }

    pub fn add_chunk(&self, id: Uuid, index: usize, chunk: &Upload) -> Outcome<()> {
        let mut uploads = lock(&self.uploads);
        let session = uploads.get_mut(&id).ok_or_else(|| Fault::not_found("upload session", id))?;
        if index >= session.total {
            return Err(Fault::validation("invalid-chunk-index", "the chunk index is out of range"));
        }
        let others: u64 = session.received.iter().filter(|(known, _)| **known != index).map(|(_, size)| size).sum();
        let size = chunk.bytes.len() as u64;
        if others + size > MAX_UPLOAD_BYTES {
            return Err(Fault::new(413, "restriction", "upload-too-large", "the upload is larger than 2 GB"));
        }
        std::fs::write(self.chunk_path(id, index), &chunk.bytes)?;
        session.received.insert(index, size);
        Ok(())
    }

    /// Joins the chunks into one temporary file and ends the session.
    pub fn finish_upload(&self, id: Uuid) -> Outcome<TemporaryFile> {
        let session = lock(&self.uploads).remove(&id).ok_or_else(|| Fault::not_found("upload session", id))?;
        let joined = (|| {
            if session.received.len() != session.total {
                let hint = format!("only {} of {} chunks arrived", session.received.len(), session.total);
                return Err(Fault::validation("missing-chunks", hint));
            }
            let target = self.temporary_file();
            let mut output = std::fs::File::create(&target.path)?;
            for index in 0..session.total {
                std::io::copy(&mut std::fs::File::open(self.chunk_path(id, index))?, &mut output)?;
            }
            Ok(target)
        })();
        self.remove_chunks(id, &session);
        joined
    }

    pub fn temporary_file(&self) -> TemporaryFile {
        TemporaryFile { path: self.work_dir.join(format!("{}.tmp", Uuid::new_v4())) }
    }

    // --- downloads

    pub fn keep_artifact(&self, file: TemporaryFile, content_type: &'static str) -> Uuid {
        let (path, id, now) = (file.keep(), Uuid::new_v4(), now_millis());
        let mut artifacts = lock(&self.artifacts);
        artifacts.retain(|_, artifact| {
            let fresh = now - artifact.created_at <= JOB_TTL_MILLIS;
            if !fresh {
                let _ = std::fs::remove_file(&artifact.path);
            }
            fresh
        });
        artifacts.insert(id, Artifact { path, content_type, created_at: now });
        id
    }

    pub fn artifact(&self, id: Uuid) -> Option<Artifact> {
        lock(&self.artifacts).get(&id).cloned()
    }

    // --- jobs

    pub fn create_job(&self, name: &'static str) -> Job {
        let now = now_millis();
        let id = Uuid::new_v4();
        let job = Job { id, name, status: "running", result: None, error: None, created_at: now, modified_at: now };
        let mut jobs = lock(&self.jobs);
        jobs.retain(|_, known| known.status == "running" || now - known.modified_at <= JOB_TTL_MILLIS);
        jobs.insert(id, job.clone());
        job
    }

    pub fn job(&self, id: Uuid) -> Outcome<Job> {
        lock(&self.jobs).get(&id).cloned().ok_or_else(|| Fault::not_found("job", id))
    }

    /// Stores the outcome. A cancelled job stays cancelled.
    pub fn finish_job(&self, id: Uuid, outcome: Outcome<Transit>) {
        if let Some(job) = lock(&self.jobs).get_mut(&id).filter(|job| job.status == "running") {
            job.modified_at = now_millis();
            match outcome {
                Ok(result) => (job.status, job.result) = ("completed", Some(result)),
                Err(fault) => (job.status, job.error) = ("failed", Some(fault.body())),
            }
        }
    }

    pub fn cancel_job(&self, id: Uuid) -> Outcome<Job> {
        let mut jobs = lock(&self.jobs);
        let job = jobs.get_mut(&id).ok_or_else(|| Fault::not_found("job", id))?;
        if job.status == "running" {
            (job.status, job.modified_at) = ("cancelled", now_millis());
        }
        Ok(job.clone())
    }
}

/// Removed when dropped, unless it is kept.
pub struct TemporaryFile {
    pub path: PathBuf,
}

impl TemporaryFile {
    fn keep(mut self) -> PathBuf {
        std::mem::take(&mut self.path)
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
