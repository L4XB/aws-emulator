// SPDX-License-Identifier: CC0-1.0

//! Which calls a connector's `ConnectorStatus` holds a caller to, and which ones report it
//! whatever status it is in.
//!
//! The rule these cases assert, over a table rather than one recorded request: a status
//! precondition belongs to the ONE operation whose own recorded behaviour states it, over the
//! status set that operation states it over — it is not a property of the record that every
//! call touching it inherits. Three preconditions exist over one connector, and they are
//! different:
//!
//! * minting a challenge password under it needs it SERVING, so every other status is refused
//!   with the not-active clause;
//! * listing its challenge metadata is refused in the one terminal status a creation that did
//!   not come up lands in — and served while it is still creating or being torn down — with the
//!   clause naming the state the record is in;
//! * changing its tags is refused only once its teardown has been accepted.
//!
//! Every other reader — `GetConnector`, `ListConnectors`, `ListTagsForResource` and
//! `GetChallengeMetadata`, all `@readonly` (smithy_query operation=GetConnector,
//! operation=ListChallengeMetadata) — consults no status at all and reports the record in every
//! status this service reports one in, `ConnectorStatusReason` ("Information about why connector
//! creation failed, if status is FAILED") included. So the one refusal and the sibling reports
//! over the SAME connector are both correct, and the two refusal clauses are two preconditions
//! under one sentence scaffold rather than one precondition worded twice.
//!
//! The rows differ along what the rule generalises over: which status the connector is in, HOW
//! it came to be in it (two different reasons reach the terminal one), and how many challenges
//! its record holds (none, one, several) — and a served page is checked against the set the row
//! minted, so an empty page is only accepted where the record really holds nothing.

use std::collections::BTreeSet;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, label, new_router, Answer};
use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep as scep;

/// The Region every call in this suite is addressed at and signed for — not the emulator
/// default, so nothing passes by a hardcoded default.
const REGION: &str = "eu-west-2";

/// Another Region, whose private CAs no connector of `REGION` resolves.
const OTHER_REGION: &str = "us-east-1";

/// The account id every generated emulator presents, which is the account a connector can reach
/// a private CA in.
const ACCOUNT: &str = "000000000000";

/// Another account, whose private CAs nothing grants this connector the use of.
const OTHER_ACCOUNT: &str = "123456789012";

/// This service's status vocabulary, named from its own constants so no case can drift off
/// them.
const STATUS_CREATING: &str = scep::state::STATUS_CREATING;
/// The status a connector that came up serves in.
const STATUS_ACTIVE: &str = scep::state::STATUS_ACTIVE;
/// The status a connector carries while its teardown runs.
const STATUS_DELETING: &str = scep::state::STATUS_DELETING;
/// The terminal status a creation that did not come up lands in.
const STATUS_FAILED: &str = scep::state::STATUS_FAILED;

/// The `ValidationExceptionReason` every refusal over the status a record is in carries
/// (smithy_query shape=ValidationExceptionReason).
const REASON_INVALID_STATE: &str = scep::state::REASON_INVALID_STATE;

/// The `ConnectorStatusReason` a connector whose CA sits in an account nothing grants it the
/// use of settles with.
const REASON_ACCESS_DENIED: &str = scep::state::REASON_PRIVATECA_ACCESS_DENIED;

/// The one a connector whose CA no read of its endpoint reaches settles with.
const REASON_CA_NOT_FOUND: &str = scep::state::REASON_PRIVATECA_RESOURCE_NOT_FOUND;

/// The opening every precondition refusal of this service shares, spelled here as the recorded
/// wire text rather than read back out of the implementation.
const PRECONDITION_PREFIX: &str = "Validation error detected: ";

/// The status a served `TagResource` answers, from the model (smithy_query operation=TagResource
/// — `http.code` 204, an empty body).
const TAG_WRITE_SUCCESS: u16 = 204;

/// A private-CA ARN of exactly the form `CertificateAuthorityArn`'s own pattern requires.
fn ca_arn(region: &str, account: &str, id: &str) -> String {
    format!("arn:aws:acm-pca:{region}:{account}:certificate-authority/{id}")
}

/// The sentence a call that needs a resource IN SERVICE is refused with, as AWS words it.
fn not_active_message(resource_arn: &str) -> String {
    format!("{PRECONDITION_PREFIX}Resource(s) are not active: {resource_arn}.")
}

/// The sentence a call that cannot be served from the state a record is in is refused with, as
/// AWS words it: the clause names that state.
fn cannot_be_in_state_message(status: &str, resource_arn: &str) -> String {
    format!("{PRECONDITION_PREFIX}Resource cannot be in state {status}: {resource_arn}.")
}

async fn create_connector(router: &MultiServiceRouter, authority: &str) -> Answer {
    harness::call(
        router,
        REGION,
        "POST",
        "/connectors",
        Some(json!({ "CertificateAuthorityArn": authority })),
    )
    .await
}

async fn get_connector(router: &MultiServiceRouter, arn: &str) -> Answer {
    harness::call(
        router,
        REGION,
        "GET",
        &format!("/connectors/{}", label(arn)),
        None,
    )
    .await
}

async fn delete_connector(router: &MultiServiceRouter, arn: &str) -> Answer {
    harness::call(
        router,
        REGION,
        "DELETE",
        &format!("/connectors/{}", label(arn)),
        None,
    )
    .await
}

async fn create_challenge(router: &MultiServiceRouter, connector_arn: &str) -> Answer {
    harness::call(
        router,
        REGION,
        "POST",
        "/challenges",
        Some(json!({ "ConnectorArn": connector_arn })),
    )
    .await
}

async fn list_challenge_metadata(router: &MultiServiceRouter, connector_arn: &str) -> Answer {
    harness::call(
        router,
        REGION,
        "GET",
        &format!("/challengeMetadata?ConnectorArn={}", label(connector_arn)),
        None,
    )
    .await
}

async fn get_challenge_metadata(router: &MultiServiceRouter, challenge_arn: &str) -> Answer {
    harness::call(
        router,
        REGION,
        "GET",
        &format!("/challengeMetadata/{}", label(challenge_arn)),
        None,
    )
    .await
}

async fn list_tags(router: &MultiServiceRouter, arn: &str) -> Answer {
    harness::call(
        router,
        REGION,
        "GET",
        &format!("/tags/{}", label(arn)),
        None,
    )
    .await
}

async fn tag_resource(router: &MultiServiceRouter, arn: &str, tags: serde_json::Value) -> Answer {
    harness::call(
        router,
        REGION,
        "POST",
        &format!("/tags/{}", label(arn)),
        Some(json!({ "Tags": tags })),
    )
    .await
}

/// How a row brings its connector into the status it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fixture {
    /// The clock still owes the connector the status its creation lands in.
    Creating,
    /// Its creation came up.
    Active,
    /// Its teardown has been accepted and has not completed.
    Deleting,
    /// Its creation did not come up: the CA it named sits in another account, which nothing
    /// grants it the use of.
    FailedForeignAccount,
    /// The same terminal status reached the other way: the CA it named sits in another Region,
    /// so no read of this endpoint reaches it.
    FailedForeignRegion,
}

/// One row: a connector in one status, holding a stated number of challenges.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    fixture: Fixture,
    /// The `ConnectorStatus` this service must report the connector in — asked for, never
    /// assumed from how the row built it.
    status: &'static str,
    /// The `ConnectorStatusReason` it must report beside that status, if any.
    status_reason: Option<&'static str>,
    /// How many challenges the record holds by the time the row's calls are made. Only a
    /// connector that came up can mint one, so every other fixture holds none.
    challenges: usize,
}

/// The table every case below is driven over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a connector the clock still owes its status",
            fixture: Fixture::Creating,
            status: STATUS_CREATING,
            status_reason: None,
            challenges: 0,
        },
        Row {
            case: "a connector that came up and minted nothing",
            fixture: Fixture::Active,
            status: STATUS_ACTIVE,
            status_reason: None,
            challenges: 0,
        },
        Row {
            case: "a connector that came up holding one challenge",
            fixture: Fixture::Active,
            status: STATUS_ACTIVE,
            status_reason: None,
            challenges: 1,
        },
        Row {
            case: "a connector that came up holding several challenges",
            fixture: Fixture::Active,
            status: STATUS_ACTIVE,
            status_reason: None,
            challenges: 3,
        },
        Row {
            case: "a connector under teardown that minted nothing",
            fixture: Fixture::Deleting,
            status: STATUS_DELETING,
            status_reason: None,
            challenges: 0,
        },
        Row {
            case: "a connector under teardown still holding what it minted",
            fixture: Fixture::Deleting,
            status: STATUS_DELETING,
            status_reason: None,
            challenges: 2,
        },
        Row {
            case: "a connector whose creation did not come up for want of permission",
            fixture: Fixture::FailedForeignAccount,
            status: STATUS_FAILED,
            status_reason: Some(REASON_ACCESS_DENIED),
            challenges: 0,
        },
        Row {
            case: "a connector whose creation did not come up for want of a reachable CA",
            fixture: Fixture::FailedForeignRegion,
            status: STATUS_FAILED,
            status_reason: Some(REASON_CA_NOT_FOUND),
            challenges: 0,
        },
    ]
}

/// Stand the row's connector up and answer its ARN beside the challenge ARNs its record holds.
///
/// No case sleeps out or races a transition span: the transition the clock owes is moved to
/// where the row needs it, through the service's own state.
async fn stand_up(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    row: Row,
) -> (String, BTreeSet<String>) {
    let case = row.case;
    let authority = match row.fixture {
        Fixture::FailedForeignAccount => ca_arn(
            REGION,
            OTHER_ACCOUNT,
            "99999999-8888-7777-6666-555544443333",
        ),
        Fixture::FailedForeignRegion => ca_arn(
            OTHER_REGION,
            ACCOUNT,
            "0123456f-89ab-cdef-0123-456789abcdef",
        ),
        _ => ca_arn(REGION, ACCOUNT, "11111111-2222-3333-4444-555555555555"),
    };
    let created = create_connector(router, &authority).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: expected 202 from CreateConnector, got {} / {:?}",
        created.status, created.body
    );
    let arn = created.text("ConnectorArn");

    let mut minted = BTreeSet::new();
    match row.fixture {
        Fixture::Creating => harness::hold_pending(engine, &arn),
        Fixture::FailedForeignAccount | Fixture::FailedForeignRegion => {
            harness::release_pending(engine, &arn)
        }
        Fixture::Active | Fixture::Deleting => {
            harness::release_pending(engine, &arn);
            for position in 0..row.challenges {
                let answer = create_challenge(router, &arn).await;
                assert_eq!(
                    answer.status, 202,
                    "case {case:?}: expected 202 from CreateChallenge #{position}, got {} / {:?}",
                    answer.status, answer.body
                );
                minted.insert(
                    answer
                        .challenge("Arn")
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: expected a challenge Arn in {:?}", answer.body)
                        })
                        .to_string(),
                );
            }
            if row.fixture == Fixture::Deleting {
                let accepted = delete_connector(router, &arn).await;
                assert_eq!(
                    accepted.status, 202,
                    "case {case:?}: expected 202 from DeleteConnector, got {} / {:?}",
                    accepted.status, accepted.body
                );
                // From here the row is about the teardown window, so pin it.
                harness::hold_pending(engine, &arn);
            }
        }
    }
    assert_eq!(
        minted.len(),
        row.challenges,
        "case {case:?}: the row must hold {} challenges, it minted {minted:?}",
        row.challenges
    );

    // What this service itself reports: every assertion below rests on that answer rather than
    // on how the row brought the connector about.
    let reported = get_connector(router, &arn).await;
    assert_eq!(
        (
            reported.connector("Status"),
            reported.connector("StatusReason")
        ),
        (
            &json!(row.status),
            &row.status_reason
                .map_or(serde_json::Value::Null, |reason| json!(reason))
        ),
        "case {case:?}: expected the connector to report {} / {:?}, got {:?}",
        row.status,
        row.status_reason,
        reported.body
    );
    (arn, minted)
}

/// The `Arn` of every entry of a listing member.
fn arns_of(answer: &Answer, member: &str, case: &str) -> BTreeSet<String> {
    answer.body[member]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a `{member}` array in {:?}",
                answer.body
            )
        })
        .iter()
        .map(|entry| {
            entry["Arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected an `Arn` in {entry:?}"))
                .to_string()
        })
        .collect()
}

/// The challenge listing is refused for the ONE terminal status, with the clause naming that
/// state, and served for every other status the connector is reported in — where its page is
/// the set the record holds.
#[tokio::test]
async fn the_challenge_listing_is_refused_only_for_the_terminal_status() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = new_router();
        let (arn, minted) = stand_up(&router, &engine, row).await;

        let page = list_challenge_metadata(&router, &arn).await;
        if row.status == STATUS_FAILED {
            assert_eq!(
                (page.status, page.error_type.as_str()),
                (400, "ValidationException"),
                "case {case:?}: the listing over a connector in {STATUS_FAILED} is refused 400 \
                 ValidationException, got {} / {:?}",
                page.status,
                page.body
            );
            assert_eq!(
                page.message(),
                cannot_be_in_state_message(STATUS_FAILED, &arn),
                "case {case:?}: expected the clause naming the state the record is in, got {:?}",
                page.message()
            );
            assert_eq!(
                page.body["Reason"],
                json!(REASON_INVALID_STATE),
                "case {case:?}: expected Reason {REASON_INVALID_STATE:?}, got {:?}",
                page.body
            );
            assert!(
                page.body.get("Challenges").is_none(),
                "case {case:?}: a refusal carries no page, got {:?}",
                page.body
            );
            continue;
        }

        assert_eq!(
            (page.status, page.error_type.as_str()),
            (200, ""),
            "case {case:?}: the listing over a connector in {} is served, got {} / {:?}",
            row.status,
            page.status,
            page.body
        );
        assert_eq!(
            arns_of(&page, "Challenges", case),
            minted,
            "case {case:?}: expected the page to carry the {} challenges the record holds, got \
             {:?}",
            row.challenges,
            page.body
        );
        assert!(
            page.body["NextToken"].is_null(),
            "case {case:?}: a page carrying every challenge ends the cursor, got {:?}",
            page.body
        );

        // Each of those challenges is readable on its own through the same endpoint, whatever
        // status the connector that owns it is in.
        for challenge in &minted {
            let metadata = get_challenge_metadata(&router, challenge).await;
            assert_eq!(
                (metadata.status, metadata.error_type.as_str()),
                (200, ""),
                "case {case:?}: GetChallengeMetadata must report {challenge:?}, got {} / {:?}",
                metadata.status,
                metadata.body
            );
        }
    }
}

/// The readers that merely REPORT a connector apply no status precondition at all: every one of
/// them serves the connector in every status, including the terminal one whose challenge
/// listing is refused.
#[tokio::test]
async fn the_reporting_operations_serve_a_connector_in_every_status() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = new_router();
        let (arn, _minted) = stand_up(&router, &engine, row).await;

        // The single read — already asked for inside the fixture — and the Region's listing
        // must agree about the record, whatever status it is in.
        let read = get_connector(&router, &arn).await;
        assert_eq!(
            (read.status, read.error_type.as_str()),
            (200, ""),
            "case {case:?}: GetConnector reports a connector in {}, got {} / {:?}",
            row.status,
            read.status,
            read.body
        );

        let listed = harness::call(&router, REGION, "GET", "/connectors", None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200 from ListConnectors, got {} / {:?}",
            listed.status, listed.body
        );
        assert!(
            arns_of(&listed, "Connectors", case).contains(&arn),
            "case {case:?}: ListConnectors must carry the connector it reports in {}, got {:?}",
            row.status,
            listed.body
        );
        let summary = listed.body["Connectors"]
            .as_array()
            .and_then(|entries| {
                entries
                    .iter()
                    .find(|entry| entry["Arn"] == json!(arn.clone()))
            })
            .unwrap_or_else(|| panic!("case {case:?}: the listing carries the row's connector"))
            .clone();
        assert_eq!(
            (&summary["Status"], &summary["StatusReason"]),
            (read.connector("Status"), read.connector("StatusReason")),
            "case {case:?}: ListConnectors must report what GetConnector does, got {summary:?} \
             against {:?}",
            read.body
        );

        // Its tags are resolved whatever status it is in.
        let tags = list_tags(&router, &arn).await;
        assert_eq!(
            tags.status, 200,
            "case {case:?}: expected 200 from ListTagsForResource, got {} / {:?}",
            tags.status, tags.body
        );
    }
}

/// The three preconditions over one connector are three clauses under ONE scaffold, each over
/// its own status set — so a caller reads one opening whichever call its status refused, and
/// the calls that report it are refused nothing.
#[tokio::test]
async fn each_precondition_over_one_connector_states_its_own_clause() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = new_router();
        let (arn, _minted) = stand_up(&router, &engine, row).await;

        // Minting needs the connector SERVING: refused in every other status, with the
        // not-active clause.
        let minting = create_challenge(&router, &arn).await;
        if row.status == STATUS_ACTIVE {
            assert_eq!(
                (minting.status, minting.error_type.as_str()),
                (202, ""),
                "case {case:?}: a connector in {STATUS_ACTIVE} mints a challenge, got {} / {:?}",
                minting.status,
                minting.body
            );
        } else {
            assert_eq!(
                (minting.status, minting.error_type.as_str()),
                (400, "ValidationException"),
                "case {case:?}: minting under a connector in {} is refused 400 \
                 ValidationException, got {} / {:?}",
                row.status,
                minting.status,
                minting.body
            );
            assert_eq!(
                minting.message(),
                not_active_message(&arn),
                "case {case:?}: expected the not-active clause, got {:?}",
                minting.message()
            );
            assert_eq!(
                minting.body["Reason"],
                json!(REASON_INVALID_STATE),
                "case {case:?}: expected Reason {REASON_INVALID_STATE:?}, got {:?}",
                minting.body
            );
        }

        // A tag write is refused only once the teardown has been accepted, which is a third
        // status set again — so a connector in the terminal status still takes a tag.
        let written = tag_resource(&router, &arn, json!({ "owner": "platform" })).await;
        let expected_tag_status = if row.status == STATUS_DELETING {
            400
        } else {
            TAG_WRITE_SUCCESS
        };
        assert_eq!(
            written.status, expected_tag_status,
            "case {case:?}: a tag write onto a connector in {} answers {expected_tag_status}, \
             got {} / {:?}",
            row.status, written.status, written.body
        );

        // Whichever of them refused the call, the sentence opens the one way.
        let listing = list_challenge_metadata(&router, &arn).await;
        for (operation, answer) in [
            ("CreateChallenge", &minting),
            ("TagResource", &written),
            ("ListChallengeMetadata", &listing),
        ] {
            if answer.status < 400 {
                continue;
            }
            assert!(
                answer.message().starts_with(PRECONDITION_PREFIX)
                    && answer.message().ends_with('.'),
                "case {case:?}: {operation}'s refusal must state its clause under the one \
                 scaffold, got {:?}",
                answer.message()
            );
            assert!(
                answer.message().contains(&arn),
                "case {case:?}: {operation}'s refusal names the connector it was refused over, \
                 got {:?}",
                answer.message()
            );
        }
    }
}
