//! Process-local exclusion between delivery side effects and acknowledging handoff.
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct DeliveryWrites(Mutex<State>);

#[derive(Default)]
struct State {
    closed: bool,
    writing: Option<Instant>,
}

pub(crate) struct WriteGuard<'a>(&'a DeliveryWrites);

impl DeliveryWrites {
    pub(crate) fn try_enter(&self) -> Option<WriteGuard<'_>> {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.closed || state.writing.is_some() {
            return None;
        }
        state.writing = Some(Instant::now());
        Some(WriteGuard(self))
    }

    pub(crate) fn close_unless_writing(&self) -> Result<(), Duration> {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(start) = state.writing {
            return Err(start.elapsed());
        }
        state.closed = true;
        Ok(())
    }

    pub(crate) fn reopen(&self) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .closed = false;
    }
}

impl Drop for WriteGuard<'_> {
    fn drop(&mut self) {
        self.0
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .writing = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_git_stall_handoff_gate_excludes_writes_and_can_reopen() {
        let gate = DeliveryWrites::default();
        let writing = gate.try_enter().expect("open");
        assert!(gate.close_unless_writing().is_err());
        assert!(gate.try_enter().is_none());
        drop(writing);
        assert!(gate.close_unless_writing().is_ok());
        assert!(gate.try_enter().is_none());
        gate.reopen();
        assert!(gate.try_enter().is_some());
    }
}
