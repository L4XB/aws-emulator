// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the one-time passcode a received handshake is verified by:
//! `ResendOneTimePasscode`, and the `OneTimePasscode` an `AcceptHandshake` presents.
//!
//! RULE: a handshake whose `Resources` carry a `VERIFICATION_METHOD` entry with the value
//! `ONE_TIME_PASSCODE` is answered only by the passcode in force for it — "Required only
//! when the handshake's `Resources` includes a `VERIFICATION_METHOD` entry with the value
//! `ONE_TIME_PASSCODE`" (`AcceptHandshakeRequest$OneTimePasscode`) — and `ResendOneTimePasscode`
//! sends a new one that "replaces the previous one, which no longer works", answering with
//! "the number of new passcodes that you can still request for this resource", of which
//! there are three per resource. Everything else is the modelled refusal, each carrying the
//! `ConstraintViolationExceptionReason` that names it: no passcode presented to a handshake
//! that takes one, a passcode that is not the one in force, one that has expired, one
//! presented after too many wrong ones, and a passcode named on a resource that takes
//! none. A resource no handshake of this account carries is HTTP 404
//! `HandshakeNotFoundException`, one awaiting another party's answer is HTTP 403
//! `AccessDeniedException` ("Only the account that receives the one-time passcode can call
//! this operation"), a handshake that is no longer awaiting an answer is refused with
//! `INVALID_RESOURCE_STATE`, and a request made before the previous send's wait has passed
//! is HTTP 409 `OneTimePasscodeResendCooldownException` naming the instant the next one can
//! be asked for.
//!
//! Asserted as a TABLE over what the rule generalises over: the two kinds of received
//! handshake (verified by a passcode and not), the values an answer can present (none, the
//! passcode in force, the empty passcode, other well-formed passcodes at both of
//! `OneTimePasscode`'s length bounds, the same passcode in another case), every step of the
//! published resend quota plus one past it, a passcode in force that is still valid and one
//! whose 15 minutes have passed, and the resource ids an answer can name (every length
//! `OneTimePasscodeResourceId`'s pattern `^(h-[0-9a-z]{8,32})$` admits, at both bounds).
//!
//! The passcode itself is read from the store the handlers answer from: it is sent "to the
//! primary email address of the account", so it reaches a client through its mailbox and
//! through no response of this API — which is also why no assertion here expects one.
//!
//! The wire harness is `organization_hierarchy_lifecycle`'s, so these assertions are about
//! the same deserialize → handle → serialize walk a client drives.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_organizations_awsorganizationsv20161128::state::{
    ComAmazonawsOrganizationsAwsorganizationsv20161128State as OrganizationsState,
    ACCESS_DENIED_MESSAGE, DEFAULT_FEATURE_SET, HANDSHAKE_NOT_FOUND_MESSAGE,
    MAX_ONE_TIME_PASSCODE_ATTEMPTS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::organization_hierarchy_lifecycle::{call, router_over, Answer};

/// The `HandshakeResourceType` entry that says how a handshake's recipient is verified, and
/// the value of it that means "by one-time passcode"
/// (`smithy_query(query="shape", shape="HandshakeResourceType")` and
/// `smithy_query(query="doc", shape="AcceptHandshakeRequest", member="OneTimePasscode")`),
/// spelled out here rather than imported so a wrong value in the implementation cannot make
/// this suite pass.
const RESOURCE_VERIFICATION_METHOD: &str = "VERIFICATION_METHOD";
const VERIFICATION_METHOD_ONE_TIME_PASSCODE: &str = "ONE_TIME_PASSCODE";

/// The `HandshakeState` an unanswered handshake stands in and the one an accept moves it
/// to (`smithy_query(query="shape", shape="HandshakeState")`).
const STATE_REQUESTED: &str = "REQUESTED";
const STATE_ACCEPTED: &str = "ACCEPTED";

/// How many NEW passcodes a resource can be sent: "You can request up to three new
/// passcodes for each resource" (`ResendOneTimePasscode`'s own documentation), which is what
/// `PasscodesRemaining` counts down from.
const PUBLISHED_RESEND_QUOTA: i64 = 3;

/// How long a sent passcode works for: "The new passcode is valid for 15 minutes"
/// (`ResendOneTimePasscode`), the same 15 minutes the `ONE_TIME_PASSCODE_EXPIRED` reason
/// states.
const PUBLISHED_PASSCODE_LIFETIME: Duration = Duration::from_secs(15 * 60);

/// `OneTimePasscode`'s published `@length(min: 0, max: 20)`, as the passcode table takes it.
const PASSCODE_MAX_LEN: usize = 20;

/// `OneTimePasscodeResourceId`'s published pattern `^(h-[0-9a-z]{8,32})$`, as the id table
/// takes it.
const HANDSHAKE_ID_PREFIX: &str = "h-";
const HANDSHAKE_SUFFIX_MIN: usize = 8;
const HANDSHAKE_SUFFIX_MAX: usize = 32;

/// The `ConstraintViolationExceptionReason` values this slice answers with, and the
/// sentences `ConstraintViolationException` states for each, word for word
/// (`smithy_query(query="doc", shape="ConstraintViolationException")`). Spelled out here so
/// a wrong reason or a reworded message in the implementation cannot make this suite pass.
const REASON_REQUIRED: &str = "ONE_TIME_PASSCODE_REQUIRED";
const MESSAGE_REQUIRED: &str = "This operation requires a one-time passcode. In the OneTimePasscode parameter, specify the passcode that we sent to the primary email address of the account.";
const REASON_INVALID: &str = "ONE_TIME_PASSCODE_INVALID";
const MESSAGE_INVALID: &str =
    "The one-time passcode doesn't match. Check the passcode in the most recent email, and then try again.";
const REASON_EXPIRED: &str = "ONE_TIME_PASSCODE_EXPIRED";
const MESSAGE_EXPIRED: &str = "The one-time passcode expired. A passcode is valid for 15 minutes. Request a new passcode with ResendOneTimePasscode, and then try again.";
const REASON_ATTEMPTS_EXCEEDED: &str = "ONE_TIME_PASSCODE_ATTEMPTS_EXCEEDED";
const MESSAGE_ATTEMPTS_EXCEEDED: &str = "Too many incorrect one-time passcode attempts. Request a new passcode with ResendOneTimePasscode, and then try again.";
const REASON_NOT_APPLICABLE: &str = "ONE_TIME_PASSCODE_NOT_APPLICABLE";
const MESSAGE_NOT_APPLICABLE: &str = "One-time passcodes don't apply to this resource.";
const REASON_RESEND_LIMIT_EXCEEDED: &str = "ONE_TIME_PASSCODE_RESEND_LIMIT_EXCEEDED";
const MESSAGE_RESEND_LIMIT_EXCEEDED: &str = "You requested the maximum number of new one-time passcodes for this resource. For next steps, see the Organizations User Guide.";
const REASON_INVALID_RESOURCE_STATE: &str = "INVALID_RESOURCE_STATE";
const MESSAGE_INVALID_RESOURCE_STATE: &str = "The resource isn't in a valid state for this request. For example, you can't request a one-time passcode for a handshake that isn't in the OPEN state.";

/// The sentences `OneTimePasscodeResendCooldownException` states, word for word
/// (`smithy_query(query="doc", shape="OneTimePasscodeResendCooldownException")`).
const MESSAGE_RESEND_COOLDOWN: &str =
    "You just requested a one-time passcode. You can request a new one after the time shown in NextPasscodeAvailableAt.";

/// How long a case waits for a condition the emulator's clock owes — the wait a send makes
/// the next passcode serve out. Generous: the span itself is the emulator's and short, so a
/// case that cannot see the condition within this is a defect rather than a slow host.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before looking again. The condition is polled for, never slept
/// through: nothing here asserts on how fast the host runs.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One mounted control plane, with the engine kept beside the router so a case can read the
/// mailbox the passcode was sent to and place a received invitation in time.
struct Fixture {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Fixture {
    /// This service mounted over a fresh store, the way the router mounts it.
    fn mounted() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        Self {
            router: router_over(Arc::clone(&engine)),
            engine,
        }
    }

    /// Record an invitation this account received whose handshake is verified by a one-time
    /// passcode, as of `received_at`, and hand back its handshake id.
    ///
    /// An invitation to THIS account is sent by an organization outside this emulator, so
    /// it is part of the environment the control plane presents rather than something a
    /// request creates — the same seam `member_router` reaches a membership topology
    /// through. `received_at` is when it arrived, which is what the passcode's own 15
    /// minutes and the wait before the next one are measured from.
    fn receive_verified_invitation(&self, received_at: SystemTime) -> String {
        self.engine
            .state::<OrganizationsState>()
            .lock()
            .receive_invitation_to_join_verified_by_passcode(DEFAULT_FEATURE_SET, received_at)
    }

    /// The handshake id of the invitation the MOUNT records: the one answered without a
    /// passcode, which the `joining_an_organization_by_invitation` suite drives.
    fn unverified_invitation(&self) -> String {
        self.engine
            .state::<OrganizationsState>()
            .lock()
            .invitations
            .iter()
            .find(|(_, invitation)| !invitation.requires_one_time_passcode())
            .map(|(id, _)| id.clone())
            .expect("a mounted control plane holds the invitation this account received")
    }

    /// The passcode in force for `handshake_id`, read out of the store the handlers answer
    /// from: it stands for the account's mailbox, which is where "we send the passcode to
    /// the primary email address of the account" puts it. No response of this API carries
    /// it.
    fn passcode_in_force(&self, handshake_id: &str) -> String {
        self.engine
            .state::<OrganizationsState>()
            .lock()
            .invitations
            .get(handshake_id)
            .and_then(|invitation| invitation.verification.as_ref())
            .map(|verification| verification.passcode.clone())
            .unwrap_or_else(|| {
                panic!("the invitation {handshake_id} is verified by a one-time passcode")
            })
    }

    /// `ResendOneTimePasscode` for `resource_id`.
    async fn resend(&self, resource_id: &str) -> Answer {
        call(
            &self.router,
            "ResendOneTimePasscode",
            &json!({ "ResourceId": resource_id }),
        )
        .await
    }

    /// `ResendOneTimePasscode` for `resource_id`, asked again until the previous send's
    /// wait has passed or [`POLL_DEADLINE`] does: the wait is a span the emulator's clock
    /// owes, so the CONDITION is polled for rather than a fixed time slept through.
    async fn resend_once_available(&self, resource_id: &str, case: &str) -> Answer {
        let deadline = SystemTime::now() + POLL_DEADLINE;
        loop {
            let answer = self.resend(resource_id).await;
            if !answer.is("OneTimePasscodeResendCooldownException") {
                return answer;
            }
            assert!(
                SystemTime::now() < deadline,
                "case {case}: a new passcode must be sendable once the wait the refusal \
                 names has passed, got {:?}",
                answer.body
            );
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    /// `AcceptHandshake` for `handshake_id`, presenting `passcode` when there is one.
    async fn accept(&self, handshake_id: &str, passcode: Option<&str>) -> Answer {
        let body = match passcode {
            None => json!({ "HandshakeId": handshake_id }),
            Some(passcode) => {
                json!({ "HandshakeId": handshake_id, "OneTimePasscode": passcode })
            }
        };
        call(&self.router, "AcceptHandshake", &body).await
    }

    /// The handshakes this account has received, as `ListHandshakesForAccount` reports
    /// them.
    async fn listed(&self, case: &str) -> Vec<Value> {
        let answer = call(&self.router, "ListHandshakesForAccount", &json!({})).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200 from ListHandshakesForAccount, got {} with {:?}",
            answer.status, answer.body
        );
        answer.body["Handshakes"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: expected a Handshakes list, got {:?}", answer.body))
    }

    /// The handshake `handshake_id` names, as the listing reports it.
    async fn listed_handshake(&self, handshake_id: &str, case: &str) -> Value {
        self.listed(case)
            .await
            .into_iter()
            .find(|handshake| handshake["Id"].as_str() == Some(handshake_id))
            .unwrap_or_else(|| panic!("case {case}: expected {handshake_id} to be listed"))
    }
}

/// The `Resources` entry of `resource_type` in a listed handshake.
fn resource(handshake: &Value, resource_type: &str) -> Option<String> {
    handshake["Resources"]
        .as_array()?
        .iter()
        .find(|entry| entry["Type"].as_str() == Some(resource_type))
        .and_then(|entry| entry["Value"].as_str())
        .map(str::to_owned)
}

/// One refused answer: the status, the modelled exception and, for a
/// `ConstraintViolationException`, the reason and the sentence that reason states.
fn assert_constraint_violation(case: &str, answer: &Answer, reason: &str, message: &str) {
    assert_eq!(
        answer.status, 409,
        "case {case}: expected 409, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.is("ConstraintViolationException"),
        "case {case}: expected ConstraintViolationException, got {:?} with {:?}",
        answer.error,
        answer.body
    );
    assert_eq!(
        (
            answer.body["Reason"].as_str(),
            answer.body["Message"].as_str()
        ),
        (Some(reason), Some(message)),
        "case {case}: expected the modelled reason and its own sentence, got {:?}",
        answer.body
    );
}

/// The account belongs to no organization: the arm every organization-scoped read answers
/// while nothing has written a membership.
async fn assert_standalone(case: &str, fixture: &Fixture) {
    let answer = call(&fixture.router, "DescribeOrganization", &json!({})).await;
    assert_eq!(
        answer.status, 404,
        "case {case}: a refused answer joins no organization, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.is("AWSOrganizationsNotInUseException"),
        "case {case}: expected AWSOrganizationsNotInUseException, got {:?} with {:?}",
        answer.error,
        answer.body
    );
}

/// Well-formed resource ids that name no handshake of this account, spanning the forms
/// `OneTimePasscodeResourceId`'s pattern admits: the shortest suffix, the longest, one of
/// digits only and one mixing both.
fn unknown_resource_ids() -> Vec<String> {
    vec![
        format!("{HANDSHAKE_ID_PREFIX}{}", "a".repeat(HANDSHAKE_SUFFIX_MIN)),
        format!("{HANDSHAKE_ID_PREFIX}{}", "z".repeat(HANDSHAKE_SUFFIX_MAX)),
        format!("{HANDSHAKE_ID_PREFIX}{}", "9".repeat(HANDSHAKE_SUFFIX_MIN)),
        format!("{HANDSHAKE_ID_PREFIX}0a1b2c3d4e"),
    ]
}

/// Well-formed passcodes that are not the one in force, spanning what
/// `OneTimePasscode`'s `@length(0..20)` and `^[a-zA-Z0-9]*$` admit: the empty passcode, a
/// digits-only one, a letters-only one, one at the published maximum length, and the
/// passcode in force in another case.
fn wrong_passcodes(in_force: &str) -> Vec<String> {
    vec![
        String::new(),
        "000000".to_string(),
        "abcdef".to_string(),
        "A".repeat(PASSCODE_MAX_LEN),
        in_force.to_uppercase(),
    ]
}

/// RULE, the read: a received handshake says in its own `Resources` whether its answer
/// presents a one-time passcode, and the handshake the mount records says it does not.
#[tokio::test]
async fn a_received_handshake_reports_whether_its_answer_presents_a_one_time_passcode() {
    let fixture = Fixture::mounted();
    let verified = fixture.receive_verified_invitation(SystemTime::now());
    let unverified = fixture.unverified_invitation();

    for (case, handshake_id, expected) in [
        (
            "the invitation verified by a one-time passcode",
            verified.as_str(),
            Some(VERIFICATION_METHOD_ONE_TIME_PASSCODE.to_string()),
        ),
        (
            "the invitation answered without one",
            unverified.as_str(),
            None,
        ),
    ] {
        let handshake = fixture.listed_handshake(handshake_id, case).await;
        assert_eq!(
            resource(&handshake, RESOURCE_VERIFICATION_METHOD),
            expected,
            "case {case}: expected the VERIFICATION_METHOD entry {expected:?}, got \
             {handshake:?}"
        );
        assert_eq!(
            handshake["State"].as_str(),
            Some(STATE_REQUESTED),
            "case {case}: an unanswered handshake awaits its recipient's answer, got \
             {handshake:?}"
        );
    }
}

/// RULE, the served path: a handshake verified by a one-time passcode is answered by the
/// passcode in force, and that answer is what makes this account a member of the
/// organization that invited it.
#[tokio::test]
async fn an_answer_presenting_the_passcode_in_force_joins_the_organization() {
    let fixture = Fixture::mounted();
    let handshake_id = fixture.receive_verified_invitation(SystemTime::now());
    assert_standalone("before the answer", &fixture).await;

    let passcode = fixture.passcode_in_force(&handshake_id);
    let answer = fixture.accept(&handshake_id, Some(&passcode)).await;
    assert_eq!(
        answer.status, 200,
        "case an answer presenting the passcode in force: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.body["Handshake"]["State"].as_str(),
        Some(STATE_ACCEPTED),
        "case an answer presenting the passcode in force: the answer moves the handshake \
         to ACCEPTED, got {:?}",
        answer.body
    );

    // The membership the answer wrote is read back through the organization-scoped read,
    // and the listing reports the state the answer moved the handshake to.
    let read = call(&fixture.router, "DescribeOrganization", &json!({})).await;
    assert_eq!(
        read.status, 200,
        "case after the answer: expected 200 from DescribeOrganization, got {} with {:?}",
        read.status, read.body
    );
    let listed = fixture.listed_handshake(&handshake_id, "after the answer").await;
    assert_eq!(
        listed["State"].as_str(),
        Some(STATE_ACCEPTED),
        "case after the answer: the listing reports the state the answer wrote, got \
         {listed:?}"
    );

    // A handshake that is no longer awaiting an answer is not in a state a passcode can be
    // sent for.
    for round in 1..=2 {
        let refused = fixture.resend(&handshake_id).await;
        assert_constraint_violation(
            &format!("a resend for an answered handshake, call {round}"),
            &refused,
            REASON_INVALID_RESOURCE_STATE,
            MESSAGE_INVALID_RESOURCE_STATE,
        );
    }
}

/// RULE, the refused answers: a handshake verified by a one-time passcode is answered by
/// NOTHING but the passcode in force — asserted over a table of the values an answer can
/// present — and once too many wrong ones have been presented the passcode in force answers
/// nothing more until a new one is sent.
#[tokio::test]
async fn an_answer_without_the_passcode_in_force_is_refused_and_joins_nothing() {
    let fixture = Fixture::mounted();
    let handshake_id = fixture.receive_verified_invitation(SystemTime::now());
    let in_force = fixture.passcode_in_force(&handshake_id);

    // An answer that presents no passcode at all is refused without counting as a wrong
    // one: the request named nothing to be wrong.
    for round in 1..=2 {
        let answer = fixture.accept(&handshake_id, None).await;
        assert_constraint_violation(
            &format!("an answer presenting no passcode, call {round}"),
            &answer,
            REASON_REQUIRED,
            MESSAGE_REQUIRED,
        );
    }

    // Every well-formed passcode that is not the one in force is refused, and the one in
    // force stops answering once it has been answered wrongly too many times.
    let attempts_allowed = usize::try_from(MAX_ONE_TIME_PASSCODE_ATTEMPTS).unwrap_or(0);
    for (attempt, wrong) in wrong_passcodes(&in_force).into_iter().enumerate() {
        let case = format!("an answer presenting {wrong:?}, attempt {}", attempt + 1);
        let answer = fixture.accept(&handshake_id, Some(&wrong)).await;
        if attempt < attempts_allowed {
            assert_constraint_violation(&case, &answer, REASON_INVALID, MESSAGE_INVALID);
        } else {
            assert_constraint_violation(
                &case,
                &answer,
                REASON_ATTEMPTS_EXCEEDED,
                MESSAGE_ATTEMPTS_EXCEEDED,
            );
        }
        assert_standalone(&case, &fixture).await;
    }

    // Past that count even the passcode in force answers nothing...
    let answer = fixture.accept(&handshake_id, Some(&in_force)).await;
    assert_constraint_violation(
        "the passcode in force presented after too many wrong ones",
        &answer,
        REASON_ATTEMPTS_EXCEEDED,
        MESSAGE_ATTEMPTS_EXCEEDED,
    );
    assert_standalone("after the attempts were exhausted", &fixture).await;

    // ...and the way past it is the one that refusal names: a new passcode, which the
    // answer then presents.
    let sent = fixture
        .resend_once_available(&handshake_id, "a new passcode after the attempts ran out")
        .await;
    assert_eq!(
        sent.status, 200,
        "case a new passcode after the attempts ran out: expected 200, got {} with {:?}",
        sent.status, sent.body
    );
    let renewed = fixture.passcode_in_force(&handshake_id);
    assert_ne!(
        renewed, in_force,
        "case a new passcode after the attempts ran out: the new passcode replaces the \
         previous one"
    );
    let answer = fixture.accept(&handshake_id, Some(&renewed)).await;
    assert_eq!(
        answer.status, 200,
        "case an answer presenting the new passcode: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
}

/// RULE, the quota: each send replaces the passcode in force — the previous one "no longer
/// works" — and counts down the three new passcodes a resource can be sent, after which the
/// request is refused with the reason that names exactly that limit.
#[tokio::test]
async fn each_new_passcode_replaces_the_previous_one_and_counts_down_the_quota() {
    let fixture = Fixture::mounted();
    let handshake_id = fixture.receive_verified_invitation(SystemTime::now());
    let mut previous = fixture.passcode_in_force(&handshake_id);

    for sent in 1..=PUBLISHED_RESEND_QUOTA {
        let case = format!("send {sent} of the published quota");
        let answer = fixture.resend_once_available(&handshake_id, &case).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["PasscodesRemaining"].as_i64(),
            Some(PUBLISHED_RESEND_QUOTA - sent),
            "case {case}: the answer reports the passcodes that can still be requested, \
             got {:?}",
            answer.body
        );

        let in_force = fixture.passcode_in_force(&handshake_id);
        assert_ne!(
            in_force, previous,
            "case {case}: a new passcode replaces the previous one"
        );
        assert!(
            !in_force.is_empty()
                && in_force.len() <= PASSCODE_MAX_LEN
                && in_force.chars().all(|character| character.is_ascii_alphanumeric()),
            "case {case}: expected a passcode within OneTimePasscode's length and pattern, \
             got {in_force:?}"
        );

        // The previous passcode no longer works, which is what "replaces" means.
        let answer = fixture.accept(&handshake_id, Some(&previous)).await;
        assert_constraint_violation(
            &format!("{case}, answering with the replaced passcode"),
            &answer,
            REASON_INVALID,
            MESSAGE_INVALID,
        );
        previous = in_force;
    }

    // Past the quota the request is refused permanently: the refusal names the limit rather
    // than a wait, and nothing it refused changed the passcode in force.
    for round in 1..=2 {
        let answer = fixture.resend(&handshake_id).await;
        assert_constraint_violation(
            &format!("a send past the published quota, call {round}"),
            &answer,
            REASON_RESEND_LIMIT_EXCEEDED,
            MESSAGE_RESEND_LIMIT_EXCEEDED,
        );
    }
    assert_eq!(
        fixture.passcode_in_force(&handshake_id),
        previous,
        "case a send past the published quota: a refused send replaces nothing"
    );
}

/// RULE, the wait: a send makes the next passcode wait, and the refusal names the instant it
/// can be asked for — after which it is served.
#[tokio::test]
async fn a_send_makes_the_next_passcode_wait_for_the_instant_the_refusal_names() {
    let fixture = Fixture::mounted();
    // The invitation arrives NOW, so the passcode sent with it is still inside the wait it
    // owes the next one.
    let received_at = SystemTime::now();
    let handshake_id = fixture.receive_verified_invitation(received_at);
    let received_epoch = received_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let answer = fixture.resend(&handshake_id).await;
    assert_eq!(
        answer.status, 409,
        "case a send inside the previous send's wait: expected 409, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.is("OneTimePasscodeResendCooldownException"),
        "case a send inside the previous send's wait: expected \
         OneTimePasscodeResendCooldownException, got {:?} with {:?}",
        answer.error,
        answer.body
    );
    assert_eq!(
        answer.body["Message"].as_str(),
        Some(MESSAGE_RESEND_COOLDOWN),
        "case a send inside the previous send's wait: expected the error's own sentences, \
         got {:?}",
        answer.body
    );
    let next_available = answer.body["NextPasscodeAvailableAt"]
        .as_f64()
        .unwrap_or_else(|| {
            panic!(
                "case a send inside the previous send's wait: expected the instant the next \
                 passcode can be asked for, got {:?}",
                answer.body
            )
        });
    assert!(
        next_available > received_epoch as f64,
        "case a send inside the previous send's wait: the next passcode is available after \
         the one in force was sent, got {next_available} for a send at {received_epoch}"
    );

    // Once that instant has passed the same request is served, and nothing the refusal
    // touched was consumed: the whole quota is still there.
    let answer = fixture
        .resend_once_available(&handshake_id, "the same send once the wait has passed")
        .await;
    assert_eq!(
        answer.status, 200,
        "case the same send once the wait has passed: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.body["PasscodesRemaining"].as_i64(),
        Some(PUBLISHED_RESEND_QUOTA - 1),
        "case the same send once the wait has passed: a refused send consumed nothing of \
         the quota, got {:?}",
        answer.body
    );
}

/// RULE, the lifetime: the passcode in force verifies nothing once its published 15 minutes
/// have passed, and a new one does.
#[tokio::test]
async fn a_passcode_past_its_published_lifetime_verifies_nothing() {
    let fixture = Fixture::mounted();
    // An invitation whose passcode was sent longer ago than the published lifetime: the
    // clock is driven by WHEN the invitation arrived, not by waiting for it to pass.
    let received_at = SystemTime::now() - PUBLISHED_PASSCODE_LIFETIME - Duration::from_secs(60);
    let handshake_id = fixture.receive_verified_invitation(received_at);
    let expired = fixture.passcode_in_force(&handshake_id);

    // A value that is not the passcode in force does not match, whether or not the one in
    // force has expired...
    let answer = fixture.accept(&handshake_id, Some("000000")).await;
    assert_constraint_violation(
        "a wrong passcode against an expired one",
        &answer,
        REASON_INVALID,
        MESSAGE_INVALID,
    );

    // ...and the one in force is refused for having expired.
    let answer = fixture.accept(&handshake_id, Some(&expired)).await;
    assert_constraint_violation(
        "the expired passcode in force",
        &answer,
        REASON_EXPIRED,
        MESSAGE_EXPIRED,
    );
    assert_standalone("after the expired passcode was presented", &fixture).await;

    // A new passcode is sendable straight away — the previous send's wait passed long ago —
    // and the answer that presents it is served.
    let sent = fixture
        .resend_once_available(&handshake_id, "a new passcode for an expired one")
        .await;
    assert_eq!(
        sent.status, 200,
        "case a new passcode for an expired one: expected 200, got {} with {:?}",
        sent.status, sent.body
    );
    let renewed = fixture.passcode_in_force(&handshake_id);
    let answer = fixture.accept(&handshake_id, Some(&renewed)).await;
    assert_eq!(
        answer.status, 200,
        "case an answer presenting the renewed passcode: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
}

/// RULE, the other kind of handshake: one-time passcodes do not apply to a handshake that is
/// answered without one — neither an answer that presents one nor a request for a new one is
/// served for it — while the answer that presents none is.
#[tokio::test]
async fn a_one_time_passcode_does_not_apply_to_a_handshake_answered_without_one() {
    let fixture = Fixture::mounted();
    let handshake_id = fixture.unverified_invitation();

    for round in 1..=2 {
        let answer = fixture.resend(&handshake_id).await;
        assert_constraint_violation(
            &format!("a send for a handshake that takes no passcode, call {round}"),
            &answer,
            REASON_NOT_APPLICABLE,
            MESSAGE_NOT_APPLICABLE,
        );
    }

    for passcode in wrong_passcodes("abcdef") {
        let case = format!("an answer presenting {passcode:?} to a handshake that takes none");
        let answer = fixture.accept(&handshake_id, Some(&passcode)).await;
        assert_constraint_violation(&case, &answer, REASON_NOT_APPLICABLE, MESSAGE_NOT_APPLICABLE);
        assert_standalone(&case, &fixture).await;
    }

    let answer = fixture.accept(&handshake_id, None).await;
    assert_eq!(
        answer.status, 200,
        "case an answer presenting no passcode to a handshake that takes none: expected \
         200, got {} with {:?}",
        answer.status, answer.body
    );
}

/// RULE, the resource: a request names a handshake this account received, so an id that
/// names none is not found, and one awaiting ANOTHER party's answer is refused for the
/// caller — "Only the account that receives the one-time passcode can call this operation".
#[tokio::test]
async fn a_send_names_a_handshake_this_account_received() {
    let fixture = Fixture::mounted();
    let known = fixture.receive_verified_invitation(SystemTime::now());

    for unknown in unknown_resource_ids() {
        assert_ne!(
            unknown, known,
            "case the suite's own fixtures: the unknown id must not be the handshake this \
             account received"
        );
        for round in 1..=2 {
            let answer = fixture.resend(&unknown).await;
            assert_eq!(
                answer.status, 404,
                "case ResendOneTimePasscode({unknown}), call {round}: expected 404, got {} \
                 with {:?}",
                answer.status, answer.body
            );
            assert!(
                answer.is("HandshakeNotFoundException"),
                "case ResendOneTimePasscode({unknown}), call {round}: expected \
                 HandshakeNotFoundException, got {:?} with {:?}",
                answer.error,
                answer.body
            );
            assert_eq!(
                answer.body["Message"].as_str(),
                Some(HANDSHAKE_NOT_FOUND_MESSAGE),
                "case ResendOneTimePasscode({unknown}), call {round}: expected the error's \
                 own sentence, got {:?}",
                answer.body
            );
        }
    }

    // A handshake this organization SENT is awaiting the other party's answer, so the
    // passcode for it was not sent to this account.
    let created = call(&fixture.router, "CreateOrganization", &json!({})).await;
    assert_eq!(
        created.status, 200,
        "setup CreateOrganization: expected 200, got {} with {:?}",
        created.status, created.body
    );
    let invited = call(
        &fixture.router,
        "InviteOrganizationToTransferResponsibility",
        &json!({
            "Type": "BILLING",
            "Target": {"Id": "111122223333", "Type": "ACCOUNT"},
            "SourceName": "CustomerOne",
            "StartTimestamp": 1_767_225_600,
        }),
    )
    .await;
    assert_eq!(
        invited.status, 200,
        "setup InviteOrganizationToTransferResponsibility: expected 200, got {} with {:?}",
        invited.status, invited.body
    );
    let sent = invited.body["Handshake"]["Id"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    for round in 1..=2 {
        let answer = fixture.resend(&sent).await;
        assert_eq!(
            answer.status, 403,
            "case a send for a handshake this organization sent, call {round}: expected \
             403, got {} with {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.is("AccessDeniedException"),
            "case a send for a handshake this organization sent, call {round}: expected \
             AccessDeniedException, got {:?} with {:?}",
            answer.error,
            answer.body
        );
        assert_eq!(
            answer.body["Message"].as_str(),
            Some(ACCESS_DENIED_MESSAGE),
            "case a send for a handshake this organization sent, call {round}: expected the \
             error's own sentence, got {:?}",
            answer.body
        );
    }
}
