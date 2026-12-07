// SPDX-License-Identifier: CC0-1.0

//! The invitations to join an organization this account has RECEIVED, and what answering
//! one records.
//!
//! An account comes to belong to an organization it did not create in exactly one way: the
//! organization invites it and the invited account accepts the invitation — "Only a member
//! account can accept the following handshakes: Invitation to join (`INVITE`)"
//! (`AcceptHandshake`) — which is what makes it a member of an organization whose
//! management account is ANOTHER account. That accept is therefore the one request that
//! writes
//! [`ComAmazonawsOrganizationsAwsorganizationsv20161128State::member_organization`], and
//! the counterpart of `CreateOrganization`, which writes the organization this account
//! MANAGES.
//!
//! An invitation travels as a handshake, "the secure exchange of information between two
//! Amazon Web Services accounts: a sender and a recipient" (`Handshake`), so an invitation
//! to THIS account has a sender that is not this account: only the inviting organization's
//! own management account can send one ("You can only call this operation from the
//! management account", `InviteAccountToOrganization`), and this emulator presents a single
//! account ([`::engine::emulator_account_id`]). The handshake an organization outside this
//! emulator has sent this account is therefore part of the environment this control plane
//! presents, recorded as the store's initial state
//! ([`ComAmazonawsOrganizationsAwsorganizationsv20161128State::default`]) — the way the
//! organization a client creates is part of what a REQUEST records.
//!
//! What an invitation is NOT is membership. It is `REQUESTED` — "Handshake awaiting a
//! response from the recipient" (`Handshake$State`) — until a request answers it, so an
//! account that has answered none belongs to no organization, every organization-scoped
//! read is refused for it (`AWSOrganizationsNotInUseException`), and which of the two
//! topologies this account stands in is the client's to choose: accept the invitation and
//! be a member of an organization another account manages, or create one and manage it.
//! The way back out is that member account's own `LeaveOrganization`.
//!
//! One concern in one file: a handshake's own vocabulary — the record, its parties, its
//! states and its resources — is [`super::responsibility_transfers`]'s, because a
//! handshake is how every invitation of this control plane travels, and both kinds are
//! reached through one `crate::state` path.

use std::time::SystemTime;

use super::*;
use crate::ops::types::{
    AccessDeniedException, ConstraintViolationException, HandshakeAlreadyInStateException,
    HandshakeConstraintViolationException, HandshakeNotFoundException,
    InvalidHandshakeTransitionException,
};

/// One invitation to join an organization, keyed in the store by its handshake's `h-…` id.
///
/// The two sides of it: the handshake the invitation travels as — which is what a client
/// lists, answers and reads the outcome from — and the organization the account that
/// accepts it comes to belong to, held whole so the membership an accept writes is the
/// organization the invitation was for rather than a second record built beside it.
#[derive(Debug, Clone)]
pub struct InvitationRecord {
    /// The handshake this invitation travels as, in the state it currently stands in.
    pub handshake: HandshakeRecord,
    /// The organization this invitation is INTO: an organization another account manages,
    /// so its `master_account_id` is never the account this emulator presents.
    pub organization: OrganizationRecord,
    /// The one-time passcode this invitation is answered with, when its handshake is
    /// verified that way, and `None` when it is answered without one.
    ///
    /// Some handshakes carry their recipient's identity check with them — a passcode sent
    /// "to the primary email address of the invited account" that the answer presents —
    /// and the `VERIFICATION_METHOD` entry of the handshake's `Resources` is what tells a
    /// client which kind this is. Everything that passcode decides lives in
    /// [`super::one_time_passcodes`].
    pub verification: Option<OneTimePasscodeRecord>,
}

/// How answering an invitation is refused, as
/// [`ComAmazonawsOrganizationsAwsorganizationsv20161128State::accept_invitation`] decides
/// it: the modelled exception, ready to be lifted into the calling operation's own error
/// enum — `AcceptHandshake` declares every one of them.
#[derive(Debug, Clone)]
pub enum InvitationRefusal {
    /// No handshake of that id was sent to this account (HTTP 404).
    NotFound(HandshakeNotFoundException),
    /// A handshake this account is not the recipient of: it is awaiting another party's
    /// answer, and a handshake is answered by the party it was sent to (HTTP 403).
    NotTheRecipient(AccessDeniedException),
    /// The handshake has already been answered this way (HTTP 409).
    AlreadyInState(HandshakeAlreadyInStateException),
    /// The handshake is in a state this answer cannot be given in (HTTP 409).
    InvalidTransition(InvalidHandshakeTransitionException),
    /// The account is already a member of an organization, and an account belongs to at
    /// most one (HTTP 409).
    AlreadyInAnOrganization(HandshakeConstraintViolationException),
    /// The one-time passcode the answer presented — or did not present — does not verify
    /// the account the handshake was sent to (HTTP 409), carrying the
    /// `ConstraintViolationExceptionReason` that names which.
    PasscodeNotVerified(ConstraintViolationException),
}

impl InvitationRefusal {
    /// The refusal for an id that names no handshake sent to this account, carrying
    /// [`HANDSHAKE_NOT_FOUND_MESSAGE`].
    fn not_found() -> Self {
        Self::NotFound(HandshakeNotFoundException {
            message: Some(HANDSHAKE_NOT_FOUND_MESSAGE.to_string()),
        })
    }

    /// The refusal for a handshake of this organization that is awaiting ANOTHER party's
    /// answer, carrying [`ACCESS_DENIED_MESSAGE`].
    fn not_the_recipient() -> Self {
        Self::NotTheRecipient(AccessDeniedException {
            message: Some(ACCESS_DENIED_MESSAGE.to_string()),
        })
    }

    /// The refusal for a handshake already in the state this answer would move it to,
    /// carrying [`HANDSHAKE_ALREADY_IN_STATE_MESSAGE`].
    fn already_in_state() -> Self {
        Self::AlreadyInState(HandshakeAlreadyInStateException {
            message: Some(HANDSHAKE_ALREADY_IN_STATE_MESSAGE.to_string()),
        })
    }

    /// The refusal for a handshake that has been declined, canceled or has lapsed,
    /// carrying [`INVALID_HANDSHAKE_TRANSITION_MESSAGE`].
    fn invalid_transition() -> Self {
        Self::InvalidTransition(InvalidHandshakeTransitionException {
            message: Some(INVALID_HANDSHAKE_TRANSITION_MESSAGE.to_string()),
        })
    }

    /// The refusal for an account that already belongs to an organization, carrying the
    /// `HandshakeConstraintViolationExceptionReason` the model names for exactly this
    /// constraint.
    fn already_in_an_organization() -> Self {
        Self::AlreadyInAnOrganization(HandshakeConstraintViolationException {
            message: Some(ALREADY_IN_AN_ORGANIZATION_MESSAGE.to_string()),
            reason: Some(ALREADY_IN_AN_ORGANIZATION_REASON.to_string()),
        })
    }
}

impl ComAmazonawsOrganizationsAwsorganizationsv20161128State {
    /// The invitation `handshake_id` names, when it is one sent TO this account, or `None`
    /// otherwise — the existence decision behind `HandshakeNotFoundException`.
    pub fn caller_invitation(&self, handshake_id: &str) -> Option<&InvitationRecord> {
        let caller = ::engine::emulator_account_id();
        self.invitations.get(handshake_id).filter(|invitation| {
            invitation
                .handshake
                .invited_party()
                .is_some_and(|party| party.id == caller)
        })
    }

    /// Every invitation sent to this account, in handshake-id order: the stable sequence a
    /// listing of "the recent handshakes that you have received"
    /// (`ListHandshakesForAccount`) pages over.
    pub fn caller_invitations(&self) -> Vec<&InvitationRecord> {
        let caller = ::engine::emulator_account_id();
        self.invitations
            .values()
            .filter(|invitation| {
                invitation
                    .handshake
                    .invited_party()
                    .is_some_and(|party| party.id == caller)
            })
            .collect()
    }

    /// Whether a handshake of this organization — one it is a participant in through a
    /// record of its own — carries `handshake_id`.
    ///
    /// What tells a handshake this account may not answer from one that does not exist at
    /// all: a responsibility transfer's handshake is awaiting the OTHER organization's
    /// answer, so the account that SENT it is not the party that answers it.
    pub(super) fn holds_handshake_awaiting_another_party(&self, handshake_id: &str) -> bool {
        self.responsibility_transfers
            .values()
            .any(|transfer| transfer.handshake.id == handshake_id)
    }

    /// Record an invitation this account has RECEIVED to join an organization another
    /// account manages, and hand back the id of the handshake it travels as.
    ///
    /// The organization is minted the one way an organization this account does not manage
    /// is ([`Self::mint_organization_managed_by_another_account`]), and every member of the
    /// handshake follows from it and from the account the invitation was sent to, so
    /// nothing here is a literal: the parties are the inviting organization and this
    /// account, the resources are what the invited owner is told about the organization,
    /// and the handshake stands `REQUESTED` until this account answers it.
    pub fn receive_invitation_to_join(&mut self, feature_set: &str) -> String {
        self.receive_invitation(feature_set, SystemTime::now(), None)
    }

    /// Record an invitation this account has received whose handshake is verified by a
    /// ONE-TIME PASSCODE, as of the instant `received_at` it arrived, and hand back the id
    /// of the handshake it travels as.
    ///
    /// The other kind of invitation this control plane's environment presents: one whose
    /// recipient is checked by "the one-time passcode that we sent to the primary email
    /// address of the invited account" (`AcceptHandshakeRequest$OneTimePasscode`), so its
    /// handshake carries the `VERIFICATION_METHOD` entry that says so, its answer presents
    /// the passcode in force, and `ResendOneTimePasscode` sends a new one. The passcode is
    /// sent when the invitation arrives, which is what `received_at` dates: both the
    /// passcode's own validity and the wait before the next one are measured from it.
    pub fn receive_invitation_to_join_verified_by_passcode(
        &mut self,
        feature_set: &str,
        received_at: SystemTime,
    ) -> String {
        let passcode = self.mint_one_time_passcode();
        self.receive_invitation(
            feature_set,
            received_at,
            Some(OneTimePasscodeRecord::sent(passcode, received_at)),
        )
    }

    /// The one writer of a received invitation, whichever way its handshake is verified:
    /// the organization, the parties, the resources and the expiry all follow from
    /// `feature_set`, from the account the invitation was sent to and from `received_at`,
    /// and `verification` is the passcode the answer presents when there is one.
    fn receive_invitation(
        &mut self,
        feature_set: &str,
        received_at: SystemTime,
        verification: Option<OneTimePasscodeRecord>,
    ) -> String {
        let organization = self.mint_organization_managed_by_another_account(feature_set);
        let handshake_id = self.mint_handshake_id();
        let invited_account = ::engine::emulator_account_id().to_string();
        let requested = received_at;
        // `SystemTime + Duration` panics on overflow, so the instant is computed without
        // one: an unrepresentable expiry falls back to the request instant rather than
        // taking the process down.
        let expires = requested.checked_add(HANDSHAKE_LIFETIME).unwrap_or(requested);

        let mut handshake = HandshakeRecord {
            arn: organization_arn_of(
                &organization.master_account_id,
                &format!(
                    "handshake/{}/{HANDSHAKE_ACTION_SEGMENT_INVITE}/{handshake_id}",
                    organization.id
                ),
            ),
            id: handshake_id.clone(),
            state: HANDSHAKE_STATE_REQUESTED.to_string(),
            action: HANDSHAKE_ACTION_INVITE.to_string(),
            requested_timestamp: ::aws_smithy_types::DateTime::from(requested),
            expiration_timestamp: ::aws_smithy_types::DateTime::from(expires),
            parties: vec![
                HandshakePartyRecord {
                    id: organization.id.clone(),
                    party_type: HANDSHAKE_PARTY_TYPE_ORGANIZATION.to_string(),
                },
                HandshakePartyRecord {
                    id: invited_account.clone(),
                    party_type: HANDSHAKE_PARTY_TYPE_ACCOUNT.to_string(),
                },
            ],
            resources: vec![
                HandshakeResourceRecord {
                    resource_type: HANDSHAKE_RESOURCE_ORGANIZATION.to_string(),
                    value: organization.id.clone(),
                },
                HandshakeResourceRecord {
                    resource_type: HANDSHAKE_RESOURCE_ORGANIZATION_FEATURE_SET.to_string(),
                    value: organization.feature_set.clone(),
                },
                HandshakeResourceRecord {
                    resource_type: HANDSHAKE_RESOURCE_MASTER_EMAIL.to_string(),
                    value: organization.master_account_email.clone(),
                },
                HandshakeResourceRecord {
                    resource_type: HANDSHAKE_RESOURCE_MASTER_NAME.to_string(),
                    value: MANAGEMENT_ACCOUNT_NAME.to_string(),
                },
                HandshakeResourceRecord {
                    resource_type: HANDSHAKE_RESOURCE_ACCOUNT.to_string(),
                    value: invited_account,
                },
            ],
        };
        // A handshake verified by a one-time passcode says so in its `Resources`, which is
        // what tells a client its answer has to present one; the entry follows the record
        // of that passcode rather than being written beside it.
        if verification.is_some() {
            handshake.resources.push(HandshakeResourceRecord {
                resource_type: HANDSHAKE_RESOURCE_VERIFICATION_METHOD.to_string(),
                value: VERIFICATION_METHOD_ONE_TIME_PASSCODE.to_string(),
            });
        }

        self.invitations.insert(
            handshake_id.clone(),
            InvitationRecord {
                handshake,
                organization,
                verification,
            },
        );
        handshake_id
    }

    /// Accept the invitation `handshake_id` names as of `now`: the handshake becomes
    /// `ACCEPTED` and this account becomes a MEMBER of the organization that invited it,
    /// whose management account is another account.
    ///
    /// The ONE writer of a joined membership, and the decision behind every refusal
    /// `AcceptHandshake` can answer an invitation with ([`InvitationRefusal`]), in this
    /// order:
    ///
    /// * a handshake no invitation to this account carries is not found — and one this
    ///   organization holds awaiting another party's answer is refused for the PARTY, since
    ///   a handshake is answered by the party it was sent to;
    /// * an invitation already accepted is already in the state this answer would move it
    ///   to, which is `HandshakeAlreadyInStateException` itself ("you can't accept a
    ///   handshake that was already accepted");
    /// * one that has lapsed, been declined or been canceled cannot be accepted at all;
    /// * one whose handshake is verified by a one-time passcode is answered only by the
    ///   passcode in force, and one that is not is answered only WITHOUT a passcode
    ///   ([`InvitationRecord::verify_one_time_passcode`]) — the identity check is what the
    ///   answer has to pass before anything about the answering account is looked at;
    /// * and an account that already belongs to an organization cannot join a second, which
    ///   is what the `ALREADY_IN_AN_ORGANIZATION` reason states.
    ///
    /// Nothing is written on any of those answers but the wrong-passcode count a presented
    /// passcode that does not match adds to, and nothing UNDER the organization is
    /// written on the served one: an account that is not an organization's management
    /// account can read neither its roots, nor its OUs, nor its account roster, so there is
    /// no such state for this account to hold.
    pub fn accept_invitation(
        &mut self,
        handshake_id: &str,
        one_time_passcode: Option<&str>,
        now: SystemTime,
    ) -> Result<HandshakeRecord, InvitationRefusal> {
        // Whether this account already belongs to an organization is one question with one
        // answer, decided in the one place that decides it, before the invitation record is
        // reached.
        let already_in_an_organization = self.caller_organization().is_some();
        let sent_to_another_party = self.holds_handshake_awaiting_another_party(handshake_id);
        let caller = ::engine::emulator_account_id().to_string();

        let invitation = self
            .invitations
            .get_mut(handshake_id)
            .filter(|invitation| {
                invitation
                    .handshake
                    .invited_party()
                    .is_some_and(|party| party.id == caller)
            })
            .ok_or_else(|| {
                if sent_to_another_party {
                    InvitationRefusal::not_the_recipient()
                } else {
                    InvitationRefusal::not_found()
                }
            })?;

        match invitation.handshake.state_at(now) {
            HANDSHAKE_STATE_REQUESTED => {}
            HANDSHAKE_STATE_ACCEPTED => return Err(InvitationRefusal::already_in_state()),
            _ => return Err(InvitationRefusal::invalid_transition()),
        }
        invitation
            .verify_one_time_passcode(one_time_passcode, now)
            .map_err(InvitationRefusal::PasscodeNotVerified)?;
        if already_in_an_organization {
            return Err(InvitationRefusal::already_in_an_organization());
        }

        invitation.handshake.state = HANDSHAKE_STATE_ACCEPTED.to_string();
        let handshake = invitation.handshake.clone();
        let organization = invitation.organization.clone();
        self.member_organization = Some(organization);
        Ok(handshake)
    }
}

/// The `ActionType` of a handshake that invites an account to join an organization:
/// "`INVITE`: Handshake sent to a standalone account requesting that it join the sender's
/// organization" (`Handshake$Action`).
pub const HANDSHAKE_ACTION_INVITE: &str = "INVITE";

/// The action segment of such a handshake's ARN: `HandshakeArn`'s pattern spells that
/// segment `[a-z_]{1,32}`, so it is the action in lowercase.
pub const HANDSHAKE_ACTION_SEGMENT_INVITE: &str = "invite";

/// The `HandshakeState` of a handshake "accepted by the recipient".
pub const HANDSHAKE_STATE_ACCEPTED: &str = "ACCEPTED";

/// The `HandshakeState` of a handshake that "has expired": one still awaiting an answer
/// past its `ExpirationTimestamp`.
pub const HANDSHAKE_STATE_EXPIRED: &str = "EXPIRED";

/// The `HandshakeResourceType` carrying the account the invitation was sent to.
pub const HANDSHAKE_RESOURCE_ACCOUNT: &str = "ACCOUNT";

/// The `HandshakeResourceType` carrying the inviting organization's feature set.
pub const HANDSHAKE_RESOURCE_ORGANIZATION_FEATURE_SET: &str = "ORGANIZATION_FEATURE_SET";

/// The `HandshakeResourceType` carrying the email address of the inviting organization's
/// management account.
pub const HANDSHAKE_RESOURCE_MASTER_EMAIL: &str = "MASTER_EMAIL";

/// The `HandshakeResourceType` carrying the name of the inviting organization's management
/// account.
pub const HANDSHAKE_RESOURCE_MASTER_NAME: &str = "MASTER_NAME";

/// The `HandshakeResourceType` carrying the parent of a handshake that is a child of
/// another one ("Only used for handshake types that are a child of another type",
/// `HandshakeFilter$ParentHandshakeId`), which is what a listing filtered by parent selects
/// on.
pub const HANDSHAKE_RESOURCE_PARENT_HANDSHAKE: &str = "PARENT_HANDSHAKE";

/// The `HandshakeNotFoundException` message for an id that names no handshake this account
/// received: the sentence the error itself states, word for word
/// (`smithy_query(query="doc",shape="HandshakeNotFoundException")`).
pub const HANDSHAKE_NOT_FOUND_MESSAGE: &str =
    "We can't find a handshake with the HandshakeId that you specified.";

/// The `HandshakeAlreadyInStateException` message for an answer a handshake has already
/// been given: the sentence that error itself states, word for word.
pub const HANDSHAKE_ALREADY_IN_STATE_MESSAGE: &str =
    "The specified handshake is already in the requested state.";

/// The `InvalidHandshakeTransitionException` message for an answer a handshake cannot be
/// given in the state it stands in: the sentence that error itself states, word for word.
pub const INVALID_HANDSHAKE_TRANSITION_MESSAGE: &str =
    "You can't perform the operation on the handshake in its current state.";

/// The `HandshakeConstraintViolationExceptionReason` for an invited account that already
/// belongs to an organization.
pub const ALREADY_IN_AN_ORGANIZATION_REASON: &str = "ALREADY_IN_AN_ORGANIZATION";

/// The message that goes with [`ALREADY_IN_AN_ORGANIZATION_REASON`]: the sentence
/// `HandshakeConstraintViolationException` states for that reason, word for word.
pub const ALREADY_IN_AN_ORGANIZATION_MESSAGE: &str =
    "The handshake request is invalid because the invited account is already a member of an organization.";

/// The `InvalidInputExceptionReason` for a handshake filter carrying more than one
/// selector.
pub const MAX_FILTER_LIMIT_EXCEEDED_REASON: &str = "MAX_LIMIT_EXCEEDED_FILTER";

/// The message that goes with [`MAX_FILTER_LIMIT_EXCEEDED_REASON`]: the sentence
/// `InvalidInputException` states for that reason, word for word.
pub const MAX_FILTER_LIMIT_EXCEEDED_MESSAGE: &str =
    "You can specify only one filter parameter for the operation.";
