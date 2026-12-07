// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the request path INTO a membership of an organization this account
//! does not manage: `ListHandshakesForAccount` and `AcceptHandshake`.
//!
//! RULE: an account comes to belong to an organization it did not create by ACCEPTING that
//! organization's invitation to join — "Only a member account can accept the following
//! handshakes: Invitation to join (`INVITE`)" (`AcceptHandshake`) — so the invitations an
//! account has received are readable by it ("Lists the recent handshakes that you have
//! received", `ListHandshakesForAccount`) while they await its answer, and the accept is
//! what writes the membership every organization-scoped read then answers from:
//! `DescribeOrganization` reports the organization the accepted invitation was for, whose
//! `MasterAccountId` is a 12-digit management account that is NOT the caller. Until a
//! request answers an invitation the account belongs to no organization and every
//! organization-scoped read is refused HTTP 404 `AWSOrganizationsNotInUseException`; and an
//! answer no handshake of this account can be given is the modelled refusal instead —
//! HTTP 404 `HandshakeNotFoundException` for an id that names none, HTTP 409
//! `HandshakeAlreadyInStateException` for an invitation already accepted, HTTP 403
//! `AccessDeniedException` for a handshake awaiting another party's answer, and HTTP 409
//! `HandshakeConstraintViolationException` with reason `ALREADY_IN_AN_ORGANIZATION` for an
//! account that already belongs to one.
//!
//! Asserted as a TABLE over what the rule generalises over: the handshake ids an answer
//! can name (every length `HandshakeId`'s pattern `^h-[0-9a-z]{8,32}$` admits, at both
//! bounds, letters and digits), the filters a listing can carry (none, each selector of
//! `HandshakeFilter`, the whole `ActionType` catalogue, and the two together), the page
//! bounds `MaxResults` publishes, the topology the answer is given in (an account in no
//! organization, one that manages its own, one that already joined), and several
//! independent boots — with the standalone arm asserted before and after, since an
//! invitation is not a membership.
//!
//! The wire harness is `organization_hierarchy_lifecycle`'s, so these assertions are about
//! the same deserialize → handle → serialize walk a client drives.

use serde_json::{json, Value};
use service_com_amazonaws_organizations_awsorganizationsv20161128::ops::types::ACTION_TYPE_VALUES;
use service_com_amazonaws_organizations_awsorganizationsv20161128::state::{
    ACCESS_DENIED_MESSAGE, ALREADY_IN_AN_ORGANIZATION_MESSAGE, ALREADY_IN_AN_ORGANIZATION_REASON,
    HANDSHAKE_ALREADY_IN_STATE_MESSAGE, HANDSHAKE_NOT_FOUND_MESSAGE,
    MAX_FILTER_LIMIT_EXCEEDED_MESSAGE, MAX_FILTER_LIMIT_EXCEEDED_REASON, MAX_PAGE_SIZE,
    NOT_IN_USE_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::organization_hierarchy_lifecycle::{
    account_id, call, matches_id, mounted_router, standalone_router, Answer,
};

/// The `ActionType` of an invitation to join an organization and the `HandshakeState` it
/// stands in before and after it is answered (`smithy_query(query="shape",
/// shape="ActionType,HandshakeState")`), spelled out here rather than imported so a wrong
/// value in the implementation cannot make this suite pass.
const ACTION_INVITE: &str = "INVITE";
const STATE_REQUESTED: &str = "REQUESTED";
const STATE_ACCEPTED: &str = "ACCEPTED";

/// The `HandshakePartyType` values an invitation's parties are named by, and the
/// `HandshakeResourceType` entries an invitation to join carries
/// (`smithy_query(query="shape", shape="HandshakePartyType,HandshakeResourceType")`).
const PARTY_ORGANIZATION: &str = "ORGANIZATION";
const PARTY_ACCOUNT: &str = "ACCOUNT";
const RESOURCE_ORGANIZATION: &str = "ORGANIZATION";
const RESOURCE_FEATURE_SET: &str = "ORGANIZATION_FEATURE_SET";
const RESOURCE_ACCOUNT: &str = "ACCOUNT";

/// `OrganizationId`'s published pattern `^o-[a-z0-9]{10,32}$`, as the id check takes it.
const ORGANIZATION_ID_PREFIX: &str = "o-";
const ORGANIZATION_SUFFIX_MIN: usize = 10;
const ORGANIZATION_SUFFIX_MAX: usize = 32;

/// `HandshakeId`'s published pattern `^h-[0-9a-z]{8,32}$`, as the id check takes it.
const HANDSHAKE_ID_PREFIX: &str = "h-";
const HANDSHAKE_SUFFIX_MIN: usize = 8;
const HANDSHAKE_SUFFIX_MAX: usize = 32;

/// How many independent boots a rule is asserted over, so a value that happened to be
/// right once cannot carry the assertion.
const BOOTS: usize = 3;

/// Well-formed handshake ids that name no handshake of this account, spanning the forms
/// `HandshakeId`'s pattern admits: the shortest suffix, the longest, one of digits only and
/// one mixing both.
fn unknown_handshake_ids() -> Vec<String> {
    vec![
        format!("{HANDSHAKE_ID_PREFIX}{}", "a".repeat(HANDSHAKE_SUFFIX_MIN)),
        format!("{HANDSHAKE_ID_PREFIX}{}", "z".repeat(HANDSHAKE_SUFFIX_MAX)),
        format!("{HANDSHAKE_ID_PREFIX}{}", "9".repeat(HANDSHAKE_SUFFIX_MIN)),
        format!("{HANDSHAKE_ID_PREFIX}0a1b2c3d4e"),
    ]
}

/// The `Resources` entry of `resource_type` in a handshake answer.
fn resource(handshake: &Value, resource_type: &str) -> Option<String> {
    handshake["Resources"]
        .as_array()?
        .iter()
        .find(|entry| entry["Type"].as_str() == Some(resource_type))
        .and_then(|entry| entry["Value"].as_str())
        .map(str::to_string)
}

/// The `Parties` entry of `party_type` in a handshake answer.
fn party(handshake: &Value, party_type: &str) -> Option<String> {
    handshake["Parties"]
        .as_array()?
        .iter()
        .find(|entry| entry["Type"].as_str() == Some(party_type))
        .and_then(|entry| entry["Id"].as_str())
        .map(str::to_string)
}

/// One `ListHandshakesForAccount` call, asserted served, answering the handshakes it
/// reported.
async fn listed(router: &MultiServiceRouter, body: &Value, case: &str) -> Vec<Value> {
    let answer = call(router, "ListHandshakesForAccount", body).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: an account reads the handshakes it received, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["Handshakes"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: expected a Handshakes list, got {:?}", answer.body))
}

/// The one invitation to join this account has received, read over the wire, with every
/// member the rule depends on asserted: the handshake's own id and ARN, the action, the
/// state it is awaiting an answer in, the two parties, and the details that name the
/// organization it is into.
async fn pending_invitation(router: &MultiServiceRouter, case: &str) -> Value {
    let handshakes = listed(router, &json!({}), case).await;
    assert_eq!(
        handshakes.len(),
        1,
        "case {case}: the account has one invitation awaiting its answer, got {handshakes:?}"
    );
    let handshake = handshakes[0].clone();
    let id = handshake["Id"].as_str().unwrap_or_default().to_string();
    assert!(
        matches_id(
            &id,
            HANDSHAKE_ID_PREFIX,
            HANDSHAKE_SUFFIX_MIN,
            HANDSHAKE_SUFFIX_MAX
        ),
        "case {case}: expected an id matching ^h-[0-9a-z]{{8,32}}$, got {id:?}"
    );
    assert_eq!(
        handshake["Action"].as_str(),
        Some(ACTION_INVITE),
        "case {case}: an invitation to join carries the INVITE action, got {handshake:?}"
    );
    assert_eq!(
        handshake["State"].as_str(),
        Some(STATE_REQUESTED),
        "case {case}: an unanswered invitation awaits its recipient's answer, got {handshake:?}"
    );
    assert_eq!(
        party(&handshake, PARTY_ACCOUNT).as_deref(),
        Some(account_id()),
        "case {case}: the invitation was sent to this account, got {handshake:?}"
    );
    assert_eq!(
        resource(&handshake, RESOURCE_ACCOUNT).as_deref(),
        Some(account_id()),
        "case {case}: the invited account is named in the handshake's details, got {handshake:?}"
    );

    let organization = resource(&handshake, RESOURCE_ORGANIZATION).unwrap_or_default();
    assert!(
        matches_id(
            &organization,
            ORGANIZATION_ID_PREFIX,
            ORGANIZATION_SUFFIX_MIN,
            ORGANIZATION_SUFFIX_MAX
        ),
        "case {case}: expected the inviting organization's id to match ^o-[a-z0-9]{{10,32}}$, \
         got {handshake:?}"
    );
    assert_eq!(
        party(&handshake, PARTY_ORGANIZATION).as_deref(),
        Some(organization.as_str()),
        "case {case}: the inviting organization is the handshake's other party, got {handshake:?}"
    );
    let arn = handshake["Arn"].as_str().unwrap_or_default();
    assert!(
        arn.starts_with("arn:aws:organizations::")
            && arn.ends_with(&format!("handshake/{organization}/invite/{id}")),
        "case {case}: expected the ARN HandshakeArn's pattern spells, got {arn:?}"
    );
    handshake
}

/// Assert `answer` is the modelled refusal `(status, code, message)`.
fn assert_refused(case: &str, answer: &Answer, expected: (u16, &str, &str)) {
    let (status, code, message) = expected;
    assert_eq!(
        answer.status, status,
        "case {case}: expected {status}, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.is(code),
        "case {case}: expected {code}, got {:?} with {:?}",
        answer.error,
        answer.body
    );
    assert_eq!(
        answer.body["Message"].as_str(),
        Some(message),
        "case {case}: expected the error's own sentence, got {:?}",
        answer.body
    );
}

/// Assert the caller belongs to NO organization: `DescribeOrganization` answers the
/// modelled not-in-use refusal, twice over.
async fn assert_standalone(case: &str, router: &MultiServiceRouter) {
    for round in 1..=2 {
        let answer = call(router, "DescribeOrganization", &json!({})).await;
        assert_refused(
            &format!("{case}, DescribeOrganization read {round}"),
            &answer,
            (404, "AWSOrganizationsNotInUseException", NOT_IN_USE_MESSAGE),
        );
    }
}

/// `AcceptHandshake` for `handshake_id`.
async fn accept(router: &MultiServiceRouter, handshake_id: &str) -> Answer {
    call(
        router,
        "AcceptHandshake",
        &json!({ "HandshakeId": handshake_id }),
    )
    .await
}

/// RULE, the served path: an account that belongs to no organization reads the invitation
/// it received, accepts it, and from then on belongs to the organization that invited it —
/// which another account manages. Asserted over several independent boots, with the
/// standalone arm pinned before the accept and the membership read back through
/// `DescribeOrganization` after it.
#[tokio::test]
async fn accepting_the_invitation_makes_this_account_a_member_of_another_organization() {
    for boot in 1..=BOOTS {
        let case = format!("boot {boot}");
        let router = standalone_router();

        // An invitation is not a membership: until it is answered, the account belongs to
        // no organization at all.
        assert_standalone(&format!("{case}, before the accept"), &router).await;
        let invitation = pending_invitation(&router, &case).await;
        let handshake_id = invitation["Id"].as_str().unwrap_or_default().to_string();
        let organization_id = resource(&invitation, RESOURCE_ORGANIZATION).unwrap_or_default();
        let feature_set = resource(&invitation, RESOURCE_FEATURE_SET).unwrap_or_default();
        assert_standalone(&format!("{case}, after reading the invitation"), &router).await;

        let accepted = accept(&router, &handshake_id).await;
        assert_eq!(
            accepted.status, 200,
            "case {case}: the invited account accepts its invitation, got {} with {:?}",
            accepted.status, accepted.body
        );
        assert_eq!(
            accepted.body["Handshake"]["State"].as_str(),
            Some(STATE_ACCEPTED),
            "case {case}: an accepted handshake reports the state the answer moved it to, \
             got {:?}",
            accepted.body
        );
        assert_eq!(
            accepted.body["Handshake"]["Id"].as_str(),
            Some(handshake_id.as_str()),
            "case {case}: the answer is about the handshake the request named, got {:?}",
            accepted.body
        );

        // The membership the accept wrote is the organization the invitation was for, and
        // it is another account's organization.
        let read = call(&router, "DescribeOrganization", &json!({})).await;
        assert_eq!(
            read.status, 200,
            "case {case}: a member account reads the organization it belongs to, got {} \
             with {:?}",
            read.status, read.body
        );
        let organization = read.body["Organization"].clone();
        assert_eq!(
            organization["Id"].as_str(),
            Some(organization_id.as_str()),
            "case {case}: the organization read back is the one the invitation named, got \
             {organization:?}"
        );
        assert_eq!(
            organization["FeatureSet"].as_str(),
            Some(feature_set.as_str()),
            "case {case}: the feature set read back is the invitation's, got {organization:?}"
        );
        let management = organization["MasterAccountId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            management.len() == 12 && management.chars().all(|digit| digit.is_ascii_digit()),
            "case {case}: expected a MasterAccountId matching ^\\d{{12}}$, got {organization:?}"
        );
        assert_ne!(
            management, account_id(),
            "case {case}: the account joined an organization ANOTHER account manages, got \
             {organization:?}"
        );
        assert_eq!(
            organization["MasterAccountArn"].as_str(),
            Some(
                format!(
                    "arn:aws:organizations::{management}:account/{organization_id}/{management}"
                )
                .as_str()
            ),
            "case {case}: the management account's ARN names that account and this \
             organization, got {organization:?}"
        );
        assert_eq!(
            organization["MasterAccountEmail"].as_str(),
            Some(format!("{management}@example.com").as_str()),
            "case {case}: the management account's email follows its account id, got \
             {organization:?}"
        );

        // The read is repeatable: the membership is state, not a one-shot answer.
        let again = call(&router, "DescribeOrganization", &json!({})).await;
        assert_eq!(
            again.body["Organization"], organization,
            "case {case}: a second read reports the same membership, got {:?}",
            again.body
        );

        // ...and the listing reports the handshake in the state the answer moved it to.
        let handshakes = listed(&router, &json!({}), &format!("{case}, after the accept")).await;
        assert_eq!(
            handshakes.len(),
            1,
            "case {case}: an answered handshake is still listed, got {handshakes:?}"
        );
        assert_eq!(
            handshakes[0]["State"].as_str(),
            Some(STATE_ACCEPTED),
            "case {case}: the listing reports the state the accept wrote, got {handshakes:?}"
        );
    }
}

/// The member account's way back out is its own `LeaveOrganization`, and the invitation it
/// already answered cannot be answered again: an invitation is answered once.
#[tokio::test]
async fn an_answered_invitation_is_not_answered_twice_and_the_account_can_leave() {
    let router = standalone_router();
    let handshake_id = pending_invitation(&router, "the invitation this case answers")
        .await["Id"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let accepted = accept(&router, &handshake_id).await;
    assert_eq!(
        accepted.status, 200,
        "setup AcceptHandshake: expected 200, got {} with {:?}",
        accepted.status, accepted.body
    );

    // Twice: a refusal is not a one-shot that a repeat turns into an answer.
    for round in 1..=2 {
        let answer = accept(&router, &handshake_id).await;
        assert_refused(
            &format!("a second accept of the same invitation, call {round}"),
            &answer,
            (
                409,
                "HandshakeAlreadyInStateException",
                HANDSHAKE_ALREADY_IN_STATE_MESSAGE,
            ),
        );
    }

    let left = call(&router, "LeaveOrganization", &json!({})).await;
    assert_eq!(
        left.status, 200,
        "a member account leaves the organization it joined, got {} with {:?}",
        left.status, left.body
    );
    assert_standalone("after the leave", &router).await;

    // The invitation stays answered, so the way back in is not a second accept of it.
    let answer = accept(&router, &handshake_id).await;
    assert_refused(
        "accepting the answered invitation again after leaving",
        &answer,
        (
            409,
            "HandshakeAlreadyInStateException",
            HANDSHAKE_ALREADY_IN_STATE_MESSAGE,
        ),
    );
}

/// An id that names no handshake this account received is not found — whichever
/// well-formed form it takes — and nothing it named was joined.
#[tokio::test]
async fn an_id_that_names_no_handshake_of_this_account_is_not_found() {
    let router = standalone_router();
    let known = pending_invitation(&router, "the invitation this account did receive").await;
    let known_id = known["Id"].as_str().unwrap_or_default().to_string();

    for unknown in unknown_handshake_ids() {
        assert_ne!(
            unknown, known_id,
            "case the suite's own fixtures: the unknown id must not be the one the account \
             received"
        );
        for round in 1..=2 {
            let answer = accept(&router, &unknown).await;
            assert_refused(
                &format!("AcceptHandshake({unknown}), call {round}"),
                &answer,
                (404, "HandshakeNotFoundException", HANDSHAKE_NOT_FOUND_MESSAGE),
            );
        }
        // ...and the refusal joined nothing.
        assert_standalone(&format!("AcceptHandshake({unknown})"), &router).await;
    }
}

/// A handshake this organization holds that is awaiting ANOTHER party's answer is refused
/// for the party: the account that SENT it is not the party that answers it.
#[tokio::test]
async fn a_handshake_awaiting_another_partys_answer_is_not_this_accounts_to_accept() {
    let router = mounted_router();
    let created = call(&router, "CreateOrganization", &json!({})).await;
    assert_eq!(
        created.status, 200,
        "setup CreateOrganization: expected 200, got {} with {:?}",
        created.status, created.body
    );
    let invited = call(
        &router,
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
    assert!(
        matches_id(
            &sent,
            HANDSHAKE_ID_PREFIX,
            HANDSHAKE_SUFFIX_MIN,
            HANDSHAKE_SUFFIX_MAX
        ),
        "setup: expected the sent handshake's id, got {sent:?}"
    );

    for round in 1..=2 {
        let answer = accept(&router, &sent).await;
        assert_refused(
            &format!("AcceptHandshake on a handshake this organization sent, call {round}"),
            &answer,
            (403, "AccessDeniedException", ACCESS_DENIED_MESSAGE),
        );
    }
}

/// An account that already belongs to an organization cannot join a second one: the accept
/// is refused with the reason the model names for exactly that constraint, and the
/// membership it already had is unchanged.
#[tokio::test]
async fn an_account_that_already_belongs_to_an_organization_joins_no_second_one() {
    let router = standalone_router();
    let handshake_id = pending_invitation(&router, "the invitation this case leaves unanswered")
        .await["Id"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let created = call(&router, "CreateOrganization", &json!({})).await;
    assert_eq!(
        created.status, 200,
        "setup CreateOrganization: expected 200, got {} with {:?}",
        created.status, created.body
    );
    let before = created.body["Organization"].clone();

    for round in 1..=2 {
        let answer = accept(&router, &handshake_id).await;
        assert_eq!(
            answer.status, 409,
            "case the management account accepts an invitation, call {round}: expected 409, \
             got {} with {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.is("HandshakeConstraintViolationException"),
            "case the management account accepts an invitation, call {round}: expected \
             HandshakeConstraintViolationException, got {:?} with {:?}",
            answer.error,
            answer.body
        );
        assert_eq!(
            answer.body["Reason"].as_str(),
            Some(ALREADY_IN_AN_ORGANIZATION_REASON),
            "case the management account accepts an invitation, call {round}: expected the \
             modelled reason, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.body["Message"].as_str(),
            Some(ALREADY_IN_AN_ORGANIZATION_MESSAGE),
            "case the management account accepts an invitation, call {round}: expected that \
             reason's own sentence, got {:?}",
            answer.body
        );
    }

    // The refusal changed nothing: the organization this account manages is the one it
    // created, and the invitation is still awaiting an answer.
    let read = call(&router, "DescribeOrganization", &json!({})).await;
    assert_eq!(
        read.body["Organization"], before,
        "the refused accept must leave the membership as it was, got {:?}",
        read.body
    );
    let handshakes = listed(&router, &json!({}), "after the refused accept").await;
    assert_eq!(
        handshakes[0]["State"].as_str(),
        Some(STATE_REQUESTED),
        "the refused accept must leave the invitation awaiting an answer, got {handshakes:?}"
    );

    // ...and once the account belongs to no organization again, the same invitation is
    // accepted: the constraint was about the membership, not about the invitation.
    let deleted = call(&router, "DeleteOrganization", &json!({})).await;
    assert_eq!(
        deleted.status, 200,
        "setup DeleteOrganization: expected 200, got {} with {:?}",
        deleted.status, deleted.body
    );
    let accepted = accept(&router, &handshake_id).await;
    assert_eq!(
        accepted.status, 200,
        "the invitation is accepted once the account belongs to no organization, got {} \
         with {:?}",
        accepted.status, accepted.body
    );
    let read = call(&router, "DescribeOrganization", &json!({})).await;
    assert_ne!(
        read.body["Organization"]["MasterAccountId"].as_str(),
        Some(account_id()),
        "the accept joined an organization another account manages, got {:?}",
        read.body
    );
}

/// The listing selects on the filter the request carries and pages over the sequence it
/// selected: every `ActionType` the model declares, each selector of `HandshakeFilter`, the
/// two together (refused), and the page bounds `MaxResults` publishes.
#[tokio::test]
async fn the_listing_selects_on_its_filter_and_pages_over_what_it_selected() {
    let router = standalone_router();
    let invitation = pending_invitation(&router, "the invitation the filters select over").await;
    let handshake_id = invitation["Id"].as_str().unwrap_or_default().to_string();

    // The model's own `ActionType` catalogue: the invitation's own action selects it, and
    // every other action selects nothing.
    for action in ACTION_TYPE_VALUES {
        let case = format!("Filter={{ActionType: {action}}}");
        let selected = listed(&router, &json!({ "Filter": { "ActionType": action } }), &case).await;
        let expected: Vec<&str> = if *action == ACTION_INVITE {
            vec![handshake_id.as_str()]
        } else {
            Vec::new()
        };
        let reported: Vec<&str> = selected
            .iter()
            .map(|handshake| handshake["Id"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            reported, expected,
            "case {case}: the filter selects the handshakes carrying that action, got \
             {selected:?}"
        );
    }

    // An invitation to join is no child of another handshake, so a filter naming a parent
    // selects nothing — including the invitation's own id as the parent.
    for parent in [handshake_id.as_str(), "h-abcdefgh"] {
        let case = format!("Filter={{ParentHandshakeId: {parent}}}");
        let selected = listed(
            &router,
            &json!({ "Filter": { "ParentHandshakeId": parent } }),
            &case,
        )
        .await;
        assert!(
            selected.is_empty(),
            "case {case}: an invitation to join has no parent handshake, got {selected:?}"
        );
    }

    // The two selectors together are refused: "If you specify ActionType, you cannot also
    // specify ParentHandshakeId".
    let answer = call(
        &router,
        "ListHandshakesForAccount",
        &json!({ "Filter": { "ActionType": ACTION_INVITE, "ParentHandshakeId": handshake_id } }),
    )
    .await;
    assert_eq!(
        answer.status, 400,
        "case a filter carrying both selectors: expected 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.is("InvalidInputException"),
        "case a filter carrying both selectors: expected InvalidInputException, got {:?} \
         with {:?}",
        answer.error,
        answer.body
    );
    assert_eq!(
        (
            answer.body["Reason"].as_str(),
            answer.body["Message"].as_str()
        ),
        (
            Some(MAX_FILTER_LIMIT_EXCEEDED_REASON),
            Some(MAX_FILTER_LIMIT_EXCEEDED_MESSAGE)
        ),
        "case a filter carrying both selectors: expected the modelled reason and its own \
         sentence, got {:?}",
        answer.body
    );

    // Every page bound `MaxResults` publishes, plus the request that names none: one
    // handshake is one page, and the last page hands back no cursor.
    let bounds: Vec<Value> = vec![
        json!({}),
        json!({ "MaxResults": 1 }),
        json!({ "MaxResults": MAX_PAGE_SIZE }),
    ];
    for request in bounds {
        let case = format!("ListHandshakesForAccount{request}");
        let answer = call(&router, "ListHandshakesForAccount", &request).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["Handshakes"]
                .as_array()
                .map(|page| page.len())
                .unwrap_or_default(),
            1,
            "case {case}: the account's one invitation fits on every published page bound, \
             got {:?}",
            answer.body
        );
        assert!(
            answer.body["NextToken"].is_null(),
            "case {case}: the last page hands back no cursor, got {:?}",
            answer.body
        );
    }

    // A cursor this service did not mint is refused rather than served as an empty page.
    let answer = call(
        &router,
        "ListHandshakesForAccount",
        &json!({ "NextToken": "not-a-token-this-service-minted" }),
    )
    .await;
    assert_eq!(
        answer.status, 400,
        "case an unmintable NextToken: expected 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.is("InvalidInputException"),
        "case an unmintable NextToken: expected InvalidInputException, got {:?} with {:?}",
        answer.error,
        answer.body
    );
}
