//! Cooldowns: a limit on how often something can be used.

use std::collections::HashMap;
use std::hash::Hash;

/// Default pause between skill checks, in seconds. A DM can change it per session.
pub const DEFAULT_CHECK_COOLDOWN_SECS: f32 = 30.0;

/// One cooldown per key (for example, per player), all with the same length.
#[derive(Clone, Debug)]
pub struct Cooldowns<K> {
    duration: f32,
    now: f32,
    ready_at: HashMap<K, f32>,
}

impl<K: Hash + Eq + Copy> Cooldowns<K> {
    pub fn new(duration: f32) -> Self {
        Self { duration: duration.max(0.0), now: 0.0, ready_at: HashMap::new() }
    }

    pub fn duration(&self) -> f32 {
        self.duration
    }

    /// Changes the length of future cooldowns. One already running is left alone.
    pub fn set_duration(&mut self, secs: f32) {
        self.duration = secs.max(0.0);
    }

    pub fn tick(&mut self, dt: f32) {
        self.now += dt;
    }

    pub fn remaining(&self, key: K) -> f32 {
        (self.ready_at.get(&key).copied().unwrap_or(0.0) - self.now).max(0.0)
    }

    pub fn ready(&self, key: K) -> bool {
        self.remaining(key) <= 0.0
    }

    /// Start the cooldown for `key`. Returns its length.
    pub fn start(&mut self, key: K) -> f32 {
        self.ready_at.insert(key, self.now + self.duration);
        self.duration
    }
}

impl<K: Hash + Eq + Copy> Default for Cooldowns<K> {
    fn default() -> Self {
        Self::new(DEFAULT_CHECK_COOLDOWN_SECS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_ready() {
        let c: Cooldowns<u32> = Cooldowns::new(30.0);
        assert!(c.ready(1));
        assert_eq!(c.remaining(1), 0.0);
    }

    #[test]
    fn blocks_until_the_time_has_passed() {
        let mut c = Cooldowns::new(30.0);
        c.start(1u32);
        assert!(!c.ready(1));
        c.tick(29.9);
        assert!(!c.ready(1));
        c.tick(0.2);
        assert!(c.ready(1));
    }

    #[test]
    fn remaining_counts_down() {
        let mut c = Cooldowns::new(30.0);
        c.start(1u32);
        c.tick(10.0);
        assert!((c.remaining(1) - 20.0).abs() < 0.001);
    }

    #[test]
    fn keys_are_independent() {
        let mut c = Cooldowns::new(30.0);
        c.start(1u32);
        assert!(!c.ready(1));
        assert!(c.ready(2));
    }

    #[test]
    fn zero_duration_never_blocks() {
        let mut c = Cooldowns::new(0.0);
        c.start(1u32);
        assert!(c.ready(1));
    }

    #[test]
    fn changing_duration_leaves_a_running_cooldown_alone() {
        let mut c = Cooldowns::new(30.0);
        c.start(1u32);
        c.set_duration(5.0);
        assert!((c.remaining(1) - 30.0).abs() < 0.001);
        c.tick(30.0);
        c.start(1);
        assert!((c.remaining(1) - 5.0).abs() < 0.001);
    }

    #[test]
    fn negative_duration_is_clamped() {
        let mut c: Cooldowns<u32> = Cooldowns::new(-5.0);
        assert_eq!(c.duration(), 0.0);
        c.set_duration(-1.0);
        assert_eq!(c.duration(), 0.0);
    }
}
