// SPDX-License-Identifier: CC0-1.0

//! The parameter a container's program draws a NUMBER from, and the generator one session
//! draws it out of.
//!
//! A container definition's `command` is the argument vector the image runs
//! (`ContainerDefinition$command`), and when that vector hands a program to a shell
//! (`entryPoint` of `["bash", "-c"]`, `["sh", "-c"]`) the program is read by that shell, so
//! every parameter the shell DEFINES resolves. `RANDOM` is one of them: "Each time this
//! parameter is referenced, it expands to a random integer between 0 and 32767. Assigning a
//! value to this variable seeds the random number generator." That is how a workload states a
//! reading that VARIES — `$(( FLOOR + RANDOM % WIDTH ))` is one draw from a range — so a
//! program referencing it and a program that does not are different programs, and resolving it
//! as a name the session happens not to hold (the empty string, and therefore zero inside an
//! arithmetic expansion) collapses every such range onto its floor: one constant published for
//! a series the workload varies.
//!
//! The draw is PSEUDO-random and nothing here is a secret: a shell's own `RANDOM` is
//! documented as a random integer and is seeded, per session, from the maintained generator
//! this workspace already locks — so two sessions of one process draw different sequences, and
//! a program that seeds the parameter itself gets the sequence that seed names.

use ::std::sync::Mutex;

/// The name that parameter goes by, which is the one a program references it under.
pub(crate) const RANDOM_PARAMETER: &str = "RANDOM";

/// One PAST the largest number a reference to it yields: "a random integer between 0 and
/// 32767", so the draws are the 32768 numbers from zero.
pub(crate) const RANDOM_DRAWS_BELOW: u64 = 32_768;

/// The generator ONE session's references to that parameter are drawn out of.
///
/// Behind a lock and reachable through `&self` because a reference to the parameter is a READ
/// of a word — it stands wherever a parameter expansion may, the inside of an arithmetic
/// expansion included — while each reference ADVANCES the sequence, which is what makes two
/// references in one line two different numbers.
pub(crate) struct ShellRandom {
    /// The sequence this session is drawing from.
    generator: Mutex<::rand::rngs::StdRng>,
}

/// Written by hand rather than derived: what is diagnosable about a generator is not the state
/// it is at, and the session this one lives on is printed whole.
impl ::std::fmt::Debug for ShellRandom {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter.debug_struct("ShellRandom").finish()
    }
}

impl Default for ShellRandom {
    fn default() -> Self {
        Self::new()
    }
}

impl ShellRandom {
    /// A generator for a NEW session, seeded so this session's sequence is its own.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::from_seed(::rand::random::<u64>())
    }

    /// A generator at the sequence `seed` names — the one an assignment to the parameter
    /// selects, and what makes a program that seeds it reproducible.
    #[must_use]
    pub(crate) fn from_seed(seed: u64) -> Self {
        Self {
            generator: Mutex::new(::rand::SeedableRng::seed_from_u64(seed)),
        }
    }

    /// Put this generator at the sequence `seed` names: "assigning a value to this variable
    /// seeds the random number generator".
    pub(crate) fn seed(&self, seed: u64) {
        if let Ok(mut generator) = self.generator.lock() {
            *generator = ::rand::SeedableRng::seed_from_u64(seed);
        }
    }

    /// ONE draw: the next number of this session's sequence, inside the published range
    /// ([`RANDOM_DRAWS_BELOW`]).
    ///
    /// A lock this process has poisoned draws zero rather than unwinding the container's run:
    /// a program reading the parameter is not what that fault is about.
    pub(crate) fn draw(&self) -> u64 {
        match self.generator.lock() {
            Ok(mut generator) => {
                ::rand::Rng::random_range(&mut *generator, 0..RANDOM_DRAWS_BELOW)
            }
            Err(_) => 0,
        }
    }
}

/// The seed an ASSIGNMENT to the parameter names: the number the assigned text spells, and
/// zero for text that spells none — "assigning a value to this variable seeds the random
/// number generator" says nothing of a value that is not a number, and a shell's arithmetic
/// reads such a word as zero.
#[must_use]
pub(crate) fn seed_of(value: &str) -> u64 {
    let spelled = value.trim();
    match spelled.parse::<u64>() {
        Ok(number) => number,
        // A negative number is a 64-bit pattern like any other, taken through its own bytes
        // rather than through a cast, so nothing here loses a sign quietly.
        Err(_) => spelled
            .parse::<i64>()
            .map_or(0, |number| u64::from_le_bytes(number.to_le_bytes())),
    }
}

#[cfg(test)]
mod tests {
    use super::{seed_of, ShellRandom, RANDOM_DRAWS_BELOW};

    /// How many draws each case below takes: enough that a generator stuck on one number is
    /// certain to show it, while nothing here depends on how fast the host runs.
    const DRAWS: usize = 64;

    /// RULE: every draw is one of the published numbers, consecutive draws are not one
    /// repeated number, and two generators at the same seed draw the same sequence while one
    /// re-seeded to it goes back to that sequence's start.
    #[test]
    fn each_draw_is_in_range_and_a_seed_names_the_sequence() {
        let generator = ShellRandom::new();
        let drawn: Vec<u64> = (0..DRAWS).map(|_| generator.draw()).collect();
        assert!(
            drawn.iter().all(|value| *value < RANDOM_DRAWS_BELOW),
            "case \"the published range\": expected every draw under {RANDOM_DRAWS_BELOW}, got \
             {drawn:?}"
        );
        assert!(
            drawn.iter().any(|value| *value != drawn[0]),
            "case \"consecutive draws\": expected the sequence to move off its first number, \
             got {drawn:?}"
        );

        for seed in [0_u64, 1, 42, u64::from(u32::MAX)] {
            let first: Vec<u64> = {
                let one = ShellRandom::from_seed(seed);
                (0..DRAWS).map(|_| one.draw()).collect()
            };
            let second: Vec<u64> = {
                let other = ShellRandom::from_seed(seed);
                (0..DRAWS).map(|_| other.draw()).collect()
            };
            assert_eq!(
                first, second,
                "case {seed:?}: expected two generators at one seed to draw the same sequence, \
                 got {first:?} against {second:?}"
            );
            // ...and a generator RE-seeded to it is back at that sequence's start, which is
            // what an assignment to the parameter does to the session's own generator.
            let reused = ShellRandom::new();
            for _ in 0..DRAWS {
                let _ = reused.draw();
            }
            reused.seed(seed);
            let after: Vec<u64> = (0..DRAWS).map(|_| reused.draw()).collect();
            assert_eq!(
                after, first,
                "case {seed:?}: expected a re-seeded generator to start that sequence again, \
                 got {after:?} against {first:?}"
            );
        }
    }

    /// RULE: the seed an assignment names is the number its text spells, and text that spells
    /// none seeds with zero.
    #[test]
    fn the_seed_is_the_number_the_assigned_text_spells() {
        for (case, assigned, expected) in [
            ("a plain number", "42", 42_u64),
            ("zero", "0", 0),
            ("a number with surrounding space", " 7 ", 7),
            ("a negative number", "-1", u64::MAX),
            ("text that spells no number", "seed-me", 0),
            ("no text at all", "", 0),
        ] {
            let seed = seed_of(assigned);
            assert_eq!(
                seed, expected,
                "case {case:?}: expected {assigned:?} to seed with {expected}, got {seed}"
            );
        }
    }
}
