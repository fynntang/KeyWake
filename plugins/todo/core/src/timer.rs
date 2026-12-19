//! A focus session is transient. Wall-clock changes and delayed UI frames
//! cannot make the countdown drift.
use std::time::{Duration, Instant};

pub const MAX_MINUTES: u32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Ready,
    Running,
    Paused,
    Finished,
}

#[derive(Clone, Copy)]
enum State {
    Ready,
    Running(Instant),
    Paused(Duration),
}

pub struct Timer {
    minutes: u32,
    state: State,
}

impl Default for Timer {
    fn default() -> Self {
        Self {
            minutes: 25,
            state: State::Ready,
        }
    }
}

impl Timer {
    pub fn minutes(&self) -> u32 {
        self.minutes
    }

    pub fn phase(&self, now: Instant) -> Phase {
        match self.state {
            State::Ready => Phase::Ready,
            State::Paused(_) => Phase::Paused,
            State::Running(end) if end <= now => Phase::Finished,
            State::Running(_) => Phase::Running,
        }
    }

    fn remaining(&self, now: Instant) -> Duration {
        match self.state {
            State::Ready => Duration::from_secs(u64::from(self.minutes) * 60),
            State::Paused(left) => left,
            State::Running(end) => end.saturating_duration_since(now),
        }
    }

    pub fn seconds(&self, now: Instant) -> u64 {
        let left = self.remaining(now);
        left.as_secs() + u64::from(left.subsec_nanos() != 0)
    }

    /// Sleep until the display changes. No polling while idle or paused.
    pub fn next_tick(&self, now: Instant) -> Option<Duration> {
        if self.phase(now) != Phase::Running {
            return None;
        }
        let nanos = self.remaining(now).subsec_nanos();
        Some(if nanos == 0 {
            Duration::from_secs(1)
        } else {
            Duration::from_nanos(nanos.into())
        })
    }

    pub fn set_minutes(&mut self, minutes: u32, now: Instant) {
        if matches!(self.phase(now), Phase::Ready | Phase::Finished) {
            self.minutes = minutes.clamp(1, MAX_MINUTES);
            self.reset();
        }
    }

    pub fn toggle(&mut self, now: Instant) {
        self.state = match self.phase(now) {
            Phase::Running => State::Paused(self.remaining(now)),
            Phase::Paused => State::Running(now + self.remaining(now)),
            Phase::Ready | Phase::Finished => {
                State::Running(now + Duration::from_secs(u64::from(self.minutes) * 60))
            }
        };
    }

    pub fn reset(&mut self) {
        self.state = State::Ready;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_keeps_fraction_and_resume_skips_missed_frames() {
        let mut timer = Timer::default();
        let start = Instant::now();
        assert_eq!(timer.minutes(), 25);
        assert_eq!(timer.next_tick(start), None);
        timer.toggle(start);
        let pause = start + Duration::from_millis(8_750);
        assert_eq!(timer.seconds(pause), 1492);
        timer.toggle(pause);
        let resume = pause + Duration::from_secs(80);
        assert_eq!(timer.next_tick(resume), None);
        assert_eq!(timer.seconds(resume), 1492);
        timer.toggle(resume);
        assert_eq!(timer.next_tick(resume), Some(Duration::from_millis(250)));
        assert_eq!(timer.seconds(resume + Duration::from_millis(250)), 1491);
        let finish = resume + Duration::from_secs(1492);
        assert_eq!(timer.seconds(finish), 0);
        assert_eq!(timer.phase(finish), Phase::Finished);
        assert_eq!(timer.next_tick(finish), None);
        timer.toggle(finish);
        assert_eq!(timer.seconds(finish), 1500);
    }

    #[test]
    fn adjusting_duration_never_discards_an_active_session() {
        let mut timer = Timer::default();
        let now = Instant::now();
        timer.set_minutes(0, now);
        assert_eq!(timer.minutes(), 1);
        timer.toggle(now);
        timer.set_minutes(45, now);
        assert_eq!(timer.minutes(), 1);
        timer.toggle(now);
        timer.set_minutes(10, now);
        assert_eq!(timer.phase(now), Phase::Paused);
        assert_eq!(timer.minutes(), 1);
        timer.reset();
        assert_eq!(timer.phase(now), Phase::Ready);
        timer.set_minutes(999, now);
        assert_eq!(timer.minutes(), MAX_MINUTES);
        timer.set_minutes(7, now);
        timer.toggle(now);
        let end = now + Duration::from_secs(420);
        assert_eq!(timer.phase(end), Phase::Finished);
        timer.set_minutes(18, end);
        assert_eq!(timer.phase(end), Phase::Ready);
        assert_eq!(timer.seconds(end), 1080);
    }
}
