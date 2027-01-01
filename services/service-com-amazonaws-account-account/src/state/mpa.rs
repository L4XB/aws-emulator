// SPDX-License-Identifier: CC0-1.0

//! The multi-party approval slice of this service's state.
//!
//! `PutMpaConfiguration` and `DeleteMpaConfiguration` do not change an account's
//! configuration themselves: each starts one approval session per team that has
//! to decide and records the resulting REQUEST
//! ([`MpaConfigurationRequest`]), which `GetMpaConfiguration` reports beside the
//! configuration in effect. The change takes effect only once every session it
//! started is approved, which is a transition the CLOCK owes the request
//! ([`MPA_APPROVAL_DECISION`]) rather than one the next caller performs:
//! [`MpaConfiguration::settled`] is the one place that decides what the
//! configuration and the request look like as of an instant, so a reader answers
//! the settled values without writing and a writer materialises exactly what a
//! reader could already see ([`MpaConfiguration::settle`]).
//!
//! The configuration also PROTECTS the organization's primary email updates: the
//! model's `AccountId` documentation on `GetPrimaryEmail`,
//! `StartPrimaryEmailUpdate` and `AcceptPrimaryEmailUpdate` states that omitting
//! the member — the call on the caller's own account — "is supported when the
//! caller is the management account of an organization that has multi-party
//! approval enabled", which is the one question
//! [`ComAmazonawsAccountAccountState::protected_target_account_id`] answers, and
//! `AcceptPrimaryEmailUpdate` documents that accepting an update on a protected
//! account starts an approval session of its own
//! ([`PrimaryEmailApprovalSession`]) and reports `PENDING_APPROVAL` until that
//! session is approved.

use std::time::{Duration, SystemTime};

use super::{default_account_id, random_chars, Account, ComAmazonawsAccountAccountState};
use crate::ops::types::{
    AccessDeniedException, ConfigurationRequestDetails, ConflictException, PrimaryEmailMpaStatus,
    ValidationException, ValidationExceptionField,
};

/// The service an approval team and an approval session are resources of, as
/// their ARNs name it: `MpaApprovalTeamArn` and `MpaSessionArn` are both
/// modelled `^arn:aws(-[^:]+)?:mpa:…$`
/// (`smithy_query(query="shape", shape="MpaSessionArn")`).
const MPA_ARN_SERVICE: &str = "mpa";

/// The resource prefix of an approval team's ARN, from that same `@pattern`:
/// `approval-team/<name>`.
const APPROVAL_TEAM_RESOURCE: &str = "approval-team/";

/// The resource prefix of an approval session's ARN, from `MpaSessionArn`'s
/// `@pattern`: `session/<team name>/<session id>`.
const SESSION_RESOURCE: &str = "session/";

/// How many characters the session id of a minted `MpaSessionArn` carries. The
/// pattern admits `[a-zA-Z0-9_-]+` of any length; sixteen alphanumerics is far
/// more than enough for two sessions never to collide, and leaves the whole ARN
/// inside the modelled `@length(min: 20, max: 2048)`.
const SESSION_ID_LENGTH: usize = 16;

/// The `RequestStatus` a configuration request carries while its approval
/// sessions have not all decided: `PENDING`, one of that enum's four values
/// (`REQUEST_STATUS_VALUES` in `ops::types`).
pub const PENDING_REQUEST_STATUS: &str = "PENDING";

/// The TERMINAL `RequestStatus` of a configuration request every session
/// approved: `APPROVED`, the status a request carries once the change it asked
/// for has taken effect.
pub const APPROVED_REQUEST_STATUS: &str = "APPROVED";

/// The `Operation` a configuration request records when `PutMpaConfiguration`
/// started it (`OPERATION_VALUES` in `ops::types`).
pub const PUT_MPA_CONFIGURATION_OPERATION: &str = "PutMpaConfiguration";

/// The `Operation` a configuration request records when
/// `DeleteMpaConfiguration` started it.
pub const DELETE_MPA_CONFIGURATION_OPERATION: &str = "DeleteMpaConfiguration";

/// The `PrimaryEmailMpaSessionStatus` an approval session carries while the team
/// has not decided: `PENDING_APPROVAL`, one of that enum's four values
/// (`PRIMARY_EMAIL_MPA_SESSION_STATUS_VALUES` in `ops::types`).
pub const PENDING_APPROVAL_SESSION_STATUS: &str = "PENDING_APPROVAL";

/// The TERMINAL `PrimaryEmailMpaSessionStatus` of an approved session:
/// `APPROVED`, the status a session carries once the team approved it and the
/// change it gated may take effect.
pub const APPROVED_SESSION_STATUS: &str = "APPROVED";

/// The `PrimaryEmailUpdateStatus` an update carries while the approval session
/// `AcceptPrimaryEmailUpdate` started for it has not been approved:
/// `PENDING_APPROVAL`, one of that enum's five values
/// (`PRIMARY_EMAIL_UPDATE_STATUS_VALUES` in `ops::types`).
///
/// NOT terminal: the clock owes the session its decision
/// ([`MPA_APPROVAL_DECISION`]), and the address change follows that decision.
pub const PENDING_APPROVAL_PRIMARY_EMAIL_UPDATE_STATUS: &str = "PENDING_APPROVAL";

/// How long this emulator takes to carry an approval session from
/// `PENDING_APPROVAL` to `APPROVED`.
///
/// A session's decision is a human one and AWS publishes no duration for it (it
/// publishes only how long a session may stay open), so this span is the
/// emulator's OWN choice, the same one this crate gives its other clock-owed
/// transitions. It is deliberately non-zero: a caller that reads straight after
/// starting a session still observes the pending state, and the state errors
/// that go with it, exactly as it would against AWS.
pub const MPA_APPROVAL_DECISION: Duration = Duration::from_millis(500);

/// The Smithy member a `PutMpaConfiguration` takes its approval team in, which a
/// refusal about that team names in its `fieldList`.
pub const MPA_APPROVAL_TEAM_ARN_MEMBER: &str = "MpaApprovalTeamArn";

/// The multi-party approval team associated with an account, with the version of
/// protected actions in effect for it — what `GetMpaConfiguration` reports as
/// `MpaApprovalTeamArn` and `ProtectedActionsVersion`.
///
/// The Region and the team name are read off the ARN ONCE, when the team is
/// admitted ([`MpaTeam::from_arn`]), because every approval session this
/// emulator mints for the team is a resource of that same Region and names that
/// same team ([`MpaTeam::new_session_arn`]) — so no later mint has to parse an
/// ARN again, and none can fail to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MpaTeam {
    /// The team's ARN, exactly as the request that asked for it spelled it.
    pub team_arn: String,
    /// The Region segment of that ARN.
    pub region: String,
    /// The team name, the resource segment of that ARN after
    /// `approval-team/`.
    pub team_name: String,
    /// One of `ProtectedActionsVersion`'s values
    /// (`PROTECTED_ACTIONS_VERSION_VALUES` in `ops::types`).
    pub protected_actions_version: String,
}

impl MpaTeam {
    /// The team `team_arn` names, at `protected_actions_version`, or `None` for
    /// a value that is not an approval team ARN at all.
    ///
    /// `MpaApprovalTeamArn`'s `@pattern` is enforced at the request boundary, so
    /// a value reaching here through a request already satisfies it; this says
    /// what the ARN MEANS, which is the Region and the team the sessions of that
    /// team belong to.
    pub fn from_arn(team_arn: &str, protected_actions_version: &str) -> Option<Self> {
        let (region, team_name) = approval_team_arn_parts(team_arn)?;
        Some(Self {
            region: region.to_string(),
            team_name: team_name.to_string(),
            team_arn: team_arn.to_string(),
            protected_actions_version: protected_actions_version.to_string(),
        })
    }

    /// A fresh approval session ARN for this team: a `session/<team>/<id>`
    /// resource of the team's own Region, with a minted id so two sessions never
    /// collide.
    pub fn new_session_arn(&self) -> String {
        ::engine::emulator_arn(
            MPA_ARN_SERVICE,
            &self.region,
            &format!(
                "{SESSION_RESOURCE}{}/{}",
                self.team_name,
                random_chars(SESSION_ID_LENGTH, char::is_ascii_alphanumeric)
            ),
        )
    }
}

/// The Region and the team name an approval team ARN carries, or `None` for a
/// string that is not one: `arn:<partition>:mpa:<region>:<account>:approval-team/<name>`.
fn approval_team_arn_parts(team_arn: &str) -> Option<(&str, &str)> {
    let segments: Vec<&str> = team_arn.splitn(6, ':').collect();
    let [prefix, _partition, service, region, _account, resource] = segments[..] else {
        return None;
    };
    if prefix != "arn" || service != MPA_ARN_SERVICE {
        return None;
    }
    let team_name = resource.strip_prefix(APPROVAL_TEAM_RESOURCE)?;
    (!region.is_empty() && !team_name.is_empty()).then_some((region, team_name))
}

/// One request to change an account's multi-party approval configuration, as
/// `PutMpaConfiguration` or `DeleteMpaConfiguration` recorded it and
/// `GetMpaConfiguration` reports it.
#[derive(Debug, Clone)]
pub struct MpaConfigurationRequest {
    /// Which operation started the request: one of `Operation`'s two values
    /// ([`PUT_MPA_CONFIGURATION_OPERATION`],
    /// [`DELETE_MPA_CONFIGURATION_OPERATION`]).
    pub operation: String,
    /// The `ClientToken` the request carried, held so a retry of the SAME
    /// request replays this record instead of starting further sessions, and so
    /// a different request reusing the token is refused
    /// ([`MpaConfigurationRequest::replays`]).
    pub client_token: Option<String>,
    /// The team the request asks to associate, for a `PutMpaConfiguration`, and
    /// `None` for a `DeleteMpaConfiguration`, which asks for no team — which is
    /// exactly the configuration each leaves behind once it is approved.
    pub requested_team: Option<MpaTeam>,
    /// The `RequesterComment` the request carried, and `None` when the caller
    /// supplied none.
    ///
    /// Held for one reason only: it is one of the request's PARAMETERS, so a
    /// retry that changes it is a different request and not a replay
    /// ([`MpaConfigurationRequest::replays`]), and nothing can tell the two
    /// apart unless the record keeps what was asked for. It is `@sensitive` and
    /// never leaves the store — no response and no log carries it, and the
    /// report `GetMpaConfiguration` answers models no member for it.
    pub requester_comment: Option<String>,
    /// The approval session started for the team that was associated when the
    /// request started, absent when there was none (a put that ENABLES
    /// multi-party approval).
    pub current_team_session_arn: Option<String>,
    /// The approval session started for the requested team, absent for a
    /// `DeleteMpaConfiguration`.
    pub new_team_session_arn: Option<String>,
    /// One of `RequestStatus`'s values; see [`PENDING_REQUEST_STATUS`].
    pub status: String,
    /// When the request started — what `GetMpaConfiguration` reports as
    /// `StartedAt`.
    pub started_at: SystemTime,
    /// When the request ended, and `None` while it is pending — what
    /// `GetMpaConfiguration` reports as `CompletedAt`.
    pub completed_at: Option<SystemTime>,
    /// The instant every session of this request is DUE its decision, and `None`
    /// once that decision has been materialised. Held so the decision is owed by
    /// the CLOCK rather than by whoever happens to call next; the sessions are
    /// independent and start together, so one span covers both.
    pub decides_at: Option<SystemTime>,
}

impl MpaConfigurationRequest {
    /// The request `PutMpaConfiguration` records at `now`: an approval session
    /// for the requested team, plus one for the team currently associated when
    /// there is one, because changing a team needs both teams' approval while
    /// enabling multi-party approval needs only the new team's.
    pub fn put(
        requested_team: MpaTeam,
        current_team: Option<&MpaTeam>,
        client_token: Option<String>,
        requester_comment: Option<String>,
        now: SystemTime,
    ) -> Self {
        Self {
            operation: PUT_MPA_CONFIGURATION_OPERATION.to_string(),
            client_token,
            new_team_session_arn: Some(requested_team.new_session_arn()),
            current_team_session_arn: current_team.map(MpaTeam::new_session_arn),
            requested_team: Some(requested_team),
            requester_comment,
            status: PENDING_REQUEST_STATUS.to_string(),
            started_at: now,
            completed_at: None,
            decides_at: Some(now + MPA_APPROVAL_DECISION),
        }
    }

    /// The request `DeleteMpaConfiguration` records at `now`: one approval
    /// session, for the team currently associated, and no requested team — so
    /// the configuration it leaves behind once approved carries no team at all.
    pub fn delete(
        current_team: &MpaTeam,
        client_token: Option<String>,
        requester_comment: Option<String>,
        now: SystemTime,
    ) -> Self {
        Self {
            operation: DELETE_MPA_CONFIGURATION_OPERATION.to_string(),
            client_token,
            new_team_session_arn: None,
            current_team_session_arn: Some(current_team.new_session_arn()),
            requested_team: None,
            requester_comment,
            status: PENDING_REQUEST_STATUS.to_string(),
            started_at: now,
            completed_at: None,
            decides_at: Some(now + MPA_APPROVAL_DECISION),
        }
    }

    /// Whether this request is still waiting for its approvals.
    pub fn is_pending(&self) -> bool {
        self.status == PENDING_REQUEST_STATUS
    }

    /// The instant this request's decision came DUE, once it is owed as of
    /// `now`, and `None` while nothing is owed. The ONE statement of that rule:
    /// [`MpaConfiguration::settled`] and every reader decide through it.
    fn due_decision(&self, now: SystemTime) -> Option<SystemTime> {
        self.decides_at.filter(|due| now >= *due)
    }

    /// Whether a request for `operation` carrying `client_token`, asking for
    /// `requested_team` and explained by `requester_comment` is the SAME request
    /// as this one — a retry, which replays this record rather than starting
    /// further approval sessions.
    ///
    /// EVERY parameter the request carries beside the token takes part: a retry
    /// is "the same client token and the same parameters", so a call that
    /// differs in any one of them — the operation, the team it asks for, or the
    /// comment the approvers are shown — is a different request reusing the
    /// token, which both operations document as a `ConflictException`.
    ///
    /// A token is only ever compared when the caller supplied one: with no
    /// `ClientToken` there is nothing to recognise a retry by, so every such
    /// call is a new request.
    pub fn replays(
        &self,
        operation: &str,
        client_token: &str,
        requested_team: Option<&MpaTeam>,
        requester_comment: Option<&str>,
    ) -> bool {
        self.client_token.as_deref() == Some(client_token)
            && self.operation == operation
            && self.requested_team.as_ref() == requested_team
            && self.requester_comment.as_deref() == requester_comment
    }

    /// Whether this request was made with `client_token`, whatever else it
    /// asked for — what tells a retry from a DIFFERENT request reusing one
    /// token, which this service refuses.
    pub fn carries_token(&self, client_token: &str) -> bool {
        self.client_token.as_deref() == Some(client_token)
    }

    /// This request as `GetMpaConfiguration` reports it.
    pub fn to_details(&self) -> ConfigurationRequestDetails {
        ConfigurationRequestDetails {
            current_team_session_arn: self.current_team_session_arn.clone(),
            new_team_session_arn: self.new_team_session_arn.clone(),
            operation: Some(self.operation.clone()),
            status: Some(self.status.clone()),
            requested_team_arn: self
                .requested_team
                .as_ref()
                .map(|team| team.team_arn.clone()),
            requested_protected_actions_version: self
                .requested_team
                .as_ref()
                .map(|team| team.protected_actions_version.clone()),
            started_at: Some(::aws_smithy_types::DateTime::from(self.started_at)),
            completed_at: self.completed_at.map(::aws_smithy_types::DateTime::from),
        }
    }
}

/// The multi-party approval configuration of one account: the team in effect,
/// and the pending configuration request — else the most recent completed one —
/// that `GetMpaConfiguration` reports beside it.
///
/// An account comes up with neither: multi-party approval is enabled by a
/// `PutMpaConfiguration` that was approved, never by this emulator inventing a
/// team for an account whose id it was merely handed.
#[derive(Debug, Clone, Default)]
pub struct MpaConfiguration {
    /// The team associated with the account, and `None` while multi-party
    /// approval isn't enabled — which is what makes `MpaApprovalTeamArn` and
    /// `ProtectedActionsVersion` absent from a report rather than invented.
    pub team: Option<MpaTeam>,
    /// The MOST RECENT configuration request, pending or completed, and `None`
    /// while the account has never made one.
    pub request: Option<MpaConfigurationRequest>,
}

impl MpaConfiguration {
    /// This configuration as of `now`: a request whose decision the clock
    /// already owes IS approved from that instant on, and the configuration it
    /// asked for is the one in effect from then — the requested team for a put,
    /// and no team at all for a delete.
    ///
    /// A pure function of the record and the clock, so a REPORTING operation
    /// answers the settled configuration without writing anything, exactly as
    /// the primary-email and Region-opt slices do.
    pub fn settled(&self, now: SystemTime) -> Self {
        let mut settled = self.clone();
        let Some(request) = settled.request.as_mut() else {
            return settled;
        };
        let Some(due) = request.due_decision(now) else {
            return settled;
        };
        request.status = APPROVED_REQUEST_STATUS.to_string();
        request.completed_at = Some(due);
        request.decides_at = None;
        settled.team = request.requested_team.clone();
        settled
    }

    /// Materialise the decision the clock already owes, so the record a mutating
    /// operation writes over is the settled one.
    ///
    /// Owed by the CLOCK, so this changes nothing a reader could not already see
    /// ([`settled`](Self::settled) answers the same values from the same
    /// instant without writing), and it is idempotent.
    pub fn settle(&mut self, now: SystemTime) {
        *self = self.settled(now);
    }

    /// The request this account is waiting on, as of `now`: `None` when the most
    /// recent request has already decided, or when there has never been one.
    pub fn pending_request(&self, now: SystemTime) -> Option<&MpaConfigurationRequest> {
        self.request
            .as_ref()
            .filter(|request| request.is_pending() && request.due_decision(now).is_none())
    }

    /// Whether a configuration request for `operation`, carrying `client_token`,
    /// asking for `requested_team` and explained by `requester_comment`, may be
    /// recorded on this configuration as of `now`.
    ///
    /// Idempotency is decided FIRST, so a retry of the very request that put the
    /// account in its current state replays that record instead of conflicting
    /// with itself — "if you retry a request with the same client token and the
    /// same parameters, the operation returns the result of the original request
    /// without an error and doesn't start new approval sessions. If you use the
    /// same client token with different parameters, the operation returns a
    /// ConflictException." Only then does the account's own state decide: "the
    /// account can have only one pending configuration request at a time", which
    /// this service's `ConflictException` documents by example.
    ///
    /// The ONE statement of that rule: `PutMpaConfiguration` and
    /// `DeleteMpaConfiguration` both decide admission through it, each keeping
    /// only the shaping of its own replayed answer and the mapping into its own
    /// operation's error enum — so the order of the two refusals, and the payload
    /// each carries, change here alone and cannot drift between the two
    /// operations.
    pub fn admit_request(
        &self,
        operation: &str,
        requested_team: Option<&MpaTeam>,
        client_token: Option<&str>,
        requester_comment: Option<&str>,
        now: SystemTime,
    ) -> Result<MpaRequestAdmission<'_>, ConflictException> {
        if let (Some(token), Some(request)) = (client_token, self.request.as_ref()) {
            if request.replays(operation, token, requested_team, requester_comment) {
                return Ok(MpaRequestAdmission::Replay(request));
            }
            if request.carries_token(token) {
                return Err(client_token_reused());
            }
        }
        if let Some(pending) = self.pending_request(now) {
            return Err(configuration_request_pending(&pending.operation));
        }
        Ok(MpaRequestAdmission::Record)
    }
}

/// What [`MpaConfiguration::admit_request`] answers a configuration operation
/// whose request the account's state does not refuse.
#[derive(Debug)]
pub enum MpaRequestAdmission<'a> {
    /// The call is a RETRY of the request already recorded: the operation
    /// answers that record — shaped into its own output — and starts no further
    /// approval session.
    Replay(&'a MpaConfigurationRequest),
    /// Nothing is in the way: the operation may start its sessions and record
    /// the request it asks for.
    Record,
}

/// The approval session `AcceptPrimaryEmailUpdate` starts when the account is
/// protected by multi-party approval — what `GetPrimaryEmailUpdateStatus`
/// reports as `MpaStatus` and the acceptance answers as `MpaSessionArn`.
#[derive(Debug, Clone)]
pub struct PrimaryEmailApprovalSession {
    /// The session's ARN, minted for the team protecting the organization.
    pub session_arn: String,
    /// The `RequesterComment` the acceptance that started this session carried,
    /// and `None` when the caller supplied none.
    ///
    /// Held because the comment belongs to the approval request this session IS:
    /// the member's own documentation states that accepting an update on a
    /// protected account starts an approval session "and the approvers see this
    /// comment with the approval request", so the session the acceptance
    /// records is where it is kept, exactly as a configuration request keeps the
    /// comment its own sessions were started with
    /// ([`MpaConfigurationRequest::requester_comment`]). It is `@sensitive` and
    /// never leaves the store — no response and no log carries it, and neither
    /// the acceptance's output nor the status read models a member for it.
    pub requester_comment: Option<String>,
    /// One of `PrimaryEmailMpaSessionStatus`'s values; see
    /// [`PENDING_APPROVAL_SESSION_STATUS`].
    pub status: String,
    /// The instant this session's decision is DUE, and `None` once it has been
    /// materialised — the same clock-owed transition a configuration request
    /// carries.
    pub approves_at: Option<SystemTime>,
}

impl PrimaryEmailApprovalSession {
    /// The session started at `now` for `session_arn`, explained to its
    /// approvers by `requester_comment`: pending, with its decision due
    /// [`MPA_APPROVAL_DECISION`] later.
    pub fn started(
        session_arn: String,
        requester_comment: Option<String>,
        now: SystemTime,
    ) -> Self {
        Self {
            session_arn,
            requester_comment,
            status: PENDING_APPROVAL_SESSION_STATUS.to_string(),
            approves_at: Some(now + MPA_APPROVAL_DECISION),
        }
    }

    /// The instant this session's approval came DUE, once it is owed as of
    /// `now`, and `None` while nothing is owed.
    pub fn due_approval(&self, now: SystemTime) -> Option<SystemTime> {
        self.approves_at.filter(|due| now >= *due)
    }

    /// This session's status as of `now`: a session whose decision the clock
    /// already owes IS approved from that instant on.
    pub fn settled_status(&self, now: SystemTime) -> &str {
        if self.due_approval(now).is_some() {
            APPROVED_SESSION_STATUS
        } else {
            &self.status
        }
    }

    /// Materialise the approval the clock already owes, and answer the instant
    /// it came due so the change it gated is dated from there.
    pub fn settle(&mut self, now: SystemTime) -> Option<SystemTime> {
        let due = self.due_approval(now)?;
        self.status = APPROVED_SESSION_STATUS.to_string();
        self.approves_at = None;
        Some(due)
    }

    /// This session as `GetPrimaryEmailUpdateStatus` reports it.
    pub fn to_mpa_status(&self, now: SystemTime) -> PrimaryEmailMpaStatus {
        PrimaryEmailMpaStatus {
            session_arn: Some(self.session_arn.clone()),
            status: Some(self.settled_status(now).to_string()),
        }
    }
}

impl Account {
    /// Materialise the multi-party approval decision the clock already owes this
    /// account's configuration request — see [`MpaConfiguration::settle`].
    pub fn settle_mpa_configuration(&mut self, now: SystemTime) {
        self.mpa.settle(now);
    }
}

impl ComAmazonawsAccountAccountState {
    /// The caller's OWN account — the management account every multi-party
    /// approval operation acts on, since those operations take no account-id
    /// member at all. Always present: the store comes up holding this record.
    pub fn own_account(&self) -> Option<&Account> {
        self.account(default_account_id())
    }

    /// The same record, for a MUTATING multi-party approval operation. `None`
    /// only when the store holds no record for the caller's own account, which
    /// it always does ([`ComAmazonawsAccountAccountState::default`]).
    pub fn own_account_mut(&mut self, now: SystemTime) -> Option<&mut Account> {
        self.account_mut(default_account_id(), now)
    }

    /// Materialise every multi-party approval decision the clock already owes,
    /// across every account.
    pub fn settle_mpa_configurations(&mut self, now: SystemTime) {
        for account in self.accounts.values_mut() {
            account.settle_mpa_configuration(now);
        }
    }

    /// The approval team protecting this organization's accounts as of `now`:
    /// the team the MANAGEMENT account's configuration carries, settled from the
    /// clock, and `None` while multi-party approval isn't enabled.
    ///
    /// The protection is the organization's, not one member account's: the
    /// configuration lives on the management account, which is the only account
    /// `PutMpaConfiguration` can be called from, and the protected actions it
    /// applies are the ones taken on the organization's accounts.
    pub fn settled_approval_team(&self, now: SystemTime) -> Option<MpaTeam> {
        self.own_account()
            .and_then(|account| account.mpa.settled(now).team)
    }

    /// The account id a primary-email operation acts on, for the operations
    /// whose `AccountId` documentation makes the standalone call conditional:
    /// the member names a member account, or it is absent and the call applies
    /// to the calling account — which is "supported when the caller is the
    /// management account of an organization that has multi-party approval
    /// enabled", and refused ([`standalone_requires_multi_party_approval`])
    /// while it is not.
    ///
    /// The named-account half is the one resolution every operation taking an
    /// account id goes through ([`super::target_account_id`]), so naming the
    /// caller's own account is still the refusal that member's own
    /// documentation states.
    pub fn protected_target_account_id(
        &self,
        requested: Option<&str>,
        now: SystemTime,
    ) -> Result<String, AccessDeniedException> {
        match requested {
            Some(_) => super::target_account_id(requested),
            None if self.settled_approval_team(now).is_some() => {
                Ok(default_account_id().to_string())
            }
            None => Err(standalone_requires_multi_party_approval()),
        }
    }
}

/// The `AccessDeniedException` payload for a primary-email call that leaves
/// `AccountId` out while the calling account has no multi-party approval team.
///
/// The member's own documentation admits the standalone call only for "the
/// management account of an organization that has multi-party approval
/// enabled", so the call is refused with the modelled authorization failure
/// rather than served on an account the caller may not change that way. The
/// sentence names no account id, as the other account-target refusals of this
/// service do not.
pub fn standalone_requires_multi_party_approval() -> AccessDeniedException {
    AccessDeniedException {
        message: "The operation failed because the calling identity doesn't have the minimum \
                  required permissions: omitting AccountId is supported only for the management \
                  account of an organization that has multi-party approval enabled"
            .to_string(),
        error_type: None,
    }
}

/// The `ConflictException` payload for a configuration change asked for while
/// the account already has one pending.
///
/// The rule is the operations' own documentation — "the account can have only
/// one pending configuration request at a time" — and this service's
/// `ConflictException` documents the case by example: "You call
/// PutMpaConfiguration or DeleteMpaConfiguration while the account has a pending
/// multi-party approval configuration request."
pub fn configuration_request_pending(operation: &str) -> ConflictException {
    ConflictException {
        message: format!(
            "The account already has a pending multi-party approval configuration request \
             started by {operation}; wait for it to complete before making another request"
        ),
        error_type: None,
    }
}

/// The `ConflictException` payload for a `ClientToken` reused with different
/// parameters, which both configuration operations document: "If you use the
/// same client token with different parameters, the operation returns a
/// ConflictException."
///
/// The token is not echoed: it is the caller's own idempotency key and naming it
/// adds nothing to the rule the sentence states.
pub fn client_token_reused() -> ConflictException {
    ConflictException {
        message: "The request uses a ClientToken that was already used with different parameters"
            .to_string(),
        error_type: None,
    }
}

/// The `ConflictException` payload for a `DeleteMpaConfiguration` on an account
/// that has no approval team: there is no configuration to remove, so "the
/// request could not be processed because of a conflict in the current status of
/// the resource" — the same shape of refusal a Region opt still in flight or an
/// already-accepted email update earns.
pub fn multi_party_approval_not_enabled() -> ConflictException {
    ConflictException {
        message: "Multi-party approval isn't enabled for the account, so there is no approval \
                  team to remove"
            .to_string(),
        error_type: None,
    }
}

/// The multi-party approval rules, driven end to end over HTTP.
#[cfg(test)]
mod tests;

/// The `ValidationException` payload for an `MpaApprovalTeamArn` this service
/// cannot read as an approval team ARN.
///
/// The member's `@pattern` is enforced at the request boundary, so this states
/// the same requirement the boundary states for a value that somehow reached the
/// handler without satisfying it: it names the member in `fieldList` like every
/// other refusal this service decides about one member, and echoes nothing,
/// because the value is the caller's own and the rule is the pattern.
pub fn not_an_approval_team_arn() -> ValidationException {
    const RULE: &str =
        "MpaApprovalTeamArn must be the Amazon Resource Name (ARN) of a multi-party approval \
         team";
    ValidationException {
        message: RULE.to_string(),
        reason: Some(super::FIELD_VALIDATION_FAILED.to_string()),
        field_list: Some(vec![ValidationExceptionField {
            name: MPA_APPROVAL_TEAM_ARN_MEMBER.to_string(),
            message: RULE.to_string(),
        }]),
    }
}

/// The `ValidationException` payload for a `PutMpaConfiguration` naming the team
/// that is already associated with the account.
///
/// The rule is the member's own documentation: the team "must be different from
/// the team that is currently associated with the account". `reason` is
/// `fieldValidationFailed` and `fieldList` names the member, like every other
/// refusal this service decides about one member; the ARN is not echoed, so the
/// sentence states the rule rather than one request's value.
pub fn team_already_associated() -> ValidationException {
    const RULE: &str = "MpaApprovalTeamArn must be different from the approval team currently \
                        associated with the account";
    ValidationException {
        message: RULE.to_string(),
        reason: Some(super::FIELD_VALIDATION_FAILED.to_string()),
        field_list: Some(vec![ValidationExceptionField {
            name: MPA_APPROVAL_TEAM_ARN_MEMBER.to_string(),
            message: RULE.to_string(),
        }]),
    }
}
