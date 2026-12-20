// SPDX-License-Identifier: CC0-1.0

//! Replacing the content of an approval rule created ON a pull request, over the
//! wire: `UpdatePullRequestApprovalRuleContent` read back through `GetPullRequest`.
//!
//! The rule under test: the operation "updates the structure of an approval rule
//! created specifically for a pull request", so a rule the pull request owns takes the
//! replacement document — the answer and every later read report that document and the
//! digest of it, while the rule's id, name and creation date are untouched — and a
//! rule an approval rule template originated is refused with
//! `CannotModifyApprovalRuleFromTemplateException` and keeps the content the template
//! gave it. A content signature the request carries is a precondition on the content
//! being replaced.
//!
//! The tables span what that rule generalises over: the shape and size of the
//! replacement document (the 1- and 3000-character bounds of `ApprovalRuleContent`,
//! `smithy_query(query="shape",shape="ApprovalRuleContent")` giving `len 1..3000`), the
//! formatting it was submitted in, whether the request states a precondition and in
//! which hex case, the rule's origin, and the state of the pull request itself.

use serde_json::{json, Value};
use sha2::Digest;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_codecommit_codecommit_20150413::state::ComAmazonawsCodecommitCodecommit20150413State as CodeCommitState;

use crate::harness::error_with_message;
use crate::repository_lifecycle::{base64, emulator_with_engine, ok, string_at};
use crate::wire::{caller_arn, DEFAULT_ACCESS_KEY_ID};

/// The status every error asserted here models (`errorKind: client`, `httpError: 400`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The schema version of an approval rule document and the only statement type its
/// schema defines, as the CodeCommit User Guide documents them.
const DOCUMENT_VERSION: &str = "2018-11-08";
const STATEMENT_TYPE: &str = "Approvers";

/// A `PullRequestStatusEnum` value other than `OPEN`
/// (`smithy_query(query="shape",shape="PullRequestStatusEnum")`).
const STATUS_CLOSED: &str = "CLOSED";

const REPOSITORY: &str = "updated-rules";
const TEMPLATE: &str = "repository-wide-review";
const OWN_RULE: &str = "own-review";

/// An approval rule document, as compact JSON text.
fn document(approvals: u32, pool: &[&str]) -> String {
    let mut statement = json!({
        "Type": STATEMENT_TYPE,
        "NumberOfApprovalsNeeded": approvals,
    });
    if !pool.is_empty() {
        statement["ApprovalPoolMembers"] = json!(pool);
    }
    serde_json::to_string(&json!({
        "Version": DOCUMENT_VERSION,
        "Statements": [statement],
    }))
    .expect("a JSON document")
}

/// A document padded with one pool member to exactly `total` characters, for the upper
/// end of the modelled `ApprovalRuleContent` bound of 1..3000.
fn padded_document(total: usize) -> String {
    let prefix = format!(
        "{{\"Version\":\"{DOCUMENT_VERSION}\",\"Statements\":[{{\"Type\":\"{STATEMENT_TYPE}\",\
         \"NumberOfApprovalsNeeded\":1,\"ApprovalPoolMembers\":[\""
    );
    let suffix = "\"]}]}";
    let pad = total - prefix.len() - suffix.len();
    format!("{prefix}{}{suffix}", "p".repeat(pad))
}

/// The digest `ruleContentSha256` reports — computed here independently of the
/// service, so it is checked against the rule rather than against itself.
fn content_sha256(content: &str) -> String {
    hex::encode(sha2::Sha256::digest(content.as_bytes()))
}

/// An emulator holding one repository with two diverged branches, one open pull
/// request carrying a rule from the associated template and one rule of its own, plus
/// the engine so a test can move the stored pull request out of `OPEN`.
struct Fixture {
    router: MultiServiceRouter,
    engine: std::sync::Arc<engine::InMemoryEngine>,
    pull_request_id: String,
}

/// Build it, with `own` as the content of the pull request's own rule.
async fn fixture(own: &str) -> Fixture {
    let (router, engine) = emulator_with_engine();
    ok(
        &router,
        "CreateApprovalRuleTemplate",
        &json!({
            "approvalRuleTemplateName": TEMPLATE,
            "approvalRuleTemplateContent": document(1, &[]),
        }),
    )
    .await;
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": REPOSITORY }),
    )
    .await;
    ok(
        &router,
        "AssociateApprovalRuleTemplateWithRepository",
        &json!({
            "approvalRuleTemplateName": TEMPLATE,
            "repositoryName": REPOSITORY,
        }),
    )
    .await;
    let destination = ok(
        &router,
        "PutFile",
        &json!({
            "repositoryName": REPOSITORY,
            "branchName": "main",
            "filePath": "README.md",
            "fileContent": base64(b"alpha\n"),
            "commitMessage": "the destination version",
        }),
    )
    .await;
    let main_commit = string_at(&destination, "/commitId");
    ok(
        &router,
        "CreateBranch",
        &json!({
            "repositoryName": REPOSITORY,
            "branchName": "feature",
            "commitId": main_commit,
        }),
    )
    .await;
    ok(
        &router,
        "PutFile",
        &json!({
            "repositoryName": REPOSITORY,
            "branchName": "feature",
            "filePath": "README.md",
            "fileContent": base64(b"alpha\nbeta\n"),
            "parentCommitId": main_commit,
            "commitMessage": "the source version",
        }),
    )
    .await;
    let created = ok(
        &router,
        "CreatePullRequest",
        &json!({
            "title": "a change to review",
            "targets": [{
                "repositoryName": REPOSITORY,
                "sourceReference": "feature",
                "destinationReference": "main",
            }],
            "clientRequestToken": "update-token",
        }),
    )
    .await;
    let pull_request_id = string_at(&created, "/pullRequest/pullRequestId");
    ok(
        &router,
        "CreatePullRequestApprovalRule",
        &json!({
            "pullRequestId": pull_request_id,
            "approvalRuleName": OWN_RULE,
            "approvalRuleContent": own,
        }),
    )
    .await;
    Fixture {
        router,
        engine,
        pull_request_id,
    }
}

impl Fixture {
    /// The rule `GetPullRequest` reports under this name.
    async fn reported_rule(&self, name: &str) -> Value {
        let read = ok(
            &self.router,
            "GetPullRequest",
            &json!({ "pullRequestId": self.pull_request_id }),
        )
        .await;
        read.pointer("/pullRequest/approvalRules")
            .and_then(Value::as_array)
            .and_then(|rules| {
                rules
                    .iter()
                    .find(|rule| {
                        rule.get("approvalRuleName").and_then(Value::as_str) == Some(name)
                    })
                    .cloned()
            })
            .unwrap_or_else(|| panic!("the pull request reports no rule named {name:?}"))
    }

    /// An update request for this pull request's own rule.
    fn update_body(&self, name: &str, content: &str) -> Value {
        json!({
            "pullRequestId": self.pull_request_id,
            "approvalRuleName": name,
            "newRuleContent": content,
        })
    }

    /// Move the stored pull request out of `OPEN`, as a close would.
    fn close_pull_request(&self) {
        let state = self.engine.state::<CodeCommitState>();
        let mut store = state.lock();
        let id: u64 = self
            .pull_request_id
            .parse()
            .expect("the id the service minted");
        store
            .pull_request_mut(id)
            .expect("the pull request opened above")
            .status = STATUS_CLOSED.to_string();
    }
}

/// One row of the replacement table: what the request sends, and the canonical form
/// the service stores and reports for it.
struct Replacement {
    label: &'static str,
    sent: String,
    canonical: String,
}

fn replacements() -> Vec<Replacement> {
    let two = document(2, &["arn:aws:iam::000000000000:user/release-approver"]);
    let many = document(
        9,
        &[
            "arn:aws:iam::000000000000:user/one",
            "arn:aws:sts::000000000000:assumed-role/Release/*",
        ],
    );
    let maximum = padded_document(3000);
    vec![
        Replacement {
            label: "more approvals and a pool of one",
            sent: two.clone(),
            canonical: two,
        },
        Replacement {
            label: "a pooled multi-approval document, sent pretty-printed",
            sent: serde_json::to_string_pretty(
                &serde_json::from_str::<Value>(&many).expect("a JSON document"),
            )
            .expect("pretty JSON"),
            canonical: many,
        },
        Replacement {
            label: "the 3000-character maximum",
            sent: maximum.clone(),
            canonical: maximum,
        },
    ]
}

#[tokio::test]
async fn a_rule_the_pull_request_owns_takes_the_replacement_content() {
    for replacement in replacements() {
        let label = replacement.label;
        // Rows differ along whether the request states the precondition, and in which
        // hex case it states it.
        for precondition in ["none", "as reported", "in upper case"] {
            let original = document(1, &[]);
            let fixture = fixture(&original).await;
            let before = fixture.reported_rule(OWN_RULE).await;

            let mut body = fixture.update_body(OWN_RULE, &replacement.sent);
            let digest = content_sha256(&original);
            match precondition {
                "as reported" => body["existingRuleContentSha256"] = json!(digest),
                "in upper case" => {
                    body["existingRuleContentSha256"] = json!(digest.to_uppercase())
                }
                _ => {}
            }
            let case = format!("{label} / precondition {precondition}");
            let updated = ok(
                &fixture.router,
                "UpdatePullRequestApprovalRuleContent",
                &body,
            )
            .await;

            assert_eq!(
                string_at(&updated, "/approvalRule/approvalRuleContent"),
                replacement.canonical,
                "case {case:?}: the answer must report the canonical document it stored"
            );
            assert_eq!(
                string_at(&updated, "/approvalRule/ruleContentSha256"),
                content_sha256(&replacement.canonical),
                "case {case:?}: ruleContentSha256 must be the digest of the stored content"
            );
            assert_eq!(
                string_at(&updated, "/approvalRule/approvalRuleId"),
                string_at(&before, "/approvalRuleId"),
                "case {case:?}: the rule keeps the id it was created with"
            );
            assert_eq!(
                updated.pointer("/approvalRule/creationDate"),
                before.get("creationDate"),
                "case {case:?}: the rule keeps the creation date it was created with"
            );
            assert_eq!(
                string_at(&updated, "/approvalRule/lastModifiedUser"),
                caller_arn(DEFAULT_ACCESS_KEY_ID),
                "case {case:?}: the change is attributed to the caller that made it"
            );
            assert_eq!(
                updated.pointer("/approvalRule/originApprovalRuleTemplate"),
                None,
                "case {case:?}: a rule the pull request owns has no origin template, \
                 got {updated}"
            );

            // The round trip: the reader answers exactly the rule the update stored.
            let reported = fixture.reported_rule(OWN_RULE).await;
            assert_eq!(
                reported,
                updated
                    .pointer("/approvalRule")
                    .cloned()
                    .expect("the updated rule"),
                "case {case:?}: the reader must answer exactly what the update returned"
            );
            // And the template-originated rule beside it is untouched.
            let template_rule = fixture.reported_rule(TEMPLATE).await;
            assert_eq!(
                template_rule
                    .get("approvalRuleContent")
                    .and_then(Value::as_str),
                Some(document(1, &[]).as_str()),
                "case {case:?}: the template-originated rule must keep its content"
            );
        }
    }
}

#[tokio::test]
async fn a_rule_an_approval_rule_template_originated_is_refused_and_keeps_its_content() {
    let fixture = fixture(&document(1, &[])).await;
    let before = fixture.reported_rule(TEMPLATE).await;

    // Rows differ along whether the refused request states a precondition — the origin
    // of the rule decides the answer either way.
    for precondition in [None, Some(content_sha256(&document(1, &[])))] {
        let mut body = fixture.update_body(TEMPLATE, &document(5, &[]));
        if let Some(digest) = &precondition {
            body["existingRuleContentSha256"] = json!(digest);
        }
        let (code, message) = error_with_message(
            &fixture.router,
            "UpdatePullRequestApprovalRuleContent",
            &body,
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, "CannotModifyApprovalRuleFromTemplateException",
            "case precondition {precondition:?}: expected \
             CannotModifyApprovalRuleFromTemplateException, got {code:?}"
        );
        // One sentence for the whole class: the refusal names neither the rule, the
        // template it came from, nor the pull request.
        assert_eq!(
            message,
            "The approval rule cannot be modified for the pull request because it was created \
             by an approval rule template and automatically applied to the pull request.",
            "case precondition {precondition:?}: unexpected refusal text {message:?}"
        );
        assert_eq!(
            fixture.reported_rule(TEMPLATE).await,
            before,
            "case precondition {precondition:?}: the refused update must leave the rule as \
             it was"
        );
    }
}

/// One row of the refusal table: the body to send and the code it must answer with.
struct Refusal {
    label: &'static str,
    body: Value,
    code: &'static str,
}

#[tokio::test]
async fn a_request_naming_no_rule_the_pull_request_can_change_is_refused() {
    let original = document(1, &[]);
    let fixture = fixture(&original).await;
    let before = fixture.reported_rule(OWN_RULE).await;
    let valid = document(4, &[]);

    // Rows differ along which member names nothing this change can be made against:
    // the pull request id's form, a rule name naming no rule, a stated precondition
    // that is not the stored content's signature, and a document that is not an
    // approval rule document.
    let refusals = vec![
        Refusal {
            label: "an empty pull request id",
            body: json!({
                "pullRequestId": "",
                "approvalRuleName": OWN_RULE,
                "newRuleContent": valid,
            }),
            code: "InvalidPullRequestIdException",
        },
        Refusal {
            label: "a pull request id that is not a decimal integer",
            body: json!({
                "pullRequestId": "not-an-id",
                "approvalRuleName": OWN_RULE,
                "newRuleContent": valid,
            }),
            code: "InvalidPullRequestIdException",
        },
        Refusal {
            label: "a well-formed id nothing was minted for",
            body: json!({
                "pullRequestId": "99999",
                "approvalRuleName": OWN_RULE,
                "newRuleContent": valid,
            }),
            code: "PullRequestDoesNotExistException",
        },
        Refusal {
            label: "a rule name of nothing but space",
            body: fixture.update_body("   ", &valid),
            code: "ApprovalRuleNameRequiredException",
        },
        Refusal {
            label: "a name the pull request holds no rule under",
            body: fixture.update_body("never-created", &valid),
            code: "ApprovalRuleDoesNotExistException",
        },
        Refusal {
            label: "a precondition that is the digest of another document",
            body: {
                let mut body = fixture.update_body(OWN_RULE, &valid);
                body["existingRuleContentSha256"] = json!(content_sha256(&document(7, &[])));
                body
            },
            code: "InvalidRuleContentSha256Exception",
        },
        Refusal {
            label: "a precondition that is no digest at all",
            body: {
                let mut body = fixture.update_body(OWN_RULE, &valid);
                body["existingRuleContentSha256"] = json!("not-a-signature");
                body
            },
            code: "InvalidRuleContentSha256Exception",
        },
        Refusal {
            label: "a replacement of nothing but space",
            body: fixture.update_body(OWN_RULE, "   "),
            code: "InvalidApprovalRuleContentException",
        },
        Refusal {
            label: "a replacement that is not JSON at all",
            body: fixture.update_body(OWN_RULE, "two approvals please"),
            code: "InvalidApprovalRuleContentException",
        },
        Refusal {
            label: "a replacement asking for no approvals",
            body: fixture.update_body(OWN_RULE, &document(0, &[])),
            code: "InvalidApprovalRuleContentException",
        },
        Refusal {
            label: "a replacement document with no statements",
            body: fixture.update_body(
                OWN_RULE,
                &json!({ "Version": DOCUMENT_VERSION, "Statements": [] }).to_string(),
            ),
            code: "InvalidApprovalRuleContentException",
        },
    ];

    for refusal in refusals {
        let label = refusal.label;
        let (code, message) = error_with_message(
            &fixture.router,
            "UpdatePullRequestApprovalRuleContent",
            &refusal.body,
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, refusal.code,
            "case {label:?}: expected {}, got {code:?}",
            refusal.code
        );
        assert!(
            !message.is_empty(),
            "case {label:?}: the refusal must carry a message"
        );
        assert_eq!(
            fixture.reported_rule(OWN_RULE).await,
            before,
            "case {label:?}: a refused update must leave the rule as it was"
        );
    }
}

#[tokio::test]
async fn the_precondition_refusal_echoes_the_signature_the_caller_supplied() {
    let original = document(1, &[]);
    let fixture = fixture(&original).await;
    let stored = content_sha256(&original);

    // Rows differ along the FORM of the failing signature: a well-formed digest of
    // nothing stored, one hex character short, and a stale digest in the other case
    // of a document that is not the stored one.
    for supplied in [
        "0".repeat(64),
        stored[..63].to_string(),
        content_sha256(&document(3, &[])).to_uppercase(),
    ] {
        let mut body = fixture.update_body(OWN_RULE, &document(2, &[]));
        body["existingRuleContentSha256"] = json!(supplied);
        let (code, message) = error_with_message(
            &fixture.router,
            "UpdatePullRequestApprovalRuleContent",
            &body,
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, "InvalidRuleContentSha256Exception",
            "case {supplied:?}: expected InvalidRuleContentSha256Exception, got {code:?}"
        );
        assert_eq!(
            message,
            format!(
                "The SHA-256 hash for the current rule content does not match the hash you \
                 provided: {supplied}. Use GetPullRequest to get the SHA-256 of the current \
                 approval rule."
            ),
            "case {supplied:?}: unexpected refusal text {message:?}"
        );
        // The signature the store holds is not disclosed by the refusal: the sentence
        // names the read that reports it instead.
        assert!(
            !message.contains(&stored),
            "case {supplied:?}: the refusal must not disclose the stored signature"
        );
    }
}

#[tokio::test]
async fn a_pull_request_that_is_no_longer_open_takes_no_change_to_its_rules() {
    let fixture = fixture(&document(1, &[])).await;
    let before = fixture.reported_rule(OWN_RULE).await;
    fixture.close_pull_request();

    // Rows differ along which rule the refused request names: the pull request's own
    // and the template-originated one.
    for name in [OWN_RULE, TEMPLATE] {
        let (code, message) = error_with_message(
            &fixture.router,
            "UpdatePullRequestApprovalRuleContent",
            &fixture.update_body(name, &document(2, &[])),
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, "PullRequestAlreadyClosedException",
            "case {name:?}: expected PullRequestAlreadyClosedException, got {code:?}"
        );
        assert_eq!(
            message, "The pull request status cannot be updated because it is already closed.",
            "case {name:?}: unexpected refusal text {message:?}"
        );
    }
    assert_eq!(
        fixture.reported_rule(OWN_RULE).await,
        before,
        "a closed pull request's rule must be exactly what it was"
    );
}
