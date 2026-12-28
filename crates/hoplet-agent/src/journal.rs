//! Durable job record: `jobs/<id>/job.json` (atomic) and `log.jsonl` (bounded).

use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use hoplet_agent_protocol::{JobResult, JobSpec, LogLine, LogStream, MAX_LOG_LINE};
use serde::{Deserialize, Serialize};

/// Log lines retained per job; older ones are reported as a gap.
pub const MAX_LOG_LINES: usize = 2000;
/// Acknowledged jobs retained so late duplicates are still recognized.
const KEEP_ACKED: usize = 200;
const KEEP_TOMBSTONES: usize = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub spec: JobSpec,
    /// `None` while accepted or running.
    pub result: Option<JobResult>,
    pub cancel_requested: bool,
    pub acked: bool,
    /// Order of acceptance.
    pub order: u64,
}

struct Job {
    entry: Entry,
    log: VecDeque<LogLine>,
    log_file_lines: usize,
}

pub struct Journal {
    dir: PathBuf,
    jobs: BTreeMap<String, Job>,
    /// Canceled before they were ever offered.
    tombstones: VecDeque<String>,
    next_order: u64,
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().expect("journal paths have a parent");
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}

pub(crate) fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

impl Journal {
    /// Fails on a corrupt record rather than forgetting a job and running it twice.
    pub fn open(state_dir: &Path) -> io::Result<Self> {
        let dir = state_dir.join("jobs");
        create_private_dir(&dir)?;
        let mut jobs = BTreeMap::new();
        for item in fs::read_dir(&dir)? {
            let item = item?;
            if !item.file_type()?.is_dir() {
                continue;
            }
            let record = match fs::read(item.path().join("job.json")) {
                Ok(bytes) => bytes,
                // Crashed before the first write: the job was never accepted.
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    fs::remove_dir_all(item.path())?;
                    continue;
                }
                Err(e) => return Err(e),
            };
            let entry: Entry = serde_json::from_slice(&record)?;
            let mut log = VecDeque::new();
            let mut log_file_lines = 0;
            if let Ok(text) = fs::read_to_string(item.path().join("log.jsonl")) {
                // A torn final line from a crash is dropped.
                for line in text.lines().filter_map(|l| serde_json::from_str(l).ok()) {
                    log.push_back(line);
                    log_file_lines += 1;
                    if log.len() > MAX_LOG_LINES {
                        log.pop_front();
                    }
                }
            }
            jobs.insert(
                entry.spec.job_id.clone(),
                Job {
                    entry,
                    log,
                    log_file_lines,
                },
            );
        }
        let tombstones = match fs::read(state_dir.join("tombstones.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => VecDeque::new(),
            Err(e) => return Err(e),
        };
        let next_order = jobs.values().map(|j| j.entry.order + 1).max().unwrap_or(0);
        Ok(Self {
            dir,
            jobs,
            tombstones,
            next_order,
        })
    }

    pub fn get(&self, job_id: &str) -> Option<&Entry> {
        self.jobs.get(job_id).map(|j| &j.entry)
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.jobs.values().map(|j| &j.entry)
    }

    pub fn active(&self) -> impl Iterator<Item = &Entry> {
        self.entries().filter(|e| e.result.is_none())
    }

    fn save(&self, entry: &Entry) -> io::Result<()> {
        let dir = self.dir.join(&entry.spec.job_id);
        create_private_dir(&dir)?;
        atomic_write(&dir.join("job.json"), &serde_json::to_vec(entry)?)?;
        #[cfg(unix)]
        fs::File::open(&self.dir)?.sync_all()?;
        Ok(())
    }

    /// Persist acceptance. The job may start only once this returns `Ok`.
    pub fn accept(&mut self, spec: JobSpec) -> io::Result<()> {
        let entry = Entry {
            spec,
            result: None,
            cancel_requested: false,
            acked: false,
            order: self.next_order,
        };
        self.save(&entry)?;
        self.next_order += 1;
        self.jobs.insert(
            entry.spec.job_id.clone(),
            Job {
                entry,
                log: VecDeque::new(),
                log_file_lines: 0,
            },
        );
        Ok(())
    }

    /// Change a record. Memory is updated even if the write fails, so a result
    /// still reaches the controller; a restart then reports it interrupted.
    pub fn update(&mut self, job_id: &str, change: impl FnOnce(&mut Entry)) -> io::Result<()> {
        let Some(job) = self.jobs.get_mut(job_id) else {
            return Ok(());
        };
        change(&mut job.entry);
        let entry = job.entry.clone();
        self.save(&entry)
    }

    pub fn append_log(&mut self, job_id: &str, stream: LogStream, text: &str) {
        let Some(job) = self.jobs.get_mut(job_id) else {
            return;
        };
        let mut end = text.len().min(MAX_LOG_LINE);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let line = LogLine {
            seq: job.log.back().map_or(1, |l| l.seq + 1),
            stream,
            text: text[..end].to_string(),
        };
        let mut json = serde_json::to_string(&line).expect("log line serializes");
        json.push('\n');
        job.log.push_back(line);
        if job.log.len() > MAX_LOG_LINES {
            job.log.pop_front();
        }
        // Logs are best effort: a failed write must not fail the build.
        let path = self.dir.join(job_id).join("log.jsonl");
        if job.log_file_lines >= MAX_LOG_LINES * 2 {
            let all: String = job
                .log
                .iter()
                .map(|l| serde_json::to_string(l).expect("log line serializes") + "\n")
                .collect();
            if atomic_write(&path, all.as_bytes()).is_ok() {
                job.log_file_lines = job.log.len();
            }
        } else if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path)
            && file.write_all(json.as_bytes()).is_ok()
        {
            job.log_file_lines += 1;
        }
    }

    /// Up to `max` lines from `from`, and whether lines before them are gone.
    pub fn log_from(&self, job_id: &str, from: u64, max: usize) -> (bool, Vec<LogLine>) {
        let Some(job) = self.jobs.get(job_id) else {
            return (false, Vec::new());
        };
        let first = job.log.front().map_or(1, |l| l.seq);
        let skip = from.saturating_sub(first) as usize;
        let lines = job.log.iter().skip(skip).take(max).cloned().collect();
        (from < first, lines)
    }

    pub fn ack(&mut self, job_id: &str) -> io::Result<()> {
        if self.get(job_id).is_none_or(|e| e.result.is_none()) {
            return Ok(());
        }
        self.update(job_id, |e| e.acked = true)?;
        let mut acked: Vec<_> = self
            .entries()
            .filter(|e| e.acked)
            .map(|e| (e.order, e.spec.job_id.clone()))
            .collect();
        acked.sort();
        let excess = acked.len().saturating_sub(KEEP_ACKED);
        for (_, id) in acked.into_iter().take(excess) {
            fs::remove_dir_all(self.dir.join(&id))?;
            self.jobs.remove(&id);
        }
        Ok(())
    }

    pub fn is_tombstoned(&self, job_id: &str) -> bool {
        self.tombstones.iter().any(|t| t == job_id)
    }

    pub fn tombstone(&mut self, job_id: &str) -> io::Result<()> {
        if self.is_tombstoned(job_id) {
            return Ok(());
        }
        self.tombstones.push_back(job_id.to_string());
        if self.tombstones.len() > KEEP_TOMBSTONES {
            self.tombstones.pop_front();
        }
        let path = self.dir.with_file_name("tombstones.json");
        atomic_write(&path, &serde_json::to_vec(&self.tombstones)?)
    }
}
