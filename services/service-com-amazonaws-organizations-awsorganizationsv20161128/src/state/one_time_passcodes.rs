// SPDX-License-Identifier: CC0-1.0

//! The one-time passcode a received handshake is verified by: the passcode in force, the
//! quota of new ones that can still be sent for the resource, and what presenting one or
//! asking for a new one decides.
//!
//! Some handshakes carry their recipient's identity check with them: a one-time passcode
//! is sent to "the primary email address of the invited account", and an answer to such a
//! handshake carries it — "Required only when the handshake's `Resources` includes a
//! `VERIFICATION_METHOD` entry with the value `ONE_TIME_PASSCODE`"
//! (`AcceptHandshakeRequest$OneTimePasscode`). The passcode is therefore a property of the
//! handshake rather than of a request: it is held beside the invitation it verifies
//! ([`super::InvitationRecord::verification`]), one send at a time, and every decision
//! both operations that touch it make — `AcceptHandshake`, which presents one, and
//! `ResendOneTimePasscode`, which asks for a new one — is taken here so the two cannot
//! disagree about which passcode is in force.
//!
//! One concern in one file: the passcode in force, how long it lasts, how many new ones a
//! resource can still be sent and how many wrong answers it tolerates are one subject,
//! reached through the one `crate::state` path every other record of this store is.
//!
//! The passcode itself is never part of an answer: nothing returns it, nothing logs it,
//! and the only thing a caller learns about it is how many NEW ones can still be requested
//! (`ResendOneTimePasscodeResponse$PasscodesRemaining`) and, while a send is still in its
//! cooldown, when the next one can be asked for
//! (`OneTimePasscodeResendCooldownException$NextPasscodeAvailableAt`).

use std::time::{Duration, SystemTime};

use super::*;
use crate::ops::types::{
    AccessDeniedException, ConstraintViolationException, HandshakeNotFoundException,
    OneTimePasscodeResendCooldownException,
};

/// The one-time passcode verification a received handshake requires: the passcode in
/// force, when it was sent, how many new ones can still be requested for the resource,
/// and how many wrong ones have been presented since the one in force was sent.
///
/// A send REPLACES the passcode in force — "The new passcode replaces the previous one,
/// which no longer works" (`ResendOneTimePasscode`) — so this record holds one passcode,
/// not a history, and the instant it was sent is what both its validity
/// ([`Self::expires_at`]) and the wait before the next one
/// ([`Self::next_passcode_available_at`]) are measured from.
#[derive(Clone)]
pub struct OneTimePasscodeRecord {
    /// The passcode currently in force: the one the last send put in the account's
    /// mailbox. Minted by [`ComAmazonawsOrganizationsAwsorganizationsv20161128State::mint_one_time_passcode`]
    /// and disclosed by nothing.
    pub passcode: String,
    /// When the passcode in force was sent.
    pub sent_at: SystemTime,
    /// "The number of new passcodes that you can still request for this resource"
    /// (`ResendOneTimePasscodeResponse$PasscodesRemaining`), counted down by each send
    /// from [`MAX_ONE_TIME_PASSCODE_RESENDS`].
    pub resends_remaining: i32,
    /// How many wrong passcodes have been presented since the one in force was sent. A
    /// new send clears it, which is what the attempts-exceeded refusal tells the caller
    /// to do.
    pub failed_attempts: u32,
}

/// The record formats WITHOUT the passcode in force: `OneTimePasscode` is modelled
/// `@sensitive`, so a derived `Debug` would put the passcode into whatever formatted the
/// record — this store's own struct included — while everything a reader needs about the
/// send is here.
impl ::std::fmt::Debug for OneTimePasscodeRecord {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("OneTimePasscodeRecord")
            .field("sent_at", &self.sent_at)
            .field("resends_remaining", &self.resends_remaining)
            .field("failed_attempts", &self.failed_attempts)
            .finish_non_exhaustive()
    }
}

impl OneTimePasscodeRecord {
    /// The record of a passcode just SENT: it is the one in force from `sent_at`, the
    /// resource's whole resend quota is still available, and no wrong one has been
    /// presented against it.
    pub fn sent(passcode: String, sent_at: SystemTime) -> Self {
        Self {
            passcode,
            sent_at,
            resends_remaining: MAX_ONE_TIME_PASSCODE_RESENDS,
            failed_attempts: 0,
        }
    }

    /// The instant the passcode in force stops working: `sent_at` plus
    /// [`ONE_TIME_PASSCODE_LIFETIME`].
    ///
    /// `SystemTime + Duration` panics on overflow, so an unrepresentable instant falls
    /// back to the send instant — a passcode that cannot be dated is expired rather than
    /// taking the process down.
    pub fn expires_at(&self) -> SystemTime {
        self.sent_at
            .checked_add(ONE_TIME_PASSCODE_LIFETIME)
            .unwrap_or(self.sent_at)
    }

    /// The instant a new passcode can be asked for, which
    /// `OneTimePasscodeResendCooldownException$NextPasscodeAvailableAt` reports: `sent_at`
    /// plus [`ONE_TIME_PASSCODE_RESEND_COOLDOWN`], computed without overflowing the way
    /// [`Self::expires_at`] is.
    pub fn next_passcode_available_at(&self) -> SystemTime {
        self.sent_at
            .checked_add(ONE_TIME_PASSCODE_RESEND_COOLDOWN)
            .unwrap_or(self.sent_at)
    }

    /// Whether the passcode in force has stopped working as of `now`.
    fn has_expired_at(&self, now: SystemTime) -> bool {
        now > self.expires_at()
    }

    /// Whether `now` is still inside the wait a send owes before the next one.
    fn in_cooldown_at(&self, now: SystemTime) -> bool {
        now < self.next_passcode_available_at()
    }

    /// Check the passcode an answer presented against the one in force as of `now`,
    /// counting a wrong one as an attempt.
    ///
    /// The refusals, in the order the record decides them: once
    /// [`MAX_ONE_TIME_PASSCODE_ATTEMPTS`] wrong ones have been presented the passcode in
    /// force answers nothing more and a new one has to be asked for, which is what the
    /// attempts-exceeded reason itself says; a value that is not the passcode in force
    /// does not match; and the passcode in force verifies nothing once it has expired.
    fn check(
        &mut self,
        presented: &str,
        now: SystemTime,
    ) -> Result<(), ConstraintViolationException> {
        if self.failed_attempts >= MAX_ONE_TIME_PASSCODE_ATTEMPTS {
            return Err(passcode_violation(
                ONE_TIME_PASSCODE_ATTEMPTS_EXCEEDED_REASON,
                ONE_TIME_PASSCODE_ATTEMPTS_EXCEEDED_MESSAGE,
            ));
        }
        if presented != self.passcode {
            self.failed_attempts = self.failed_attempts.saturating_add(1);
            return Err(passcode_violation(
                ONE_TIME_PASSCODE_INVALID_REASON,
                ONE_TIME_PASSCODE_INVALID_MESSAGE,
            ));
        }
        if self.has_expired_at(now) {
            return Err(passcode_violation(
                ONE_TIME_PASSCODE_EXPIRED_REASON,
                ONE_TIME_PASSCODE_EXPIRED_MESSAGE,
            ));
        }
        Ok(())
    }
}

impl InvitationRecord {
    /// Whether this invitation's handshake is answered with a one-time passcode: the
    /// `VERIFICATION_METHOD` entry its `Resources` carry is what tells a client so, and it
    /// follows this record rather than being written twice.
    pub fn requires_one_time_passcode(&self) -> bool {
        self.verification.is_some()
    }

    /// Verify the one-time passcode an answer to this invitation presented, as of `now`.
    ///
    /// The four cases are exhaustive, and each is the modelled
    /// `ConstraintViolationException` of exactly one `ConstraintViolationExceptionReason`:
    /// a handshake that requires no passcode is answered without one, and refuses a
    /// request that carries one ("If you specify this parameter for a handshake that
    /// doesn't require a passcode, the operation fails with `ConstraintViolationException`
    /// and the reason `ONE_TIME_PASSCODE_NOT_APPLICABLE`"); one that requires a passcode
    /// refuses an answer that presents none; and a presented passcode is checked against
    /// the one in force ([`OneTimePasscodeRecord::check`]).
    pub(super) fn verify_one_time_passcode(
        &mut self,
        presented: Option<&str>,
        now: SystemTime,
    ) -> Result<(), ConstraintViolationException> {
        match (self.verification.as_mut(), presented) {
            (None, None) => Ok(()),
            (None, Some(_)) => Err(passcode_violation(
                ONE_TIME_PASSCODE_NOT_APPLICABLE_REASON,
                ONE_TIME_PASSCODE_NOT_APPLICABLE_MESSAGE,
            )),
            (Some(_), None) => Err(passcode_violation(
                ONE_TIME_PASSCODE_REQUIRED_REASON,
                ONE_TIME_PASSCODE_REQUIRED_MESSAGE,
            )),
            (Some(verification), Some(presented)) => verification.check(presented, now),
        }
    }
}

/// How asking for a new one-time passcode is refused, as
/// [`ComAmazonawsOrganizationsAwsorganizationsv20161128State::resend_one_time_passcode`]
/// decides it: the modelled exception, ready to be lifted into the calling operation's own
/// error enum — `ResendOneTimePasscode` declares every one of them.
#[derive(Debug, Clone)]
pub enum PasscodeResendRefusal {
    /// No handshake of that id was sent to this account (HTTP 404).
    NotFound(HandshakeNotFoundException),
    /// A handshake this account is not the recipient of, so the passcode was not sent to
    /// it: "Only the account that receives the one-time passcode can call this operation"
    /// (HTTP 403).
    NotTheRecipient(AccessDeniedException),
    /// The resource takes no one-time passcode, is not in a state one can be sent for, or
    /// has been sent every new passcode its quota allows (HTTP 409), each carrying the
    /// `ConstraintViolationExceptionReason` that names it.
    Constraint(ConstraintViolationException),
    /// A passcode was sent too recently for another to be sent yet (HTTP 409); the answer
    /// carries the instant the next one can be asked for.
    Cooldown(OneTimePasscodeResendCooldownException),
}

impl PasscodeResendRefusal {
    /// The refusal for an id that names no handshake this account received, carrying
    /// [`HANDSHAKE_NOT_FOUND_MESSAGE`].
    fn not_found() -> Self {
        Self::NotFound(HandshakeNotFoundException {
            message: Some(HANDSHAKE_NOT_FOUND_MESSAGE.to_string()),
        })
    }

    /// The refusal for a handshake awaiting ANOTHER party's answer, whose passcode was
    /// therefore not sent to this account, carrying [`ACCESS_DENIED_MESSAGE`].
    fn not_the_recipient() -> Self {
        Self::NotTheRecipient(AccessDeniedException {
            message: Some(ACCESS_DENIED_MESSAGE.to_string()),
        })
    }

    /// The refusal for a resource no one-time passcode applies to.
    fn not_applicable() -> Self {
        Self::Constraint(passcode_violation(
            ONE_TIME_PASSCODE_NOT_APPLICABLE_REASON,
            ONE_TIME_PASSCODE_NOT_APPLICABLE_MESSAGE,
        ))
    }

    /// The refusal for a handshake that is no longer awaiting an answer, so nothing is
    /// waiting on a passcode for it.
    fn invalid_resource_state() -> Self {
        Self::Constraint(passcode_violation(
            INVALID_RESOURCE_STATE_REASON,
            INVALID_RESOURCE_STATE_MESSAGE,
        ))
    }

    /// The refusal for a resource that has been sent every new passcode
    /// [`MAX_ONE_TIME_PASSCODE_RESENDS`] allows.
    fn resend_limit_exceeded() -> Self {
        Self::Constraint(passcode_violation(
            ONE_TIME_PASSCODE_RESEND_LIMIT_EXCEEDED_REASON,
            ONE_TIME_PASSCODE_RESEND_LIMIT_EXCEEDED_MESSAGE,
        ))
    }

    /// The refusal for a request made while the last send is still in its cooldown,
    /// reporting the instant the next passcode can be asked for.
    fn cooldown(next_passcode_available_at: SystemTime) -> Self {
        Self::Cooldown(OneTimePasscodeResendCooldownException {
            message: Some(ONE_TIME_PASSCODE_RESEND_COOLDOWN_MESSAGE.to_string()),
            next_passcode_available_at: Some(::aws_smithy_types::DateTime::from(
                next_passcode_available_at,
            )),
        })
    }
}

impl ComAmazonawsOrganizationsAwsorganizationsv20161128State {
    /// Send a NEW one-time passcode for the resource `resource_id` names as of `now`, and
    /// hand back how many more can still be asked for.
    ///
    /// The ONE place a passcode is replaced, and the decision behind every refusal
    /// `ResendOneTimePasscode` can answer with ([`PasscodeResendRefusal`]), in this order:
    ///
    /// * a resource no handshake this account received carries is not found — and one this
    ///   organization holds awaiting another party's answer is refused for the CALLER,
    ///   since the passcode of such a handshake is sent to that other party;
    /// * a handshake that is answered without a passcode has none to replace;
    /// * one that is no longer awaiting an answer is not in a state a passcode can be sent
    ///   for, which is what the `INVALID_RESOURCE_STATE` reason itself states;
    /// * a resource that has been sent every new passcode its quota allows is refused
    ///   permanently, which is why that is decided before the wait below;
    /// * and a request made before the last send's cooldown has passed is told when the
    ///   next passcode can be asked for.
    ///
    /// Every one of those is decided from a READ, so a refused request mints no passcode,
    /// consumes nothing of the quota and leaves the passcode in force exactly as it was.
    /// The served path replaces it: the new passcode is the one in force from `now`, it is
    /// valid for [`ONE_TIME_PASSCODE_LIFETIME`], the wrong answers given against the
    /// previous one are forgotten, and the resource's remaining quota is one lower.
    pub fn resend_one_time_passcode(
        &mut self,
        resource_id: &str,
        now: SystemTime,
    ) -> Result<i32, PasscodeResendRefusal> {
        // Whether this organization holds the handshake awaiting another party's answer is
        // decided before the invitation record is reached, the way the accept decides it:
        // it is what tells a handshake this account may not act on from one that does not
        // exist at all.
        let awaiting_another_party = self.holds_handshake_awaiting_another_party(resource_id);

        let Some(invitation) = self.caller_invitation(resource_id) else {
            return Err(if awaiting_another_party {
                PasscodeResendRefusal::not_the_recipient()
            } else {
                PasscodeResendRefusal::not_found()
            });
        };
        let Some(verification) = invitation.verification.as_ref() else {
            return Err(PasscodeResendRefusal::not_applicable());
        };
        if invitation.handshake.state_at(now) != HANDSHAKE_STATE_REQUESTED {
            return Err(PasscodeResendRefusal::invalid_resource_state());
        }
        if verification.resends_remaining <= 0 {
            return Err(PasscodeResendRefusal::resend_limit_exceeded());
        }
        if verification.in_cooldown_at(now) {
            return Err(PasscodeResendRefusal::cooldown(
                verification.next_passcode_available_at(),
            ));
        }

        let passcode = self.mint_one_time_passcode();
        let Some(verification) = self
            .invitations
            .get_mut(resource_id)
            .and_then(|invitation| invitation.verification.as_mut())
        else {
            // The record was just read above and this store is held under one lock, so
            // this arm is unreachable; it answers the not-found refusal rather than
            // panicking if it ever is reached.
            return Err(PasscodeResendRefusal::not_found());
        };
        verification.passcode = passcode;
        verification.sent_at = now;
        verification.failed_attempts = 0;
        verification.resends_remaining = verification.resends_remaining.saturating_sub(1);
        Ok(verification.resends_remaining)
    }

    /// Mint the passcode a send puts in the account's mailbox: [`ONE_TIME_PASSCODE_LEN`]
    /// characters of the store's own id alphabet, which is within `OneTimePasscode`'s
    /// modelled `@length(0..20)` and matches its pattern `^[a-zA-Z0-9]*$`.
    ///
    /// It is minted the way every other opaque value of this store is
    /// ([`Self::mint_suffix`]), so two sends never put the same passcode in force.
    pub fn mint_one_time_passcode(&mut self) -> String {
        self.mint_suffix(ONE_TIME_PASSCODE_LEN)
    }
}

/// The `ConstraintViolationException` of `reason`, carrying that reason's own sentence.
///
/// Both operations answer these, so the pairing of a reason with its wording is made once
/// here rather than at each site.
fn passcode_violation(reason: &str, message: &str) -> ConstraintViolationException {
    ConstraintViolationException {
        message: Some(message.to_string()),
        reason: Some(reason.to_string()),
    }
}

/// The `HandshakeResourceType` carrying how the recipient of a handshake is verified.
pub const HANDSHAKE_RESOURCE_VERIFICATION_METHOD: &str = "VERIFICATION_METHOD";

/// The `VERIFICATION_METHOD` value of a handshake answered with a one-time passcode:
/// "Required only when the handshake's `Resources` includes a `VERIFICATION_METHOD` entry
/// with the value `ONE_TIME_PASSCODE`" (`AcceptHandshakeRequest$OneTimePasscode`).
pub const VERIFICATION_METHOD_ONE_TIME_PASSCODE: &str = "ONE_TIME_PASSCODE";

/// How long a sent passcode works for: "The new passcode is valid for 15 minutes"
/// (`ResendOneTimePasscode`), the same 15 minutes the expired reason states ("A passcode
/// is valid for 15 minutes").
pub const ONE_TIME_PASSCODE_LIFETIME: Duration = Duration::from_secs(15 * 60);

/// How many NEW passcodes a resource can be sent: "You can request up to three new
/// passcodes for each resource" (`ResendOneTimePasscode`). It is what
/// `PasscodesRemaining` counts down from.
pub const MAX_ONE_TIME_PASSCODE_RESENDS: i32 = 3;

/// The wait a send owes before another passcode can be asked for, which
/// `NextPasscodeAvailableAt` reports.
///
/// A CHOSEN span, not a published one: the operation's own documentation states only that
/// a request made "too soon after the previous one was sent" is refused, so the span is
/// this emulator's, short enough that a caller that waits for the instant the refusal
/// names is served straight after it.
pub const ONE_TIME_PASSCODE_RESEND_COOLDOWN: Duration = Duration::from_secs(3);

/// How many wrong passcodes the one in force tolerates before it answers nothing more.
///
/// A CHOSEN bound, not a published one: the model declares the refusal for "too many
/// incorrect one-time passcode attempts" without saying how many that is, and the way past
/// it is the one that refusal names — ask for a new passcode, which clears the count.
pub const MAX_ONE_TIME_PASSCODE_ATTEMPTS: u32 = 3;

/// The length of a minted passcode, within `OneTimePasscode`'s modelled `@length(0..20)`.
const ONE_TIME_PASSCODE_LEN: u32 = 6;

/// The `ConstraintViolationExceptionReason` for an answer that presents no passcode to a
/// handshake that is verified by one.
pub const ONE_TIME_PASSCODE_REQUIRED_REASON: &str = "ONE_TIME_PASSCODE_REQUIRED";

/// The message that goes with [`ONE_TIME_PASSCODE_REQUIRED_REASON`]: the sentences
/// `ConstraintViolationException` states for that reason, word for word
/// (`smithy_query(query="doc",shape="ConstraintViolationException")`).
pub const ONE_TIME_PASSCODE_REQUIRED_MESSAGE: &str = "This operation requires a one-time passcode. In the OneTimePasscode parameter, specify the passcode that we sent to the primary email address of the account.";

/// The `ConstraintViolationExceptionReason` for a presented passcode that is not the one
/// in force.
pub const ONE_TIME_PASSCODE_INVALID_REASON: &str = "ONE_TIME_PASSCODE_INVALID";

/// The message that goes with [`ONE_TIME_PASSCODE_INVALID_REASON`]: that reason's own
/// sentences, word for word.
pub const ONE_TIME_PASSCODE_INVALID_MESSAGE: &str =
    "The one-time passcode doesn't match. Check the passcode in the most recent email, and then try again.";

/// The `ConstraintViolationExceptionReason` for the passcode in force once it has passed
/// [`ONE_TIME_PASSCODE_LIFETIME`].
pub const ONE_TIME_PASSCODE_EXPIRED_REASON: &str = "ONE_TIME_PASSCODE_EXPIRED";

/// The message that goes with [`ONE_TIME_PASSCODE_EXPIRED_REASON`]: that reason's own
/// sentences, word for word.
pub const ONE_TIME_PASSCODE_EXPIRED_MESSAGE: &str = "The one-time passcode expired. A passcode is valid for 15 minutes. Request a new passcode with ResendOneTimePasscode, and then try again.";

/// The `ConstraintViolationExceptionReason` for a passcode in force that has been answered
/// wrongly [`MAX_ONE_TIME_PASSCODE_ATTEMPTS`] times.
pub const ONE_TIME_PASSCODE_ATTEMPTS_EXCEEDED_REASON: &str = "ONE_TIME_PASSCODE_ATTEMPTS_EXCEEDED";

/// The message that goes with [`ONE_TIME_PASSCODE_ATTEMPTS_EXCEEDED_REASON`]: that
/// reason's own sentences, word for word.
pub const ONE_TIME_PASSCODE_ATTEMPTS_EXCEEDED_MESSAGE: &str = "Too many incorrect one-time passcode attempts. Request a new passcode with ResendOneTimePasscode, and then try again.";

/// The `ConstraintViolationExceptionReason` for a one-time passcode named on a resource
/// that is not verified by one.
pub const ONE_TIME_PASSCODE_NOT_APPLICABLE_REASON: &str = "ONE_TIME_PASSCODE_NOT_APPLICABLE";

/// The message that goes with [`ONE_TIME_PASSCODE_NOT_APPLICABLE_REASON`]: that reason's
/// own sentence, word for word.
pub const ONE_TIME_PASSCODE_NOT_APPLICABLE_MESSAGE: &str =
    "One-time passcodes don't apply to this resource.";

/// The `ConstraintViolationExceptionReason` for a resource that has been sent every new
/// passcode [`MAX_ONE_TIME_PASSCODE_RESENDS`] allows.
pub const ONE_TIME_PASSCODE_RESEND_LIMIT_EXCEEDED_REASON: &str =
    "ONE_TIME_PASSCODE_RESEND_LIMIT_EXCEEDED";

/// The message that goes with [`ONE_TIME_PASSCODE_RESEND_LIMIT_EXCEEDED_REASON`]: that
/// reason's own sentences, word for word.
pub const ONE_TIME_PASSCODE_RESEND_LIMIT_EXCEEDED_MESSAGE: &str = "You requested the maximum number of new one-time passcodes for this resource. For next steps, see the Organizations User Guide.";

/// The `ConstraintViolationExceptionReason` for a request against a resource that is not
/// in a state it can be served in — a handshake no longer awaiting an answer, which is the
/// example that reason itself gives.
pub const INVALID_RESOURCE_STATE_REASON: &str = "INVALID_RESOURCE_STATE";

/// The message that goes with [`INVALID_RESOURCE_STATE_REASON`]: that reason's own
/// sentences, word for word.
pub const INVALID_RESOURCE_STATE_MESSAGE: &str = "The resource isn't in a valid state for this request. For example, you can't request a one-time passcode for a handshake that isn't in the OPEN state.";

/// The `OneTimePasscodeResendCooldownException` message for a request made before the last
/// send's cooldown has passed: the sentences the error itself states, word for word
/// (`smithy_query(query="doc",shape="OneTimePasscodeResendCooldownException")`).
pub const ONE_TIME_PASSCODE_RESEND_COOLDOWN_MESSAGE: &str =
    "You just requested a one-time passcode. You can request a new one after the time shown in NextPasscodeAvailableAt.";
