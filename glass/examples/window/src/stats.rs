//! Frame-time sample collection for `--bench` and the on-exit summary. Pre-allocated: recording
//! never allocates; samples past the capacity are counted but not stored.

/// Fixed-capacity sample store (milliseconds).
#[derive(Debug)]
pub struct Samples {
    v: Vec<f32>,
    dropped: u64,
}

/// Nearest-rank percentile summary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    pub n: usize,
    pub p50: f32,
    pub p99: f32,
    pub max: f32,
}

impl Samples {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            v: Vec::with_capacity(cap),
            dropped: 0,
        }
    }

    pub fn push(&mut self, ms: f32) {
        if self.v.len() < self.v.capacity() {
            self.v.push(ms);
        } else {
            self.dropped += 1;
        }
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Sorts in place (call at the end of a run).
    pub fn summary(&mut self) -> Option<Summary> {
        if self.v.is_empty() {
            return None;
        }
        self.v.sort_unstable_by(f32::total_cmp);
        let n = self.v.len();
        let rank = |p: f64| self.v[((p * n as f64).ceil() as usize).clamp(1, n) - 1];
        Some(Summary {
            n,
            p50: rank(0.50),
            p99: rank(0.99),
            max: self.v[n - 1],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_percentiles_and_capacity() {
        let mut s = Samples::with_capacity(100);
        assert_eq!(s.summary(), None);
        for i in (1..=100).rev() {
            s.push(i as f32);
        }
        s.push(1000.0); // past capacity
        assert_eq!(s.dropped(), 1);
        assert_eq!(
            s.summary(),
            Some(Summary {
                n: 100,
                p50: 50.0,
                p99: 99.0,
                max: 100.0
            })
        );
    }
}
