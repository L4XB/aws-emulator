// SPDX-License-Identifier: CC0-1.0

//! The ORDER a pull request's approval rules are reported in, over the wire: a rule
//! created on the pull request itself and a rule an associated approval rule template
//! applied to it coexist, and the reported list opens with the pull request's OWN
//! rules.
//!
//! The rule under test: a pull request reports every approval rule attached to it with
//! the rules created on the pull request itself first, in the order they were created,
//! followed by the rules an approval rule template applied, and reports that one order
//! through every projection of the pull request — the `approvalRules` list a reader
//! answers and the rule names an evaluation reports alike.
//!
//! The table below spans what the rule generalises over: how many rules of each origin
//! the pull request holds (none, one, several), whether its rules are of one origin or
//! both, and the order the rules were created in — the own rules are deliberately
//! created in an order that is NOT their alphabetical one, and the template names sort
//! BEFORE the own rule names, so a list ordered by name rather than by origin fails
//! every mixed row.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_lifecycle::{base64, emulator, ok, string_at};

/// The schema version of an approval rule document and the only statement type its
/// schema defines, as the CodeCommit User Guide documents them.
const DOCUMENT_VERSION: &str = "2018-11-08";
const STATEMENT_TYPE: &str = "Approvers";

const REPOSITORY: &str = "ordered-rules";

/// An approval rule document, as compact JSON text. `destinations` is the template
/// branch filter (`DestinationReferences`), carried only where a row asks for it.
fn document(approvals: u32, destinations: Option<&[&str]>) -> String {
    let mut content = json!({
        "Version": DOCUMENT_VERSION,
        "Statements": [{
            "Type": STATEMENT_TYPE,
            "NumberOfApprovalsNeeded": approvals,
        }],
    });
    if let Some(destinations) = destinations {
        content["DestinationReferences"] = json!(destinations);
    }
    serde_json::to_string(&content).expect("a JSON document")
}

/// An emulator holding one repository with two diverged branches and one open pull
/// request on them, the templates `templates` associated with the repository BEFORE
/// the pull request was opened (so each one's rule is applied to it).
async fn fixture(templates: &[&str]) -> (MultiServiceRouter, String) {
    let router = emulator();
    for template in templates {
        ok(
            &router,
            "CreateApprovalRuleTemplate",
            &json!({
                "approvalRuleTemplateName": template,
                "approvalRuleTemplateContent": document(1, Some(&["refs/heads/main"])),
            }),
        )
        .await;
    }
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": REPOSITORY }),
    )
    .await;
    for template in templates {
        ok(
            &router,
            "AssociateApprovalRuleTemplateWithRepository",
            &json!({
                "approvalRuleTemplateName": template,
                "repositoryName": REPOSITORY,
            }),
        )
        .await;
    }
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
            "clientRequestToken": "order-token",
        }),
    )
    .await;
    (
        router,
        string_at(&created, "/pullRequest/pullRequestId"),
    )
}

/// The `approvalRules` of a pull request, as a reader reports them.
async fn reported_rules(router: &MultiServiceRouter, pull_request_id: &str) -> Vec<Value> {
    let read = ok(
        router,
        "GetPullRequest",
        &json!({ "pullRequestId": pull_request_id }),
    )
    .await;
    read.pointer("/pullRequest/approvalRules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `approvalRuleName` of each entry of an `approvalRules` list, in order.
fn rule_names(rules: &[Value]) -> Vec<String> {
    rules
        .iter()
        .map(|rule| {
            rule.get("approvalRuleName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// One row: the templates associated with the repository and the names of the rules
/// created on the pull request, in the order they are created.
struct Case {
    label: &'static str,
    templates: &'static [&'static str],
    own: &'static [&'static str],
}

/// The rows. Template names sort before every own-rule name, and the own rules are
/// created in an order that reverses their alphabetical one.
const CASES: &[Case] = &[
    Case {
        label: "one template rule and one rule created on the pull request",
        templates: &["aa-release-template"],
        own: &["own-review"],
    },
    Case {
        label: "two template rules and two rules created on the pull request",
        templates: &["aa-release-template", "ab-second-template"],
        own: &["zz-own-first", "zy-own-second"],
    },
    Case {
        label: "three rules created on the pull request beside one template rule",
        templates: &["aa-release-template"],
        own: &["zz-own-first", "zy-own-second", "zx-own-third"],
    },
    Case {
        label: "rules created on the pull request alone",
        templates: &[],
        own: &["zz-own-first", "zy-own-second"],
    },
    Case {
        label: "template rules alone",
        templates: &["aa-release-template", "ab-second-template"],
        own: &[],
    },
];

#[tokio::test]
async fn a_pull_request_reports_its_own_approval_rules_before_the_ones_a_template_applied() {
    for case in CASES {
        let label = case.label;
        let (router, pull_request_id) = fixture(case.templates).await;
        for (index, name) in case.own.iter().enumerate() {
            let created = ok(
                &router,
                "CreatePullRequestApprovalRule",
                &json!({
                    "pullRequestId": pull_request_id,
                    "approvalRuleName": name,
                    // The number of approvals a row's rules need differs per rule, so
                    // no two rules of a pull request carry the same document.
                    "approvalRuleContent": document(index as u32 + 1, None),
                }),
            )
            .await;
            assert_eq!(
                created.pointer("/approvalRule/originApprovalRuleTemplate"),
                None,
                "case {label:?}: a rule created on the pull request has no origin \
                 template, got {created}"
            );
        }

        // Every rule is reported, the pull request's own ones first in the order they
        // were created, then the ones the templates applied.
        let expected: Vec<String> = case
            .own
            .iter()
            .chain(case.templates.iter())
            .map(|name| (*name).to_string())
            .collect();
        let rules = reported_rules(&router, &pull_request_id).await;
        let names = rule_names(&rules);
        assert_eq!(
            names, expected,
            "case {label:?}: expected approvalRules {expected:?}, got {names:?}"
        );

        // The grouping is by ORIGIN: every leading entry carries no origin template
        // and every trailing one names the template it came from.
        for (index, rule) in rules.iter().enumerate() {
            let origin = rule
                .pointer("/originApprovalRuleTemplate/approvalRuleTemplateName")
                .and_then(Value::as_str);
            let expected_origin = if index < case.own.len() {
                None
            } else {
                Some(case.templates[index - case.own.len()])
            };
            assert_eq!(
                origin, expected_origin,
                "case {label:?}: rule {index} must report origin template \
                 {expected_origin:?}, got {origin:?}"
            );
        }

        // One order for every projection of the pull request: another reader of it,
        // and the rule names an evaluation of it reports. No approval is recorded, so
        // every rule's conditions are unmet and the unmet list IS the full order.
        let updated = ok(
            &router,
            "UpdatePullRequestDescription",
            &json!({
                "pullRequestId": pull_request_id,
                "description": "read through a second projection",
            }),
        )
        .await;
        let through_update = rule_names(
            &updated
                .pointer("/pullRequest/approvalRules")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        );
        assert_eq!(
            through_update, expected,
            "case {label:?}: every projection of the pull request reports one order, \
             expected {expected:?}, got {through_update:?}"
        );
        let evaluation = ok(
            &router,
            "EvaluatePullRequestApprovalRules",
            &json!({
                "pullRequestId": pull_request_id,
                "revisionId": string_at(&updated, "/pullRequest/revisionId"),
            }),
        )
        .await;
        let unmet: Vec<String> = evaluation
            .pointer("/evaluation/approvalRulesNotSatisfied")
            .and_then(Value::as_array)
            .map(|names| {
                names
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            unmet, expected,
            "case {label:?}: an evaluation reports the rule names in that same order, \
             expected {expected:?}, got {unmet:?}"
        );
    }
}

#[tokio::test]
async fn deleting_a_rule_leaves_the_reported_order_of_the_rest() {
    // Rows differ along which rule is taken out of the middle of the own-rule group.
    for removed in ["zz-own-first", "zy-own-second", "zx-own-third"] {
        let templates = ["aa-release-template"];
        let own = ["zz-own-first", "zy-own-second", "zx-own-third"];
        let (router, pull_request_id) = fixture(&templates).await;
        for (index, name) in own.iter().enumerate() {
            ok(
                &router,
                "CreatePullRequestApprovalRule",
                &json!({
                    "pullRequestId": pull_request_id,
                    "approvalRuleName": name,
                    "approvalRuleContent": document(index as u32 + 1, None),
                }),
            )
            .await;
        }
        ok(
            &router,
            "DeletePullRequestApprovalRule",
            &json!({
                "pullRequestId": pull_request_id,
                "approvalRuleName": removed,
            }),
        )
        .await;

        let expected: Vec<String> = own
            .iter()
            .filter(|name| **name != removed)
            .chain(templates.iter())
            .map(|name| (*name).to_string())
            .collect();
        let names = rule_names(&reported_rules(&router, &pull_request_id).await);
        assert_eq!(
            names, expected,
            "case {removed:?} deleted: expected approvalRules {expected:?}, got {names:?}"
        );
    }
}
