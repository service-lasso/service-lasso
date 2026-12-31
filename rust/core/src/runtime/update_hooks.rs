//! In-memory decisions only. The parent owns durable admission and all effects.
use anyhow::{Result, bail, ensure};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Pre,
    Post,
    Rollback,
    Failure,
}
impl Phase {
    pub const ORDER: [Self; 4] = [Self::Pre, Self::Post, Self::Rollback, Self::Failure];
    pub fn name(self) -> &'static str {
        match self {
            Self::Pre => "preUpgrade",
            Self::Post => "postUpgrade",
            Self::Rollback => "rollback",
            Self::Failure => "onFailure",
        }
    }
}

#[derive(PartialEq, Eq)]
pub struct Inputs([Option<String>; 4]);
impl Inputs {
    pub fn capture(mut prepare: impl FnMut(Phase) -> Result<Option<String>>) -> Result<Self> {
        let mut values: [Option<String>; 4] = Default::default();
        for (slot, phase) in values.iter_mut().zip(Phase::ORDER) {
            *slot = prepare(phase)?;
            if let Some(digest) = slot {
                let raw = digest
                    .strip_prefix("hook-")
                    .ok_or_else(|| anyhow::anyhow!("hook digest"))?;
                ensure!(
                    raw.len() == 64
                        && raw
                            .bytes()
                            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')),
                    "hook digest"
                );
            }
        }
        Ok(Self(values))
    }
    fn binding(&self, phase: Phase) -> Option<&str> {
        self.0[phase as usize].as_deref()
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Hook(Phase),
    Install,
    Succeeded,
    Failed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Hook { phase: Phase, blocked: bool },
    Installed,
    ExtractionFailed,
}

pub struct Plan {
    inputs: Inputs,
    next: Step,
}
impl Plan {
    pub fn new(inputs: Inputs) -> Self {
        let mut plan = Self {
            inputs,
            next: Step::Hook(Phase::Pre),
        };
        plan.skip_absent();
        plan
    }
    pub fn current(&self, observed: &Inputs) -> Result<Step> {
        ensure!(observed == &self.inputs, "update hook inputs changed");
        Ok(self.next)
    }
    pub fn binding(&self, observed: &Inputs, phase: Phase) -> Result<&str> {
        ensure!(
            self.current(observed)? == Step::Hook(phase),
            "unexpected phase"
        );
        self.inputs
            .binding(phase)
            .ok_or_else(|| anyhow::anyhow!("missing hook"))
    }
    pub fn advance(&mut self, observed: &Inputs, outcome: Outcome) -> Result<()> {
        self.next = match (self.current(observed)?, outcome) {
            (Step::Hook(expected), Outcome::Hook { phase, blocked }) if phase == expected => {
                Self::after(phase, blocked)
            }
            (Step::Install, Outcome::Installed) => Step::Hook(Phase::Post),
            (Step::Install, Outcome::ExtractionFailed) => Step::Hook(Phase::Rollback),
            _ => bail!("out of order hook receipt"),
        };
        self.skip_absent();
        Ok(())
    }
    fn after(phase: Phase, blocked: bool) -> Step {
        match phase {
            Phase::Pre | Phase::Post if blocked => Step::Hook(Phase::Rollback),
            Phase::Pre => Step::Install,
            Phase::Post => Step::Succeeded,
            Phase::Rollback => Step::Hook(Phase::Failure),
            Phase::Failure => Step::Failed,
        }
    }
    fn skip_absent(&mut self) {
        while let Step::Hook(phase) = self.next {
            if self.inputs.binding(phase).is_some() {
                break;
            }
            self.next = Self::after(phase, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn inputs(mask: u8) -> Inputs {
        Inputs::capture(|p| {
            Ok((mask & (1 << p as u8) != 0).then(|| format!("hook-{:064x}", p as u8)))
        })
        .unwrap()
    }
    #[test]
    fn every_phase_subset_respects_block_and_failure_order() {
        use Phase::*;
        for mask in 0..16 {
            for blocks in 0..16 {
                for extraction_failed in [false, true] {
                    let observed = inputs(mask);
                    let mut plan = Plan::new(inputs(mask));
                    let mut effects = Vec::new();
                    let mut installs = 0;
                    let terminal = loop {
                        assert!(effects.len() <= 4 && installs <= 1);
                        let outcome = match plan.current(&observed).unwrap() {
                            Step::Hook(phase) => {
                                assert!(plan.binding(&observed, phase).is_ok());
                                effects.push(phase);
                                Outcome::Hook {
                                    phase,
                                    blocked: blocks & (1 << phase as u8) != 0,
                                }
                            }
                            Step::Install => {
                                installs += 1;
                                if extraction_failed {
                                    Outcome::ExtractionFailed
                                } else {
                                    Outcome::Installed
                                }
                            }
                            end => break end,
                        };
                        plan.advance(&observed, outcome).unwrap();
                        assert!(plan.advance(&observed, outcome).is_err());
                    };
                    let early = mask & blocks & 1 != 0;
                    let failed = early || extraction_failed || mask & blocks & 2 != 0;
                    assert_eq!(installs, u8::from(!early));
                    assert_eq!(
                        terminal,
                        if failed {
                            Step::Failed
                        } else {
                            Step::Succeeded
                        }
                    );
                    let mut expected = vec![Pre];
                    if !early && !extraction_failed {
                        expected.push(Post);
                    }
                    if failed {
                        expected.extend([Rollback, Failure]);
                    }
                    expected.retain(|p| mask & (1 << *p as u8) != 0);
                    assert_eq!(effects, expected);
                }
            }
        }
    }
    #[test]
    fn input_drift_and_reordered_receipts_refuse() {
        let mut p = Plan::new(inputs(15));
        for mask in 0..15 {
            assert!(p.current(&inputs(mask)).is_err());
        }
        assert!(p.advance(&inputs(15), Outcome::Installed).is_err());
        assert!(p.binding(&inputs(15), Phase::Post).is_err());
        assert!(Inputs::capture(|_| Ok(Some("hook-private".into()))).is_err());
        assert!(Inputs::capture(|_| bail!("invalid phase")).is_err());
        assert_eq!(p.current(&inputs(15)).unwrap(), Step::Hook(Phase::Pre));
    }
}
