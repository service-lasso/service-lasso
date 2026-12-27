//! Extra readiness time is shared across one interactive dependency plan.
use std::time::Duration;

pub const BASE: Duration = Duration::from_secs(6);
const MAX_EXTRA: Duration = Duration::from_secs(450);

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub initial: Duration,
    pub attempts: u64,
    pub timeout: Duration,
    pub interval: Duration,
}

impl Timing {
    fn duration(self) -> Option<Duration> {
        let attempts = u32::try_from(self.attempts).ok()?;
        self.initial
            .checked_add(self.timeout.checked_mul(attempts)?)?
            .checked_add(self.interval.checked_mul(attempts.checked_sub(1)?)?)
    }
}

#[derive(Default)]
pub struct Budget {
    remaining: Duration,
}

impl Budget {
    pub fn interactive() -> Self {
        Self {
            remaining: MAX_EXTRA,
        }
    }
    pub fn allowance(&self, mut checks: impl Iterator<Item = Timing>) -> Option<Duration> {
        if self.remaining.is_zero() {
            return Some(BASE);
        }
        let total = checks.try_fold(Duration::ZERO, |sum, check| {
            sum.checked_add(check.duration()?)
        })?;
        BASE.checked_add(total.min(self.remaining))
    }
    pub fn charge(&mut self, elapsed: Duration) {
        self.remaining = self.remaining.saturating_sub(elapsed.saturating_sub(BASE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const fn check(attempts: u64, interval: u64) -> Timing {
        Timing {
            initial: Duration::ZERO,
            attempts,
            timeout: Duration::from_secs(2),
            interval: Duration::from_millis(interval),
        }
    }
    #[test]
    fn catalog_retries_and_optional_single_attempt() {
        let interactive = Budget::interactive();
        for (timing, millis) in [
            (check(180, 500), 449500),
            (check(80, 250), 179750),
            (
                Timing {
                    initial: Duration::from_millis(325),
                    ..check(1, 5000)
                },
                2325,
            ),
        ] {
            assert_eq!(
                interactive.allowance([timing].into_iter()),
                Some(BASE + Duration::from_millis(millis))
            );
        }
        assert_eq!(
            interactive.allowance([check(1, 250), check(2, 100)].into_iter()),
            Some(BASE + Duration::from_millis(6100))
        );
    }
    #[test]
    fn only_elapsed_extension_is_charged_across_dependencies() {
        let mut budget = Budget::interactive();
        let long = || [check(1024, 60000)].into_iter();
        assert_eq!(Budget::default().allowance(long()), Some(BASE));
        budget.charge(Duration::from_secs(2));
        assert_eq!(budget.allowance(long()), Some(BASE + MAX_EXTRA));
        budget.charge(BASE + Duration::from_secs(120));
        assert_eq!(
            budget.allowance(long()),
            Some(BASE + Duration::from_secs(330))
        );
        budget.charge(Duration::MAX);
        assert_eq!(budget.allowance(long()), Some(BASE));
    }
    #[test]
    fn invalid_arithmetic_cannot_extend_a_deadline() {
        let budget = Budget::interactive();
        for bad in [
            check(0, 0),
            check(u64::MAX, 1),
            Timing {
                initial: Duration::MAX,
                ..check(1, 0)
            },
            Timing {
                timeout: Duration::MAX,
                ..check(2, 0)
            },
        ] {
            assert_eq!(budget.allowance([bad].into_iter()), None);
        }
        assert_eq!(budget.allowance(std::iter::empty()), Some(BASE));
    }
}
