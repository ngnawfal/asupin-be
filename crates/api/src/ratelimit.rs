//! Small in-process fixed-window rate limiter (per key). Good enough for a single instance;
//! swap for Redis when scaling out horizontally.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use crate::error::AppError;

#[derive(Default)]
pub struct RateLimiter {
    windows: Mutex<HashMap<String, (Instant, u32)>>,
}

impl RateLimiter {
    /// Counts one hit for `key`; errors with `RATE_LIMITED` beyond `max` hits per `window`.
    pub fn check(&self, key: &str, max: u32, window: Duration) -> Result<(), AppError> {
        let now = Instant::now();
        let mut map = self.windows.lock().unwrap_or_else(|p| p.into_inner());
        if map.len() > 10_000 {
            map.retain(|_, (start, _)| now.duration_since(*start) < Duration::from_secs(3600));
        }
        let entry = map.entry(key.to_string()).or_insert((now, 0));
        if now.duration_since(entry.0) >= window {
            *entry = (now, 0);
        }
        if entry.1 >= max {
            return Err(AppError::RateLimited);
        }
        entry.1 += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_after_max_and_isolates_keys() {
        let l = RateLimiter::default();
        let w = Duration::from_secs(60);
        for _ in 0..3 {
            l.check("a", 3, w).unwrap();
        }
        assert!(matches!(l.check("a", 3, w), Err(AppError::RateLimited)));
        l.check("b", 3, w).unwrap();
    }

    #[test]
    fn window_resets() {
        let l = RateLimiter::default();
        let w = Duration::from_millis(20);
        l.check("a", 1, w).unwrap();
        assert!(l.check("a", 1, w).is_err());
        std::thread::sleep(Duration::from_millis(30));
        l.check("a", 1, w).unwrap();
    }
}
