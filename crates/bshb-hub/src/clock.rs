//! The wall clock for time-dependent values (motion hold time, next schedule switch point).

use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Milliseconds since the epoch: the system clock, moved by how far Tokio's clock is off the
/// real one. They only differ while Tokio's time is paused (tests), so timed behaviour can be
/// tested with `tokio::time::advance`; otherwise this is the system clock.
pub(crate) fn now_millis() -> u64 {
    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let tokio = tokio::time::Instant::now().into_std();
    let real = Instant::now();
    let shifted = match tokio.checked_duration_since(real) {
        Some(ahead) => wall.saturating_add(ahead),
        None => wall.saturating_sub(real.duration_since(tokio)),
    };
    u64::try_from(shifted.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn system_millis() -> u64 {
        u64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
        )
        .unwrap_or_default()
    }

    #[test]
    fn follows_the_system_clock() {
        let before = system_millis();
        let now = now_millis();
        // Tokio's and the real clock are read a moment apart: allow a millisecond.
        assert!((before - 1..=system_millis()).contains(&now), "{now}");
    }

    #[tokio::test(start_paused = true)]
    async fn follows_paused_tokio_time() {
        let before = now_millis();
        tokio::time::advance(Duration::from_secs(60)).await;
        let elapsed = now_millis() - before;
        assert!((60_000..61_000).contains(&elapsed), "{elapsed}");
    }
}
