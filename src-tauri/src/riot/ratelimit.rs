/// Sliding-window rate limiter.
/// Mirrors the Python RateLimiter: ~45 req/60s ceiling (under Riot's ~49/60s).
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);
const CEILING: usize = 45;

#[derive(Debug)]
pub struct RateLimiter {
    timestamps: VecDeque<Instant>,
    ceiling: usize,
    window: Duration,
    /// Set by a 429: nobody sharing this limiter may send before then.
    paused_until: Option<Instant>,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(CEILING, WINDOW)
    }
}

impl RateLimiter {
    pub fn new(ceiling: usize, window: Duration) -> Self {
        Self {
            timestamps: VecDeque::with_capacity(ceiling + 4),
            ceiling,
            window,
            paused_until: None,
        }
    }

    /// Holds every caller for `secs`, after the server answered 429. Without
    /// this only the request that got the 429 would wait, while the other
    /// tasks sharing the budget kept sending into the same refusal.
    pub fn pause_for(&mut self, secs: f64) {
        let until = Instant::now() + Duration::from_secs_f64(secs.max(0.0));
        if self.paused_until.map_or(true, |p| until > p) {
            self.paused_until = Some(until);
        }
    }

    /// Seconds left on a 429 pause, 0 when none is active.
    fn pause_left(&mut self) -> f64 {
        match self.paused_until {
            Some(t) if t > Instant::now() => (t - Instant::now()).as_secs_f64(),
            Some(_) => {
                self.paused_until = None;
                0.0
            }
            None => 0.0,
        }
    }

    fn prune(&mut self) {
        // Instant counts from boot on Windows; in the first `window` after
        // boot there is nothing older to prune, and the plain subtraction
        // would underflow and panic.
        let Some(cutoff) = Instant::now().checked_sub(self.window) else {
            return;
        };
        while self.timestamps.front().map_or(false, |&t| t < cutoff) {
            self.timestamps.pop_front();
        }
    }

    pub fn available(&mut self) -> usize {
        self.prune();
        if self.pause_left() > 0.0 {
            return 0;
        }
        self.ceiling.saturating_sub(self.timestamps.len())
    }

    pub fn record(&mut self) {
        self.prune();
        self.timestamps.push_back(Instant::now());
    }

    /// Seconds until `need` slots are available.
    pub fn time_until(&mut self, need: usize) -> f64 {
        self.prune();
        let paused = self.pause_left();
        if paused > 0.0 {
            return paused;
        }
        let used = self.timestamps.len();
        if used + need <= self.ceiling {
            return 0.0;
        }
        // Find the oldest timestamp that, once evicted, frees enough slots
        let evict = (used + need).saturating_sub(self.ceiling);
        if let Some(&oldest) = self.timestamps.get(evict.saturating_sub(1)) {
            let age = Instant::now().duration_since(oldest);
            let wait = self.window.as_secs_f64() - age.as_secs_f64();
            return wait.max(0.0);
        }
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn available_starts_at_ceiling() {
        let mut rl = RateLimiter::new(45, WINDOW);
        assert_eq!(rl.available(), 45);
    }

    #[test]
    fn records_reduce_available() {
        let mut rl = RateLimiter::new(10, WINDOW);
        for _ in 0..5 { rl.record(); }
        assert_eq!(rl.available(), 5);
    }

    #[test]
    fn a_429_pause_holds_everyone_until_it_ends() {
        let mut rl = RateLimiter::new(45, WINDOW);
        rl.pause_for(0.2);
        assert_eq!(rl.available(), 0, "a paused limiter must not hand out slots");
        let wait = rl.time_until(1);
        assert!(wait > 0.1 && wait <= 0.2, "wait {wait}");
        // A shorter pause never cuts a longer one short.
        rl.pause_for(0.01);
        assert!(rl.time_until(1) > 0.1);

        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(rl.available(), 45, "the pause should have lapsed");
        assert_eq!(rl.time_until(1), 0.0);
    }

    #[test]
    fn ceiling_at_max() {
        let mut rl = RateLimiter::new(5, WINDOW);
        for _ in 0..10 { rl.record(); }
        assert_eq!(rl.available(), 0);
    }
}
