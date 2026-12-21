// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `UpdateDomain` and for the status `DeleteDomain` reports.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router, with only the response body as evidence — so a handler answering from the
//! request it was just sent, or from a hardcoded value, instead of from the stored domain
//! would fail here.
//!
//! The rules under test, each asserted over a TABLE of requests rather than one:
//!
//! 1. An update replaces every member it carries on the stored domain and leaves every
//!    member it omits untouched, so the next `GetDomain` reports the last successful update
//!    (`smithy_query(query="operation",operation="UpdateDomain")` declares the members it
//!    takes: `name`, `description`, `singleSignOn`, `domainExecutionRole`, `serviceRole`).
//! 2. A domain name is unique within the account, so a rename to a name another domain of
//!    the account already holds is refused with the modelled `ConflictException`, and the
//!    domain keeps the name it had.
//! 3. A role a request hands this service must name a role of the caller's own account:
//!    `iam:PassRole` is granted by the account that HOLDS the role, so a value naming none
//!    of this account's roles is refused with the modelled `AccessDeniedException` (403,
//!    `smithy_query(query="operation",operation="UpdateDomain")`) and nothing is written.
//! 4. `DeleteDomain` reports the TERMINAL `DomainStatus` the delete reaches
//!    (`smithy_query(query="shape",shape="DomainStatus")`: AVAILABLE | CREATING |
//!    CREATION_FAILED | DELETED | DELETING | DELETION_FAILED), whichever of its flags the
//!    request carries, and the domain's record is then reaped.
//! 5. An identifier this store serves no domain for is DENIED before any existence is
//!    reported, and each of the three operations addressed BY a domain identifier words that
//!    denial as it is recorded: the update names the operation it refused, the read and the
//!    delete carry no message at all.

use serde_json::{json, Value};

use crate::harness::{domain_execution_role, Emulator};

/// What a pass of a role the caller's own account does not hold is refused with. Fixed text
/// with no variable part: nothing the caller sent appears in it.
const CROSS_ACCOUNT_PASS_ROLE: &str = "Cross-account pass role is not allowed.";

/// The terminal `DomainStatus` a delete reaches.
const DELETED: &str = "DELETED";

/// The description every domain in this suite is created with, so a case that does not
/// re-describe the domain can assert the stored description survived the update.
const ORIGINAL_DESCRIPTION: &str = "the description the create stored";

/// One row of the member table: the body of one `UpdateDomain`, and the members the domain
/// must report afterwards — on the update's own answer and on the read that follows it.
struct MemberCase {
    label: &'static str,
    body: Value,
    expect: Vec<(&'static str, Value)>,
}

/// The rows differ along what rule 1 generalises over: WHICH member the update carries, how
/// many of them it carries at once, whether the member is a scalar or a structure, and an
/// update that carries none at all.
fn member_cases() -> Vec<MemberCase> {
    let account = ::engine::emulator_account_id();
    vec![
        MemberCase {
            label: "a rename, which leaves the description alone",
            body: json!({ "name": "renamed-by-update" }),
            expect: vec![
                ("name", json!("renamed-by-update")),
                ("description", json!(ORIGINAL_DESCRIPTION)),
            ],
        },
        MemberCase {
            label: "a re-description, which leaves the name alone",
            body: json!({ "description": "renamed by update" }),
            expect: vec![("description", json!("renamed by update"))],
        },
        MemberCase {
            label: "a rename and a re-description at once",
            body: json!({ "name": "renamed-and-redescribed", "description": "both at once" }),
            expect: vec![
                ("name", json!("renamed-and-redescribed")),
                ("description", json!("both at once")),
            ],
        },
        MemberCase {
            label: "a single sign-on configuration naming an identity centre",
            body: json!({ "singleSignOn": { "type": "IAM_IDC", "userAssignment": "MANUAL" } }),
            expect: vec![(
                "singleSignOn",
                json!({ "type": "IAM_IDC", "userAssignment": "MANUAL" }),
            )],
        },
        MemberCase {
            label: "a single sign-on configuration naming no type at all",
            body: json!({ "singleSignOn": { "userAssignment": "AUTOMATIC" } }),
            // The member the request left out is filled with what that member then means:
            // a domain with no identity centre wired into it signs nobody in through one.
            expect: vec![(
                "singleSignOn",
                json!({ "type": "DISABLED", "userAssignment": "AUTOMATIC" }),
            )],
        },
        MemberCase {
            label: "a service role of this account, under a path",
            body: json!({
                "serviceRole": format!("arn:aws:iam::{account}:role/service-role/DZService"),
            }),
            expect: vec![(
                "serviceRole",
                json!(format!("arn:aws:iam::{account}:role/service-role/DZService")),
            )],
        },
        MemberCase {
            label: "a new execution role of this account",
            body: json!({ "domainExecutionRole": format!("arn:aws:iam::{account}:role/DZExec") }),
            expect: vec![(
                "domainExecutionRole",
                json!(format!("arn:aws:iam::{account}:role/DZExec")),
            )],
        },
        MemberCase {
            label: "an update that carries no member at all",
            body: json!({}),
            expect: vec![
                ("description", json!(ORIGINAL_DESCRIPTION)),
                ("domainExecutionRole", json!(domain_execution_role())),
            ],
        },
    ]
}

/// One domain of this suite, created with [`ORIGINAL_DESCRIPTION`] and settled.
async fn domain(dz: &Emulator, name: &str) -> String {
    let created = dz
        .create_domain(json!({ "name": name, "description": ORIGINAL_DESCRIPTION }))
        .await;
    assert_eq!(
        created.status, 201,
        "creating {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    let id = created.s("id");
    dz.await_domain_status(&id, "AVAILABLE").await;
    id
}

/// RULE 1: the members an update carries replace the stored ones, the members it omits are
/// left as they were, and the domain reads back the same way the update answered.
#[tokio::test]
async fn an_update_replaces_what_it_carries_and_leaves_the_rest() {
    let dz = Emulator::new();
    for (index, case) in member_cases().iter().enumerate() {
        let name = format!("update-members-{index}");
        let id = domain(&dz, &name).await;
        let answered = dz
            .call("PUT", &format!("/v2/domains/{id}"), Some(case.body.clone()))
            .await;
        assert_eq!(
            answered.status, 200,
            "case {:?}: expected 200, got {} {:?}",
            case.label, answered.status, answered.body
        );
        assert_eq!(
            answered.s("id"),
            id,
            "case {:?}: the update must answer for the domain it addressed, got {:?}",
            case.label,
            answered.body
        );
        // A member the update did not carry still reports what the create stored, unless
        // the row renamed the domain.
        let expected_name = case
            .body
            .get("name")
            .cloned()
            .unwrap_or_else(|| json!(name.clone()));
        let read = dz.call("GET", &format!("/v2/domains/{id}"), None).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: reading the domain back: expected 200, got {} {:?}",
            case.label, read.status, read.body
        );
        for (operation, body) in [
            ("UpdateDomain", &answered.body),
            ("GetDomain", &read.body),
        ] {
            assert_eq!(
                body.get("name"),
                Some(&expected_name),
                "case {:?} ({operation}): expected name {expected_name:?}, got {:?}",
                case.label,
                body.get("name")
            );
            for (member, expected) in &case.expect {
                assert_eq!(
                    body.get(*member),
                    Some(expected),
                    "case {:?} ({operation}): expected {member} {expected:?}, got {:?}",
                    case.label,
                    body.get(*member)
                );
            }
        }
    }
}

/// RULE 2: the account's domain names stay unique across a rename, and a refused rename
/// writes nothing.
#[tokio::test]
async fn a_rename_onto_a_name_the_account_holds_is_refused() {
    let dz = Emulator::new();
    let first = domain(&dz, "rename-first").await;
    let second = domain(&dz, "rename-second").await;

    let clash = dz
        .call(
            "PUT",
            &format!("/v2/domains/{second}"),
            Some(json!({ "name": "rename-first", "description": "not stored either" })),
        )
        .await;
    assert_eq!(
        (clash.status, clash.error_code.as_str()),
        (409, "ConflictException"),
        "a rename onto a held name must be refused, got {} {:?}",
        clash.status,
        clash.body
    );
    let read = dz.call("GET", &format!("/v2/domains/{second}"), None).await;
    assert_eq!(
        (read.s("name"), read.s("description")),
        ("rename-second".to_string(), ORIGINAL_DESCRIPTION.to_string()),
        "a refused rename must write nothing, got {:?}",
        read.body
    );
    // The domain that holds the name is untouched as well.
    let other = dz.call("GET", &format!("/v2/domains/{first}"), None).await;
    assert_eq!(
        other.s("name"),
        "rename-first",
        "the domain holding the name must keep it, got {:?}",
        other.body
    );
    // A domain re-asserting its OWN name is not a clash with itself.
    let itself = dz
        .call(
            "PUT",
            &format!("/v2/domains/{second}"),
            Some(json!({ "name": "rename-second", "description": "stored this time" })),
        )
        .await;
    assert_eq!(
        (itself.status, itself.s("description")),
        (200, "stored this time".to_string()),
        "a domain must be able to re-assert its own name, got {} {:?}",
        itself.status,
        itself.body
    );
}

/// RULE 3, over the ways a value can name no role of the caller's own account, and over both
/// members an update can hand a role through: the refusal is the modelled denial with AWS's
/// fixed sentence, and the stored domain is left exactly as it was.
#[tokio::test]
async fn a_role_this_account_cannot_pass_is_refused_as_a_pass_role_denial() {
    let dz = Emulator::new();
    let account = ::engine::emulator_account_id();
    // (case, the value, whether this account can hand the role over)
    let values: Vec<(&str, String, bool)> = vec![
        (
            "a value that is no ARN at all",
            "not-a-role-arn".to_string(),
            false,
        ),
        (
            "another account's role ARN",
            "arn:aws:iam::123456789012:role/their-role".to_string(),
            false,
        ),
        (
            "another partition's ARN of another account's role",
            "arn:aws-us-gov:iam::123456789012:role/their-role".to_string(),
            false,
        ),
        (
            "this account's ARN of a USER rather than a role",
            format!("arn:aws:iam::{account}:user/ada"),
            false,
        ),
        (
            "an IAM ARN carrying a Region, which names no IAM resource",
            format!("arn:aws:iam:us-east-1:{account}:role/exec"),
            false,
        ),
        (
            "this account's own role ARN",
            format!("arn:aws:iam::{account}:role/DZPassable"),
            true,
        ),
    ];

    for (index, (case, value, passable)) in values.iter().enumerate() {
        for member in ["domainExecutionRole", "serviceRole"] {
            let name = format!("pass-role-{member}-{index}");
            let id = domain(&dz, &name).await;
            let answered = dz
                .call(
                    "PUT",
                    &format!("/v2/domains/{id}"),
                    Some(json!({ "name": format!("{name}-renamed"), member: value })),
                )
                .await;
            if *passable {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?} ({member}): a role of this account must be taken, got {} {:?}",
                    answered.status, answered.body
                );
                assert_eq!(
                    answered.body.get(member),
                    Some(&json!(value)),
                    "case {case:?} ({member}): expected the role to be stored, got {:?}",
                    answered.body
                );
                continue;
            }
            assert_eq!(
                (answered.status, answered.error_code.as_str()),
                (403, "AccessDeniedException"),
                "case {case:?} ({member}): expected the pass to be denied, got {} {:?}",
                answered.status,
                answered.body
            );
            assert_eq!(
                answered.s("message"),
                CROSS_ACCOUNT_PASS_ROLE,
                "case {case:?} ({member}): expected {CROSS_ACCOUNT_PASS_ROLE:?}, got {:?}",
                answered.body
            );
            // Nothing of the refused request was written — not even the rename it also
            // carried.
            let read = dz.call("GET", &format!("/v2/domains/{id}"), None).await;
            assert_eq!(
                (read.s("name"), read.s("domainExecutionRole")),
                (name.clone(), domain_execution_role()),
                "case {case:?} ({member}): a denied update must write nothing, got {:?}",
                read.body
            );
        }
    }
}

/// One row of the denial table: the operation addressed BY a domain identifier, the request
/// it takes, and the `message` member its denial is recorded carrying.
struct DeniedCall {
    case: &'static str,
    operation: &'static str,
    method: &'static str,
    body: Option<Value>,
    expected_message: Option<String>,
}

/// An identifier this store serves no domain for is DENIED rather than answered with an
/// existence report, and each of the three operations whose own identifier IS the domain
/// words that denial the way it is recorded: the UPDATE names the operation it refused, the
/// READ and the DELETE say nothing at all.
///
/// The rows differ along what the rule spans: which of the three operations is addressed
/// (with the method and body each takes), and the shape of the identifier no domain is
/// served for.
#[tokio::test]
async fn an_identifier_no_domain_is_served_for_is_denied() {
    let dz = Emulator::new();
    // The wording of a denial inside a domain, as the service states it: the one every
    // domain-scoped operation of this service answers with, read from the service's own
    // helper so a drift between it and the value on the wire fails here.
    let named = |operation: &str| {
        Some(service_com_amazonaws_datazone_datazone::state::not_permitted_message(operation))
    };
    let calls = vec![
        DeniedCall {
            case: "the update of a domain nothing serves",
            operation: "UpdateDomain",
            method: "PUT",
            body: Some(json!({ "name": "nothing to rename" })),
            expected_message: named("UpdateDomain"),
        },
        DeniedCall {
            case: "the read of a domain nothing serves",
            operation: "GetDomain",
            method: "GET",
            body: None,
            expected_message: None,
        },
        DeniedCall {
            case: "the delete of a domain nothing serves",
            operation: "DeleteDomain",
            method: "DELETE",
            body: None,
            expected_message: None,
        },
    ];
    // Identifiers that satisfy `DomainId`'s modelled pattern and that this store serves no
    // domain for, so the request reaches the authorization the rule is about.
    let identifiers = [
        ("a hyphenated tail", "dzd-never-created"),
        ("an underscored tail", "dzd_never_created"),
        ("a tail of digits", "dzd_00000000000000"),
    ];

    for DeniedCall {
        case,
        operation,
        method,
        body,
        expected_message,
    } in calls
    {
        for (shape, identifier) in identifiers {
            let answered = dz
                .call(method, &format!("/v2/domains/{identifier}"), body.clone())
                .await;
            assert_eq!(
                (answered.status, answered.error_code.as_str()),
                (403, "AccessDeniedException"),
                "case {case:?} ({shape}): expected {operation} to be denied, got {} {:?}",
                answered.status,
                answered.body
            );
            let message = answered
                .body
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_string);
            assert_eq!(
                message, expected_message,
                "case {case:?} ({shape}): expected the recorded denial message \
                 {expected_message:?}, got {:?}",
                answered.body
            );
            // Nothing of the identifier the caller addressed is in the answer.
            assert!(
                message
                    .as_ref()
                    .is_none_or(|text| !text.contains(identifier)),
                "case {case:?} ({shape}): the denial names nothing the caller sent, got \
                 {message:?}"
            );
        }
    }
}

/// RULE 4: the delete reports the terminal status it reaches, whichever flags the request
/// carries, the deleted domain reads back with that status, and its record is then reaped.
#[tokio::test]
async fn a_delete_reports_the_terminal_status_whatever_it_is_asked_to_clean_up() {
    let dz = Emulator::new();
    // The rows differ along the flags that ask for the child entities to go with the domain
    // (`smithy_query(query="operation",operation="DeleteDomain")`) and along whether the
    // request carries the operation's `@idempotencyToken`.
    let queries = [
        ("no flag at all", ""),
        ("a cascade delete", "?cascadeDelete=true"),
        ("the deletion check skipped", "?skipDeletionCheck=true"),
        ("a client token", "?clientToken=delete-domain-token"),
    ];
    for (index, (case, query)) in queries.iter().enumerate() {
        let id = domain(&dz, &format!("delete-status-{index}")).await;
        let deleted = dz
            .call("DELETE", &format!("/v2/domains/{id}{query}"), None)
            .await;
        assert_eq!(
            (deleted.status, deleted.s("status").as_str()),
            (202, DELETED),
            "case {case:?}: expected the terminal status, got {} {:?}",
            deleted.status,
            deleted.body
        );
        // The status the call reported is the status the stored domain holds, so the read
        // that follows reports the same, and a repeat of the delete answers the same again.
        let read = dz.call("GET", &format!("/v2/domains/{id}"), None).await;
        assert_eq!(
            (read.status, read.s("status").as_str()),
            (200, DELETED),
            "case {case:?}: a deleted domain must read back deleted, got {} {:?}",
            read.status,
            read.body
        );
        let repeat = dz
            .call("DELETE", &format!("/v2/domains/{id}{query}"), None)
            .await;
        assert_eq!(
            (repeat.status, repeat.s("status").as_str()),
            (202, DELETED),
            "case {case:?}: a repeated delete must answer the same, got {} {:?}",
            repeat.status,
            repeat.body
        );
        // And the record is reaped: the identifier then names no domain, so even its own
        // read is refused.
        let gone = dz.await_domain_gone(&id).await;
        assert_eq!(
            (gone.status, gone.error_code.as_str()),
            (403, "AccessDeniedException"),
            "case {case:?}: a reaped domain must no longer be served, got {} {:?}",
            gone.status,
            gone.body
        );
    }
}
