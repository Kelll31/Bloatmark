//! A local run has one cancellation token and a small read-only progress snapshot.
//! Only the coordinator writes progress. A cancellation request is not a result.
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub struct RunControl {
    cancelled: Arc<AtomicBool>,
    progress: Arc<Mutex<Progress>>,
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub job: usize,
    pub role: String,
    pub event: &'static str,
    pub changed: Option<Instant>,
    pub guest_reply: Option<Instant>,
}
impl RunControl {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    pub fn requested(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub fn read(&self) -> Progress {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    #[cfg(any(windows, test))]
    pub(crate) fn report(&self, event: &'static str, role: Option<&str>, reply: bool) {
        let mut p = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(role) = role {
            p.job += 1;
            p.role = role.to_owned();
            p.guest_reply = None;
        }
        let now = Instant::now();
        p.event = event;
        p.changed = Some(now);
        if reply {
            p.guest_reply = Some(now);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guest_reply_and_cancellation_are_separate_and_scoped() {
        let one = RunControl::default();
        let other = RunControl::default();
        let worker = one.clone();
        worker.report("reserving", Some("control"), false);
        assert!(one.read().guest_reply.is_none());
        worker.report("after_logon", None, true);
        assert!(one.read().guest_reply.is_some());
        worker.report("reserving", Some("treatment"), false);
        let last = one.read();
        assert_eq!(last.job, 2);
        assert!(last.guest_reply.is_none());
        one.cancel();
        assert!(worker.requested());
        assert_eq!(last.event, worker.read().event);
        assert!(!other.requested());
        assert_eq!(other.read().job, 0);
    }
}
