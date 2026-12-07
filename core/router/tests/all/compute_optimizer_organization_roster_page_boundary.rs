// SPDX-License-Identifier: CC0-1.0

//! Paging `GetEnrollmentStatusesForOrganization` ACROSS a change to the organization AWS
//! Organizations records, driven over the wire of the assembled emulator.
//!
//! RULE: a paginated reader whose selected sequence is re-derived on every call from another
//! service's live records, in the order of a key those records are identified by, resumes AFTER
//! the record its `nextToken` names rather than at a POSITION in that sequence — so every record
//! the selection holds past that key is reported exactly once, whatever joined or left between
//! two pages of one walk, and a token the reader minted stays resumable.
//!
//! A position cannot carry that: the sequence is rebuilt per call, so a record leaving it shifts
//! every later position down and the next page steps over a record the walk never reported,
//! while one joining ahead of the cursor shifts them up and the next page repeats one — and a
//! selection that has shrunk past the position leaves the service refusing the very token it
//! minted.
//!
//! Only a cross-service suite can drive it: WHICH accounts an organization holds is AWS
//! Organizations' own record and no operation of Compute Optimizer creates one, so both services
//! are mounted on ONE engine exactly as `core/router/src/lib.rs` mounts them, the organization is
//! created over AWS Organizations' own `CreateOrganization`, and an account leaves it through
//! that service's own `RemoveAccountFromOrganization`. An account JOINS by a record written into
//! that service's store the way it writes one, because its `CreateAccount` still answers 501
//! (its own stub issue) — the roster is read, and changed, only in the service that owns it.
//!
//! The rows span what the rule generalises over: WHERE in the account-id order the change falls
//! (ahead of the whole sequence, between the account the page stopped at and the next, past the
//! end, at the account already reported, at the one the next page would report, the whole
//! remainder, and both a join and a departure at once), with the unchanged roster as the control.
//!
//! Nothing here waits for a span: the organization is read when the request asks for it, so each
//! step observes the roster as it stands at that instant.

use std::sync::Arc;

use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;

/// The Region every request below is signed for: the SigV4 credential scope is what routes a
/// request and names the regional endpoint it addressed.
const REGION: &str = "us-east-1";

/// The one account this emulator presents, which is the organization's management account here —
/// its own enrollment is `GetEnrollmentStatus`'s row, never one of the member rows this reader
/// reports.
const MANAGEMENT_ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The member accounts the walk below starts over, in the order their ids sort — which is the
/// order this reader reports and pages them in. Their ids leave a gap ahead of, between and past
/// them, so an account can join at each of those places.
const MEMBERS: &[&str] = &["200000000002", "200000000004", "200000000006"];

/// One row of the table: what happens to the organization between the first page of a walk and
/// the pages that resume it.
struct Change {
    /// What this row varies, for the assertion messages.
    case: &'static str,
    /// The accounts the organization GAINS before the walk is resumed.
    joins: &'static [&'static str],
    /// The accounts it LOSES before the walk is resumed.
    leaves: &'static [&'static str],
}

/// The roster changes the rule generalises over, differing in WHERE in the account-id order the
/// change falls — which is what moves the positions of the rows a resumed page would otherwise
/// be read off. The control row changes nothing.
fn changes() -> Vec<Change> {
    vec![
        Change {
            case: "the organization is unchanged",
            joins: &[],
            leaves: &[],
        },
        Change {
            case: "an account joins ahead of the whole sequence",
            joins: &["200000000001"],
            leaves: &[],
        },
        Change {
            case: "an account joins between the account reported and the next",
            joins: &["200000000003"],
            leaves: &[],
        },
        Change {
            case: "an account joins past the end of the sequence",
            joins: &["200000000009"],
            leaves: &[],
        },
        Change {
            case: "the account the first page reported leaves",
            joins: &[],
            leaves: &["200000000002"],
        },
        Change {
            case: "the account the next page would report leaves",
            joins: &[],
            leaves: &["200000000004"],
        },
        Change {
            case: "everything after the first page leaves",
            joins: &[],
            leaves: &["200000000004", "200000000006"],
        },
        Change {
            case: "one account joins ahead while the one reported leaves",
            joins: &["200000000001"],
            leaves: &["200000000002"],
        },
    ]
}

/// A walk of the organization's enrollment statuses resumes AFTER the member account its page
/// stopped at, so a roster AWS Organizations changes mid-walk neither repeats an account the walk
/// has reported nor steps over one it has not — and the token the walk minted is still honoured.
#[tokio::test]
async fn a_resumed_walk_reports_the_member_accounts_after_the_one_its_page_stopped_at() {
    for change in changes() {
        let case = change.case;
        let (router, engine) = organization_emulator().await;

        let first = read(&router, case, json!({"maxResults": 1})).await;
        let boundary = MEMBERS[0];
        assert_eq!(
            reported_ids(&first),
            vec![boundary.to_string()],
            "case {case:?}: expected the first page to report {boundary}, got {first}"
        );
        let token = first["nextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a one-account page of a longer walk mints a token, got {first}")
            })
            .to_string();

        record_member_accounts(&engine, change.joins);
        for account_id in change.leaves {
            remove_account(&router, case, account_id).await;
        }

        // The rule's answer, computed from the roster as it NOW stands rather than written out:
        // the member accounts the organization holds whose ids sort after the account the first
        // page stopped at, in account-id order.
        let expected: Vec<String> = member_accounts(&engine)
            .into_iter()
            .filter(|held| held.as_str() > boundary)
            .collect();
        let mut walked: Vec<String> = Vec::new();
        let mut next = Some(token);
        for _ in 0..expected.len() + 2 {
            let Some(token) = next else {
                break;
            };
            let body = read(&router, case, json!({"maxResults": 1, "nextToken": token})).await;
            walked.extend(reported_ids(&body));
            next = body["nextToken"].as_str().map(ToString::to_string);
        }
        assert!(
            next.is_none(),
            "case {case:?}: the resumed walk must finish, reached {walked:?}"
        );
        assert_eq!(
            walked, expected,
            "case {case:?}: expected the resumed walk to report {expected:?}, got {walked:?}"
        );
        assert!(
            !walked.contains(&boundary.to_string()),
            "case {case:?}: the resumed walk must not report {boundary} a second time, got \
             {walked:?}"
        );
    }
}

/// The `accountId` of every row of a response, in the order reported.
fn reported_ids(body: &Value) -> Vec<String> {
    body["accountEnrollmentStatuses"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a list of accountEnrollmentStatuses, got {body}"))
        .iter()
        .map(|row| {
            row["accountId"]
                .as_str()
                .unwrap_or_else(|| panic!("expected every row to carry an accountId, got {row}"))
                .to_string()
        })
        .collect()
}

/// Read one page of the organization's enrollment statuses, asserting the call was accepted — a
/// token this walk minted is honoured however the roster moved under it.
async fn read(router: &MultiServiceRouter, case: &str, request: Value) -> Value {
    let (status, body) = call(router, "GetEnrollmentStatusesForOrganization", request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {request}, got {status}: {body}"
    );
    body
}

/// Compute Optimizer and AWS Organizations on ONE engine, with the organization this account
/// manages created over AWS Organizations' own wire and [`MEMBERS`] recorded as its accounts.
async fn organization_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These callers sign nothing, so they must not be refused for it; the credential scope on
    // each request is what routes it and names its Region.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_computeoptimizer_computeoptimizerservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );

    let (status, body) = call_organizations(&router, "CreateOrganization", json!({})).await;
    assert_eq!(
        status, 200,
        "creating the organization: expected 200, got {status}: {body}"
    );
    record_member_accounts(&engine, MEMBERS);
    (router, engine)
}

/// Record `account_ids` as accounts of the organization, the way AWS Organizations writes one:
/// an account record plus a hierarchy edge under the root. Written into that service's own store
/// because its `CreateAccount` answers 501; the roster is still only ever changed in the service
/// that owns it.
fn record_member_accounts(engine: &Arc<engine::InMemoryEngine>, account_ids: &[&str]) {
    let state = organizations::service_state(&**engine)
        .expect("the engine bears the AWS Organizations store");
    let mut store = state.lock();
    let organization_id = store
        .organization
        .as_ref()
        .expect("the organization was created over the wire first")
        .id
        .clone();
    let root_id = store
        .root()
        .expect("the created organization has one root")
        .id
        .clone();
    for account_id in account_ids {
        store.accounts.insert(
            (*account_id).to_string(),
            organizations::AccountRecord {
                arn: engine::emulator_arn(
                    organizations::ARN_SERVICE,
                    organizations::ARN_REGION,
                    &format!("account/{organization_id}/{account_id}"),
                ),
                id: (*account_id).to_string(),
                email: format!("{account_id}@example.com"),
                name: format!("Member account {account_id}"),
                status: organizations::ACCOUNT_STATUS_ACTIVE.to_string(),
                joined_method: organizations::ACCOUNT_JOINED_METHOD_CREATED.to_string(),
                joined_timestamp: DateTime::from(::std::time::SystemTime::now()),
            },
        );
        store
            .children
            .entry(root_id.clone())
            .or_default()
            .push(organizations::ChildRef {
                id: (*account_id).to_string(),
                child_type: organizations::CHILD_TYPE_ACCOUNT.to_string(),
            });
    }
}

/// Take `account_id` out of the organization, over AWS Organizations' own
/// `RemoveAccountFromOrganization`: that service owns the roster, so an account leaves through it.
async fn remove_account(router: &MultiServiceRouter, case: &str, account_id: &str) {
    let (status, body) = call_organizations(
        router,
        "RemoveAccountFromOrganization",
        json!({"AccountId": account_id}),
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: removing {account_id} from the organization: expected 2xx, got {status}: \
         {body}"
    );
}

/// The member accounts AWS Organizations now holds for the organization, in account-id order:
/// the record this reader is answered against, minus the management account, whose enrollment is
/// its own row elsewhere.
fn member_accounts(engine: &Arc<engine::InMemoryEngine>) -> Vec<String> {
    let state = organizations::service_state(&**engine)
        .expect("the engine bears the AWS Organizations store");
    let held: Vec<String> = state
        .lock()
        .accounts
        .keys()
        .filter(|account_id| account_id.as_str() != MANAGEMENT_ACCOUNT)
        .cloned()
        .collect();
    held
}

/// Call one Compute Optimizer operation, answering the HTTP status and the parsed JSON body.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("compute-optimizer.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("ComputeOptimizerService.{operation}"))
        .header("authorization", credential_scope("compute-optimizer"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, parse(response.body()))
}

/// Call one AWS Organizations operation (`awsJson1_1`), answering the HTTP status and the parsed
/// JSON body.
async fn call_organizations(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("organizations.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSOrganizationsV20161128.{operation}"),
        )
        .header("authorization", credential_scope("organizations"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, parse(response.body()))
}

/// The SigV4 credential scope that routes a request to `signing_name` at [`REGION`]: the scope is
/// what names the service and the regional endpoint a request addressed.
fn credential_scope(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=not-verified"
    )
}

/// The parsed body of an answer, or `Null` for one that carries none.
fn parse(body: &[u8]) -> Value {
    if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body).unwrap_or(Value::Null)
    }
}
