// SPDX-License-Identifier: CC0-1.0

//! WHO MAY REMOVE a parameter, or the labels on one of its versions: every Parameter Store
//! call that CHANGES a parameter is decided against the documents in force on the calling
//! principal before this service resolves or removes anything.
//!
//! RULE under test: **a signed call is settled at the IAM layer before the service touches the
//! store, against the action the OPERATION ITSELF is performed under (`ssm:<OperationName>`,
//! so a batch call is not covered by a grant of its single-resource sibling) on the ARN of
//! each parameter the request names — an explicit `Deny` that matches refuses the call
//! whatever any grant says, and a call no readable document allows is refused too; either
//! refusal is `AccessDeniedException` (HTTP 400) naming the principal, that action, that
//! resource and the rule that withheld the grant, and leaves the parameter and its versions
//! exactly as they were.**
//!
//! Why it matters beyond the refusal itself: a `Deny` is the only hard boundary an identity
//! policy has, so a client that protects a parameter by denying its deletion must not have
//! that parameter removed — and removal is not recoverable by retrying. The same goes for the
//! action half: an emulator that serves a bulk delete to a principal holding only the
//! single-parameter grant reports data destroyed where AWS refuses it, and a client that
//! separates the two actions on purpose never learns that its policy does nothing.
//!
//! Every case goes through the front door: `AmazonSSM.<Operation>` over `awsJson1_1`, signed
//! with the access key id of the principal under test, with the roles and their inline
//! policies made through IAM's own `awsQuery` operations and the sessions minted by STS's
//! `AssumeRole`.
//!
//! The rows differ along what the rule generalises over: WHICH changing call is made (the
//! single delete, the batch delete, the label write and the label release — the four
//! operations that change a parameter outside the write), the KIND of principal (the
//! account's own published credential and assumed-role sessions), what the policy says
//! (nothing, every action of this service, the actions scoped to the hierarchy addressed, the
//! same actions on ANOTHER parameter, and an explicit deny on top of a grant of everything),
//! WHICH action a grant names (the single delete's, the batch delete's, both) and how many
//! names one batch carries.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::identity_refusal::{not_authorized, ssm_action, Decided};
use crate::just_in_time_node_access::{assumed_role, call_as, emulator, Principal};
use crate::parameter_store::{call, error_code, error_message, ACCOUNT, REGION};

/// The access key id the account's own published credential presents — the caller this
/// decision cannot bound, which is what every setup call is signed with.
const ACCOUNT_KEY: &str = "AKIDTEST";

/// The value every seeded parameter holds: what a refused call must have left behind.
const HELD: &str = "held";

/// The label every label row addresses.
const LABEL: &str = "stable";

/// The ARN of the parameter (or hierarchy) `name`, as the resource an IAM statement names it
/// by: a hierarchical name keeps its whole path after the `parameter/` prefix
/// (`Parameter$ARN`).
fn parameter_arn(name: &str) -> String {
    format!("arn:aws:ssm:{REGION}:{ACCOUNT}:parameter{name}")
}

/// Write `name` with the account's own credential, so the state each row is decided against
/// is there whatever the row's policy says.
async fn seed(router: &MultiServiceRouter, name: &str) {
    let (status, body) = call(
        router,
        "PutParameter",
        &json!({ "Name": name, "Value": HELD, "Type": "String", "Overwrite": true }),
    )
    .await;
    assert_eq!(
        status, 200,
        "seeding {name:?}: expected PutParameter to succeed, got {status} {body}"
    );
}

/// Attach [`LABEL`] to the newest version of `name`, with the account's own credential — what
/// a label RELEASE has to find attached.
async fn seed_label(router: &MultiServiceRouter, name: &str) {
    let (status, body) = call(
        router,
        "LabelParameterVersion",
        &json!({ "Name": name, "Labels": [LABEL] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "seeding the label of {name:?}: expected LabelParameterVersion to succeed, got {status} \
         {body}"
    );
}

/// The value `name` holds now, read with the account's own credential, or `None` when the
/// store holds no parameter of that name — how a refused delete is shown to have removed
/// nothing.
async fn held_value(router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (status, body) = call(router, "GetParameter", &json!({ "Name": name })).await;
    (status == 200)
        .then(|| {
            body["Parameter"]["Value"]
                .as_str()
                .map(std::string::ToString::to_string)
        })
        .flatten()
}

/// One changing call under test: the operation and whether it removes the parameter when it
/// is served.
struct Change {
    case: &'static str,
    operation: &'static str,
    removes: bool,
}

/// The four calls that change a parameter outside the write.
fn changes() -> Vec<Change> {
    vec![
        Change {
            case: "the single delete",
            operation: "DeleteParameter",
            removes: true,
        },
        Change {
            case: "the batch delete",
            operation: "DeleteParameters",
            removes: true,
        },
        Change {
            case: "the label write",
            operation: "LabelParameterVersion",
            removes: false,
        },
        Change {
            case: "the label release",
            operation: "UnlabelParameterVersion",
            removes: false,
        },
    ]
}

/// The request body `operation` addresses `name` with: each of the four names the parameter
/// in the member its own model declares.
fn change_body(operation: &str, name: &str) -> Value {
    match operation {
        "DeleteParameters" => json!({ "Names": [name] }),
        "LabelParameterVersion" => json!({ "Name": name, "Labels": [LABEL] }),
        "UnlabelParameterVersion" => {
            json!({ "Name": name, "ParameterVersion": 1, "Labels": [LABEL] })
        }
        _ => json!({ "Name": name }),
    }
}

/// RULE: every changing call is decided against the caller's own documents, under that
/// operation's own action and on the ARN the request addresses — and a refused call removes
/// nothing.
#[tokio::test]
async fn a_parameter_change_is_decided_against_the_callers_identity_policies() {
    let router = emulator();

    // The hierarchy every row addresses, and a parameter outside it that one policy grants
    // instead.
    let path = "/delete-auth";
    let elsewhere = "/other/parameter";
    seed(&router, elsewhere).await;

    // Every action of this service on every resource: the grant an administrator carries.
    let allow_every_action = r#"{"Version":"2012-10-17","Statement":[
        {"Effect":"Allow","Action":"ssm:*","Resource":"*"}]}"#;
    // The same actions scoped to the hierarchy the rows address, which is what a role scoped
    // to the parameters it manages carries.
    let allow_this_hierarchy = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow",
        "Action":"ssm:*","Resource":"{}*"}}]}}"#,
        parameter_arn(path)
    );
    // The same actions on ANOTHER parameter, which states nothing about the ones under test.
    let allow_another_parameter = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow",
        "Action":"ssm:*","Resource":"{}"}}]}}"#,
        parameter_arn(elsewhere)
    );
    // A grant of everything with an explicit deny of the changing actions on top of it.
    let deny_the_changes = r#"{"Version":"2012-10-17","Statement":[
        {"Effect":"Allow","Action":"ssm:*","Resource":"*"},
        {"Effect":"Deny","Action":["ssm:DeleteParameter","ssm:DeleteParameters",
         "ssm:LabelParameterVersion","ssm:UnlabelParameterVersion"],"Resource":"*"}]}"#;

    // (who, the role's suffix, the principal, what the rule says about its calls)
    let principals: Vec<(&str, &str, Principal, Decided)> = vec![
        (
            "the account's own published credential, which holds no identity policy",
            "account",
            Principal {
                access_key_id: ACCOUNT_KEY.to_string(),
                arn: format!("arn:aws:iam::{ACCOUNT}:root"),
            },
            Decided::Served,
        ),
        (
            "a session carrying no policy at all",
            "nopolicy",
            assumed_role(&router, "parameter-changer-nopolicy", None).await,
            Decided::NoGrant,
        ),
        (
            "a session allowed every action of this service",
            "admin",
            assumed_role(&router, "parameter-changer-admin", Some(allow_every_action)).await,
            Decided::Served,
        ),
        (
            "a session allowed this service's actions on the hierarchy it changes",
            "scoped",
            assumed_role(
                &router,
                "parameter-changer-scoped",
                Some(&allow_this_hierarchy),
            )
            .await,
            Decided::Served,
        ),
        (
            "a session allowed the same actions on ANOTHER parameter",
            "elsewhere",
            assumed_role(
                &router,
                "parameter-changer-elsewhere",
                Some(&allow_another_parameter),
            )
            .await,
            Decided::NoGrant,
        ),
        (
            "a session allowed everything with an explicit deny of the changing actions",
            "denied",
            assumed_role(&router, "parameter-changer-denied", Some(deny_the_changes)).await,
            Decided::IdentityDeny,
        ),
    ];

    for (who, suffix, principal, decided) in &principals {
        for change in changes() {
            // One parameter per (principal, call), so a served delete cannot disturb the row
            // beside it.
            let name = format!("{path}/{suffix}/{}", change.operation);
            seed(&router, &name).await;
            seed_label(&router, &name).await;
            let body = change_body(change.operation, &name);
            let case = format!("{who}, {}", change.case);
            let (status, answered) = call_as(
                &router,
                &principal.access_key_id,
                REGION,
                change.operation,
                &body,
            )
            .await;
            if *decided == Decided::Served {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the allowed caller's call to be served, got {status} \
                     {answered}"
                );
                let expected = if change.removes { None } else { Some(HELD) };
                assert_eq!(
                    held_value(&router, &name).await.as_deref(),
                    expected,
                    "case {case:?}: expected the served call to leave {expected:?} behind"
                );
                continue;
            }
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "AccessDeniedException"),
                "case {case:?}: expected the call to be refused, got {status} {answered}"
            );
            assert_eq!(
                error_message(&answered),
                not_authorized(
                    &principal.arn,
                    &ssm_action(change.operation),
                    &parameter_arn(&name),
                    *decided
                ),
                "case {case:?}: expected IAM's own sentence naming this operation's action and \
                 the parameter's ARN, got {answered}"
            );
            assert_eq!(
                held_value(&router, &name).await.as_deref(),
                Some(HELD),
                "case {case:?}: expected the refused call to have changed nothing"
            );
        }
    }
}

/// RULE: the action a call is decided under is the OPERATION's own, so the batch delete needs
/// `ssm:DeleteParameters` and the single delete needs `ssm:DeleteParameter` — neither grant
/// stands in for the other.
#[tokio::test]
async fn each_delete_is_authorized_by_its_own_action() {
    let router = emulator();
    let path = "/batch-action";

    // (why, the role, the actions its one statement grants, the operations that grant covers)
    let rows: Vec<(&str, &str, Value, &[&str])> = vec![
        (
            "a grant of the single delete alone",
            "delete-one-only",
            json!(["ssm:GetParameter", "ssm:DeleteParameter"]),
            &["DeleteParameter"],
        ),
        (
            "a grant of the batch delete alone",
            "delete-batch-only",
            json!(["ssm:GetParameter", "ssm:DeleteParameters"]),
            &["DeleteParameters"],
        ),
        (
            "a grant of both delete actions",
            "delete-both",
            json!([
                "ssm:GetParameter",
                "ssm:DeleteParameter",
                "ssm:DeleteParameters"
            ]),
            &["DeleteParameter", "DeleteParameters"],
        ),
    ];

    for (why, role, actions, covered) in &rows {
        let policy = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow",
            "Action":{actions},"Resource":["{}","{}/*"]}}]}}"#,
            parameter_arn(path),
            parameter_arn(path)
        );
        let principal = assumed_role(&router, role, Some(&policy)).await;

        for operation in ["DeleteParameter", "DeleteParameters"] {
            let name = format!("{path}/{role}/{operation}");
            seed(&router, &name).await;
            // The read the policy also grants proves the policy is in force at all, so a
            // refused delete below is the delete's own action being judged.
            let (status, read) = call_as(
                &router,
                &principal.access_key_id,
                REGION,
                "GetParameter",
                &json!({ "Name": name }),
            )
            .await;
            assert_eq!(
                (status, read["Parameter"]["Value"].as_str()),
                (200, Some(HELD)),
                "case {why:?}: expected the read the same policy grants to be served, got \
                 {status} {read}"
            );

            let body = if operation == "DeleteParameters" {
                json!({ "Names": [name] })
            } else {
                json!({ "Name": name })
            };
            let case = format!("{why}, {operation}");
            let (status, answered) =
                call_as(&router, &principal.access_key_id, REGION, operation, &body).await;
            if covered.contains(&operation) {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the covered action to be served, got {status} \
                     {answered}"
                );
                assert_eq!(
                    held_value(&router, &name).await,
                    None,
                    "case {case:?}: expected the served delete to have removed the parameter"
                );
                continue;
            }
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "AccessDeniedException"),
                "case {case:?}: expected the uncovered action to be refused, got {status} \
                 {answered}"
            );
            assert_eq!(
                error_message(&answered),
                not_authorized(
                    &principal.arn,
                    &ssm_action(operation),
                    &parameter_arn(&name),
                    Decided::NoGrant
                ),
                "case {case:?}: expected the refusal to name this operation's own action, got \
                 {answered}"
            );
            assert_eq!(
                held_value(&router, &name).await.as_deref(),
                Some(HELD),
                "case {case:?}: expected the refused delete to have removed nothing"
            );
        }
    }
}

/// RULE: an explicit `Deny` of one parameter's deletion refuses that deletion whatever else
/// the principal is allowed, with the explicit-deny wording — and the parameter beside it,
/// which the same statement does not name, is still deletable.
#[tokio::test]
async fn an_explicit_deny_protects_the_parameter_it_names() {
    let router = emulator();
    let denied = "/quarantine/protected";
    let open = "/quarantine/open";

    // Twin policies differing ONLY in the deny: the same grant of the read and both deletes,
    // with and without an explicit deny of ONE parameter's single delete.
    let allow_the_changes = r#"{"Version":"2012-10-17","Statement":[
        {"Effect":"Allow","Action":["ssm:GetParameter","ssm:DeleteParameter",
         "ssm:DeleteParameters"],"Resource":"*"}]}"#;
    let allow_but_deny_one = format!(
        r#"{{"Version":"2012-10-17","Statement":[
        {{"Effect":"Allow","Action":["ssm:GetParameter","ssm:DeleteParameter",
         "ssm:DeleteParameters"],"Resource":"*"}},
        {{"Effect":"Deny","Action":"ssm:DeleteParameter","Resource":"{}"}}]}}"#,
        parameter_arn(denied)
    );
    let quarantining = assumed_role(&router, "parameter-quarantine", Some(&allow_but_deny_one)).await;
    let twin = assumed_role(&router, "parameter-quarantine-twin", Some(allow_the_changes)).await;

    // (case, the principal, the parameter the delete names, what the rule says about it)
    let rows: Vec<(&str, &Principal, &str, Decided)> = vec![
        (
            "the denied parameter",
            &quarantining,
            denied,
            Decided::IdentityDeny,
        ),
        (
            "the parameter the deny does not name",
            &quarantining,
            open,
            Decided::Served,
        ),
        (
            "the same parameter under the twin policy carrying no deny",
            &twin,
            denied,
            Decided::Served,
        ),
    ];

    for (case, principal, name, decided) in &rows {
        seed(&router, name).await;
        // The read the same policy grants is served, so the policy is demonstrably in force.
        let (status, read) = call_as(
            &router,
            &principal.access_key_id,
            REGION,
            "GetParameter",
            &json!({ "Name": name }),
        )
        .await;
        assert_eq!(
            (status, read["Parameter"]["Value"].as_str()),
            (200, Some(HELD)),
            "case {case:?}: expected the read the policy grants to be served, got {status} {read}"
        );

        let (status, answered) = call_as(
            &router,
            &principal.access_key_id,
            REGION,
            "DeleteParameter",
            &json!({ "Name": name }),
        )
        .await;
        if *decided == Decided::Served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delete the policy allows to be served, got {status} \
                 {answered}"
            );
            assert_eq!(
                held_value(&router, name).await,
                None,
                "case {case:?}: expected the served delete to have removed the parameter"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "AccessDeniedException"),
            "case {case:?}: expected the delete to be refused, got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            not_authorized(
                &principal.arn,
                &ssm_action("DeleteParameter"),
                &parameter_arn(name),
                *decided
            ),
            "case {case:?}: expected the explicit-deny sentence naming the parameter's ARN, got \
             {answered}"
        );
        assert_eq!(
            held_value(&router, name).await.as_deref(),
            Some(HELD),
            "case {case:?}: expected the denied parameter to survive with its value"
        );
    }
}

/// RULE: a batch addresses every name it carries, so a caller holding no grant for ONE of them
/// is refused the whole call — naming that name — and NOTHING the batch asked for is removed.
#[tokio::test]
async fn a_batch_delete_is_refused_whole_for_a_name_the_caller_may_not_delete() {
    let router = emulator();
    let granted = "/batch-scope/granted";
    let ungranted = "/batch-scope/ungranted";
    seed(&router, granted).await;
    seed(&router, ungranted).await;

    let allow_one_parameter = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow",
        "Action":"ssm:DeleteParameters","Resource":"{}"}}]}}"#,
        parameter_arn(granted)
    );
    let principal =
        assumed_role(&router, "parameter-batch-partial", Some(&allow_one_parameter)).await;

    // The pair is refused in either order, naming the name the grant does not cover, and
    // neither parameter is removed.
    for (case, names) in [
        ("the ungranted name second", json!([granted, ungranted])),
        ("the ungranted name first", json!([ungranted, granted])),
    ] {
        let (status, answered) = call_as(
            &router,
            &principal.access_key_id,
            REGION,
            "DeleteParameters",
            &json!({ "Names": names }),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "AccessDeniedException"),
            "case {case:?}: expected the batch to be refused, got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            not_authorized(
                &principal.arn,
                &ssm_action("DeleteParameters"),
                &parameter_arn(ungranted),
                Decided::NoGrant
            ),
            "case {case:?}: expected the refusal to name the parameter the grant does not cover, \
             got {answered}"
        );
        for name in [granted, ungranted] {
            assert_eq!(
                held_value(&router, name).await.as_deref(),
                Some(HELD),
                "case {case:?}: expected {name:?} to survive the refused batch"
            );
        }
    }

    // ...and the granted name alone is served, which is the same call under the same policy.
    let (status, answered) = call_as(
        &router,
        &principal.access_key_id,
        REGION,
        "DeleteParameters",
        &json!({ "Names": [granted] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the granted name alone to be served, got {status} {answered}"
    );
    assert_eq!(
        answered["DeletedParameters"],
        json!([granted]),
        "expected the served batch to report the name it removed, got {answered}"
    );
    assert_eq!(
        held_value(&router, granted).await,
        None,
        "expected the served batch to have removed the granted parameter"
    );
}
