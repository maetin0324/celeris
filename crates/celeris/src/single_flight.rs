//! Single-flight admission for blocking background passes.
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// ADR 2026-10-12-stranded-sweep-single-flight D1: at most one sweep runs at a time. The slot is
/// released by [`FlightGuard`]'s drop, so an error or a panic inside the sweep frees it as well.
#[derive(Default)]
pub(crate) struct SingleFlight {
    started: Mutex<Option<Instant>>,
}

pub(crate) struct FlightGuard(Arc<SingleFlight>);

impl SingleFlight {
    /// Takes the slot, or returns how long the sweep holding it has been running.
    pub(crate) fn try_begin(self: &Arc<Self>) -> Result<FlightGuard, Duration> {
        let mut started = self
            .started
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(at) = *started {
            return Err(at.elapsed());
        }
        *started = Some(Instant::now());
        Ok(FlightGuard(Arc::clone(self)))
    }
}

impl Drop for FlightGuard {
    fn drop(&mut self) {
        *self
            .0
            .started
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
}
