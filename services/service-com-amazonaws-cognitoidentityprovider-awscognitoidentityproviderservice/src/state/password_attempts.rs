// SPDX-License-Identifier: CC0-1.0

//! The failed-password counter and the LOCKOUT it earns a user, read and written
//! by every path of this service that verifies a user's password.
//!
//! Amazon Cognito does not let a caller present passwords for one user without
//! limit: once the attempts are spent the user is locked out and every
//! password-based sign-in of it is refused with
//! [`PASSWORD_ATTEMPTS_EXCEEDED_MESSAGE`] for the lockout window — the CORRECT
//! password included, which is what makes the lockout observable as a state of
//! the user rather than as a judgement of the credential presented. Nothing a
//! caller presents inside the window counts for or against it, so repeating the
//! attempt neither extends the lockout nor lifts it; the window lifting is what
//! restores the attempts.
//!
//! The counter belongs to the USER, so it is the same whichever flow presented
//! the password: `InitiateAuth` with `USER_PASSWORD_AUTH`, `AdminInitiateAuth`
//! with `ADMIN_USER_PASSWORD_AUTH`, the choice-based sign-in's `PASSWORD` answer
//! and the secure-remote-password claim all reach [`PasswordAttempt`] through
//! this one judgement. A credential that is not a password — a custom-auth
//! answer, a one-time password, a passkey assertion — is judged by its own
//! challenge and counts here not at all.

use super::*;

/// How many password-based sign-ins of one user may be refused for the wrong
/// password before the user is locked out.
///
/// Amazon Cognito bounds the attempts rather than letting a caller present
/// passwords without limit — the refusal it answers once they are spent reports
/// the attempts as exceeded ([`PASSWORD_ATTEMPTS_EXCEEDED_MESSAGE`]) — and
/// publishes no number for it, so this bound is this emulator's own: small enough
/// that the lockout is reached inside a run of wrong passwords, and above one so
/// a caller that mistypes a password can correct it.
pub const MAX_PASSWORD_ATTEMPTS: u32 = 5;

/// How long a user stays locked out once its password attempts are spent.
///
/// Amazon Cognito publishes no duration for it either, so this window is this
/// emulator's own: long enough that a caller which crosses the threshold really
/// observes the lockout holding across several attempts — including attempts with
/// the correct password — and short enough that the sign-in it protects becomes
/// available again without the caller having to do anything.
pub const PASSWORD_LOCKOUT: Duration = Duration::from_secs(30);

/// The message every password-based sign-in of a locked-out user is refused
/// with, under `NotAuthorizedException`, which "is thrown when a user isn't
/// authorized" (this service's model).
///
/// Entirely fixed text: it reports that the attempts are exceeded and names
/// neither the user, the app client, the attempts spent nor when the lockout
/// lifts — so a caller can tell a locked-out user apart from a wrong password
/// ([`INCORRECT_CREDENTIALS_MESSAGE`]) and learns nothing else about the account.
pub const PASSWORD_ATTEMPTS_EXCEEDED_MESSAGE: &str = "Password attempts exceeded";

/// What presenting a password for one user DID
/// ([`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::judge_password_proof`]).
/// The operation that asked maps each one to a modelled error IT declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordAttempt {
    /// The password is this user's and the user is not locked out, so the
    /// sign-in goes on; the failed attempts are given back.
    Verified,
    /// The password is not this user's, and the attempt is recorded. How many
    /// attempts remain is not reported, so the refusal says only that the
    /// credential was wrong.
    Incorrect,
    /// Every password-based sign-in of this user is refused for the lockout
    /// window ([`PASSWORD_LOCKOUT`]), whatever password was presented.
    LockedOut,
}

/// One user's password-attempt state: the refusals counted against it and the
/// lockout they earned.
///
/// Held as one value because the two only ever move together — the count is what
/// enters the lockout and the lockout lifting is what restores the count — so no
/// path can advance one of them and leave the other behind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PasswordAttempts {
    /// How many password-based sign-ins have been refused for the WRONG password
    /// since the last accepted one, or since the last lockout was entered.
    failures: u32,
    /// When the lockout the failures earned LIFTS, and `None` while the user is
    /// not locked out.
    lockout_until: Option<SystemTime>,
}

impl PasswordAttempts {
    /// Whether the clock is still inside the lockout window as of `now`, so every
    /// password-based sign-in of this user is refused.
    ///
    /// A PURE read: the window lifting is applied where the attempt is judged
    /// ([`PasswordAttempts::judge`]).
    #[must_use]
    pub fn exceeded(&self, now: SystemTime) -> bool {
        self.lockout_until.is_some_and(|lifts_at| now < lifts_at)
    }

    /// Judge one password-based sign-in as of `now`, where `proved` says whether
    /// the credential presented IS the user's password, and record what the
    /// attempt spends.
    fn judge(&mut self, proved: bool, now: SystemTime) -> PasswordAttempt {
        // Inside the window nothing the caller presents is judged at all: the
        // lockout is the answer, and the attempt neither counts nor extends it.
        if self.exceeded(now) {
            return PasswordAttempt::LockedOut;
        }
        // The window has lifted, so what it was holding is given back before this
        // attempt is counted.
        self.lockout_until = None;
        if proved {
            // An accepted password is the proof the attempts were bounding for,
            // so nothing of them is carried into the next sign-in.
            self.failures = 0;
            return PasswordAttempt::Verified;
        }
        self.failures = self.failures.saturating_add(1);
        if self.failures < MAX_PASSWORD_ATTEMPTS {
            return PasswordAttempt::Incorrect;
        }
        // The attempts are spent: the user is locked out for the window, and the
        // count starts again from the lockout rather than carrying failures
        // across it. CHECKED, because an instant this clock cannot represent must
        // not leave a user locked out for good.
        self.failures = 0;
        self.lockout_until = now.checked_add(PASSWORD_LOCKOUT);
        if self.lockout_until.is_some() {
            PasswordAttempt::LockedOut
        } else {
            PasswordAttempt::Incorrect
        }
    }
}

impl ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState {
    /// Judge one password-based sign-in of `username` in `user_pool_id` as of
    /// `now`, where `proved` is whether the credential the request presented IS
    /// this user's password, and record what the attempt spends.
    ///
    /// Every path that verifies a password asks this one question, so the counter
    /// and the lockout cannot differ between the flows: a user locked out through
    /// one of them is locked out in all of them.
    ///
    /// A user this service no longer holds is nobody to count against, and is
    /// reported as the wrong credential its caller refuses it as.
    pub fn judge_password_proof(
        &mut self,
        user_pool_id: &str,
        username: &str,
        proved: bool,
        now: SystemTime,
    ) -> PasswordAttempt {
        let Some(user) = self
            .pool_mut(user_pool_id)
            .and_then(|pool| pool.user_mut(username))
        else {
            return PasswordAttempt::Incorrect;
        };
        user.password_attempts.judge(proved, now)
    }

    /// Judge the password `presented` for `username` in `user_pool_id` as of
    /// `now`: the same judgement as [`Self::judge_password_proof`], for the flows
    /// that carry the password itself rather than a claim computed from it.
    pub fn judge_password(
        &mut self,
        user_pool_id: &str,
        username: &str,
        presented: &str,
        now: SystemTime,
    ) -> PasswordAttempt {
        let proved = self
            .pool(user_pool_id)
            .and_then(|pool| pool.user(username))
            .is_some_and(|user| user.password.as_deref() == Some(presented));
        self.judge_password_proof(user_pool_id, username, proved, now)
    }

    /// Whether every password-based sign-in of `username` in `user_pool_id` is
    /// refused as of `now` ([`PasswordAttempts::exceeded`]).
    ///
    /// A PURE read, for the legs that present no password of their own and so
    /// have nothing to count: the secure-remote-password exchange a sign-in
    /// SERVES before any claim is made, and the choice-based answer that selects
    /// it. A locked-out user is refused there rather than served a challenge its
    /// own claim could never complete.
    #[must_use]
    pub fn password_attempts_exceeded(
        &self,
        user_pool_id: &str,
        username: &str,
        now: SystemTime,
    ) -> bool {
        self.pool(user_pool_id)
            .and_then(|pool| pool.user(username))
            .is_some_and(|user| user.password_attempts.exceeded(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: wrong passwords are counted, the attempts are bounded, the lockout
    /// the last one earns refuses every password — the right one included — and
    /// the window lifting is what gives the attempts back.
    #[test]
    fn the_attempts_a_user_is_locked_out_after_are_bounded_and_lift_with_the_clock() {
        // The rows span how many wrong passwords are presented before the next
        // attempt: none, one, one short of the bound, the bound itself, and one
        // past it.
        let rows: [(&str, u32); 5] = [
            ("no wrong password at all", 0),
            ("one wrong password", 1),
            ("one short of the bound", MAX_PASSWORD_ATTEMPTS - 1),
            ("the bound itself", MAX_PASSWORD_ATTEMPTS),
            ("one past the bound", MAX_PASSWORD_ATTEMPTS + 1),
        ];
        let started = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        for (case, wrong) in rows {
            let mut attempts = PasswordAttempts::default();
            let mut locked = false;
            for attempt in 1..=wrong {
                let judged = attempts.judge(false, started);
                // Every wrong password up to the bound is the wrong credential it
                // is; the one that spends the last attempt locks the user out,
                // and every further attempt inside the window is the lockout.
                let expected = if attempt >= MAX_PASSWORD_ATTEMPTS {
                    PasswordAttempt::LockedOut
                } else {
                    PasswordAttempt::Incorrect
                };
                assert_eq!(
                    judged, expected,
                    "case {case:?}: wrong password {attempt} is {expected:?}, got {judged:?}"
                );
                locked = judged == PasswordAttempt::LockedOut;
            }
            assert_eq!(
                attempts.exceeded(started),
                locked,
                "case {case:?}: the user is locked out exactly when the attempts are spent, got \
                 {attempts:?}"
            );

            // The RIGHT password is refused for as long as the lockout holds and
            // is accepted once it has lifted; a user that was never locked out
            // has it accepted straight away.
            let lifts_at = started + PASSWORD_LOCKOUT;
            if locked {
                let held = attempts.judge(true, lifts_at - Duration::from_secs(1));
                assert_eq!(
                    held,
                    PasswordAttempt::LockedOut,
                    "case {case:?}: the right password is refused while the lockout holds, got \
                     {held:?}"
                );
            }
            let lifted = attempts.judge(true, lifts_at);
            assert_eq!(
                lifted,
                PasswordAttempt::Verified,
                "case {case:?}: the right password is accepted once the window lifted, got \
                 {lifted:?}"
            );
            assert_eq!(
                attempts,
                PasswordAttempts::default(),
                "case {case:?}: an accepted password gives every attempt back, got {attempts:?}"
            );
        }
    }
}
