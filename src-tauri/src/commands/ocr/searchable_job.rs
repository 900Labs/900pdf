//! Cancellation and progress for one searchable PDF export.
use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::{AppError, AppResult};

const RECENT_REQUEST_TTL: Duration = Duration::from_secs(60);
const MAX_RECENT_REQUESTS: usize = 128;

#[derive(PartialEq, Eq)]
enum Phase {
    Running,
    Canceled,
    Finished,
}

#[derive(PartialEq, Eq)]
enum Recent {
    CanceledBeforeStart,
    Finished,
}

#[derive(Default)]
struct Registry {
    active: HashMap<Uuid, Arc<Mutex<Phase>>>,
    recent: VecDeque<(Uuid, Recent, Instant)>,
}

impl Registry {
    fn prune_recent(&mut self) {
        self.recent
            .retain(|(_, _, recorded)| recorded.elapsed() < RECENT_REQUEST_TTL);
    }

    fn record_recent(&mut self, id: Uuid, outcome: Recent) {
        self.prune_recent();
        if self.recent.len() >= MAX_RECENT_REQUESTS {
            self.recent.pop_front();
        }
        self.recent.push_back((id, outcome, Instant::now()));
    }
}

static JOBS: LazyLock<Mutex<Registry>> = LazyLock::new(Mutex::default);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A single-use export registration. The caller supplies a fresh UUID and may
/// cancel it from another IPC invocation while the export runs.
pub struct SearchablePdfJob<'a> {
    id: Uuid,
    phase: Arc<Mutex<Phase>>,
    progress: Box<dyn Fn(u32, u32) + 'a>,
}

impl<'a> SearchablePdfJob<'a> {
    pub fn new(id: &str, progress: impl Fn(u32, u32) + 'a) -> AppResult<Self> {
        let id = Uuid::parse_str(id)
            .map_err(|_| AppError::InvalidInput("OCR job ID must be a UUID.".into()))?;
        let mut jobs = lock(&JOBS);
        jobs.prune_recent();
        let position = jobs.recent.iter().position(|(recent, _, _)| *recent == id);
        if jobs.active.contains_key(&id)
            || position.is_some_and(|index| jobs.recent[index].1 == Recent::Finished)
        {
            return Err(AppError::InvalidInput(
                "OCR job ID is already in use.".into(),
            ));
        }
        let phase = Arc::new(Mutex::new(if let Some(index) = position {
            jobs.recent.remove(index);
            Phase::Canceled
        } else {
            Phase::Running
        }));
        jobs.active.insert(id, Arc::clone(&phase));
        Ok(Self {
            id,
            phase,
            progress: Box::new(progress),
        })
    }

    pub(super) fn canceled(&self) -> bool {
        *lock(&self.phase) == Phase::Canceled
    }

    pub(super) fn check(&self) -> AppResult<()> {
        match *lock(&self.phase) {
            Phase::Running => Ok(()),
            Phase::Canceled => Err(cancellation_error().into()),
            Phase::Finished => Err(AppError::InvalidInput(
                "OCR job is already finished.".into(),
            )),
        }
    }

    pub(super) fn progress(&self, completed: u32, total: u32) -> AppResult<()> {
        self.check()?;
        (self.progress)(completed, total);
        self.check()
    }

    pub(super) fn begin_publication(&self) -> AppResult<()> {
        let mut phase = lock(&self.phase);
        if *phase == Phase::Canceled {
            return Err(cancellation_error().into());
        }
        *phase = Phase::Finished;
        Ok(())
    }

    pub(super) fn finish(&self) -> bool {
        std::mem::replace(&mut *lock(&self.phase), Phase::Finished) == Phase::Canceled
    }
}

impl Drop for SearchablePdfJob<'_> {
    fn drop(&mut self) {
        let mut jobs = lock(&JOBS);
        jobs.active.remove(&self.id);
        jobs.record_recent(self.id, Recent::Finished);
    }
}

pub(super) fn cancel(id: &str) -> bool {
    let Ok(id) = Uuid::parse_str(id) else {
        return false;
    };
    let mut jobs = lock(&JOBS);
    if let Some(phase) = jobs.active.get(&id) {
        let mut phase = lock(phase);
        if *phase == Phase::Finished {
            return false;
        }
        *phase = Phase::Canceled;
        return true;
    }
    // The cancel invoke can run before the asynchronous export registers.
    jobs.prune_recent();
    if let Some((_, outcome, _)) = jobs.recent.iter().find(|(recent, _, _)| *recent == id) {
        return *outcome == Recent::CanceledBeforeStart;
    }
    jobs.record_recent(id, Recent::CanceledBeforeStart);
    true
}

pub(super) fn cancellation_error() -> io::Error {
    // Write::write_all retries Interrupted errors, so use a non-retriable kind.
    io::Error::other("Searchable PDF export canceled.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_cancel_survives_registration_and_job_id_cannot_be_reused() {
        let id = Uuid::new_v4().to_string();
        assert!(cancel(&id));
        let job = SearchablePdfJob::new(&id, |_, _| {}).unwrap();
        assert!(job.canceled());
        assert!(job.begin_publication().is_err());
        assert!(SearchablePdfJob::new(&id, |_, _| {}).is_err());
        assert!(job.finish());
        assert!(!cancel(&id));
        drop(job);
        assert!(!cancel(&id));
        assert!(SearchablePdfJob::new(&id, |_, _| {}).is_err());
    }

    #[test]
    fn only_cancellation_or_publication_can_win() {
        for _ in 0..16 {
            let id = Uuid::new_v4().to_string();
            let job = SearchablePdfJob::new(&id, |_, _| {}).unwrap();
            let cancel_id = id.clone();
            let cancel = std::thread::spawn(move || cancel(&cancel_id));
            let publishing = job.begin_publication().is_ok();
            let accepted = cancel.join().unwrap();
            assert_ne!(publishing, accepted);
            assert_eq!(job.finish(), accepted);
        }
    }
}
