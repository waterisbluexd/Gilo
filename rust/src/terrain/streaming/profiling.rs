use std::collections::VecDeque;

pub(super) const PROFILE_WINDOW_SAMPLES: usize = 120;

pub(super) struct ProfileCounter {
    samples: VecDeque<u128>,
}

impl ProfileCounter {
    pub(super) fn new() -> Self {
        Self {
            samples: VecDeque::new(),
        }
    }

    pub(super) fn record(&mut self, micros: u128) {
        if self.samples.len() == PROFILE_WINDOW_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(micros);
    }

    pub(super) fn average_millis(&self) -> f64 {
        if self.samples.is_empty() {
            0.0
        } else {
            self.samples.iter().sum::<u128>() as f64 / self.samples.len() as f64 / 1000.0
        }
    }

    pub(super) fn maximum_millis(&self) -> f64 {
        self.samples.iter().copied().max().unwrap_or_default() as f64 / 1000.0
    }

    pub(super) fn average_value(&self) -> f64 {
        if self.samples.is_empty() {
            0.0
        } else {
            self.samples.iter().sum::<u128>() as f64 / self.samples.len() as f64
        }
    }

    pub(super) fn maximum_value(&self) -> f64 {
        self.samples.iter().copied().max().unwrap_or_default() as f64
    }
}

impl Default for ProfileCounter {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) fn is_current_revision(result_revision: u64, current_revision: u64) -> bool {
    result_revision == current_revision
}

pub(super) fn advance_generation_revision(revision: u64) -> u64 {
    revision.wrapping_add(1)
}
