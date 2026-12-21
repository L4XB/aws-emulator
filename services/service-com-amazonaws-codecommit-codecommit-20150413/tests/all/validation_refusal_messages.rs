// SPDX-License-Identifier: CC0-1.0

//! What a REFUSED request's message says, over the wire: awsJson1_1 requests through
//! the router that serves the real emulator (the wire harness, the pull request fixture
//! and the valid template document all come from the sibling suites rather than a second
//! copy of either).
//!
//! The rule under test: a refusal carries the message CodeCommit words that error class
//! with — its fixed text exactly, and its variable parts taken from the request or from
//! the service's own state. Four classes are pinned here, one per table:
//!
//! * `InvalidFileModeException` for a `fileMode` outside `FileModeTypeEnum`
//!   (`smithy_query(query="shape",shape="FileModeTypeEnum")`: EXECUTABLE, NORMAL,
//!   SYMLINK) — the same sentence on every write path that reads the member, pointing
//!   the caller at the published list of permissions;
//! * `InvalidOrderException` for an `order` outside `OrderEnum`
//!   (`smithy_query(query="shape",shape="OrderEnum")`: ascending, descending) — the
//!   sentence that NAMES both accepted values;
//! * `InvalidApprovalRuleTemplateDescriptionException` for a description past
//!   `ApprovalRuleTemplateDescription`'s modelled maximum
//!   (`smithy_query(query="shape",shape="ApprovalRuleTemplateDescription")`: length
//!   0..1000) — the sentence that states that maximum;
//! * `RevisionNotCurrentException` for a request made against a revision the pull
//!   request has moved past — the sentence that carries the revision the pull request
//!   holds NOW, read from the service's own state.
//!
//! Each table spans what its rule generalises over (the spelling and shape of the value
//! outside the enum, every operation that reads the member, several lengths past the
//! bound) rather than one recorded call, and each table also shows the values that ARE
//! accepted being served — so a row refuses the VALUE, not the request around it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::approval_rule_templates::document;
use crate::harness::{error_with_message, revision_not_current};
use crate::pull_request_comments::pull_request_on;
use crate::repository_lifecycle::{base64, emulator, ok, string_at};

/// The status every error asserted here models (`errorKind: client`, `httpError: 400`
/// defaulted, on each of these error shapes).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The members of `FileModeTypeEnum`, which are the permissions a write may carry
/// (`smithy_query(query="shape",shape="FileModeTypeEnum")`).
const FILE_MODES: [&str; 3] = ["EXECUTABLE", "NORMAL", "SYMLINK"];

/// The members of `OrderEnum`, the directions a listing may be sorted in
/// (`smithy_query(query="shape",shape="OrderEnum")`).
const ORDERS: [&str; 2] = ["ascending", "descending"];

/// `ApprovalRuleTemplateDescription`'s modelled maximum
/// (`smithy_query(query="shape",shape="ApprovalRuleTemplateDescription")`: length
/// 0..1000), which is the number the refusal of a longer description states.
const MAX_DESCRIPTION_CHARACTERS: usize = 1000;

/// The sentence CodeCommit answers `InvalidFileModeException` with, written out here
/// rather than read off the crate so the WORDING is what these rows are held to.
const INVALID_FILE_MODE: &str =
    "The file mode permission is not valid. For a list of valid file mode permissions, see the \
     AWS CodeCommit API Reference.";

/// The sentence CodeCommit answers `InvalidOrderException` with: the values the member
/// accepts, and nothing of the request.
const INVALID_ORDER: &str = "Valid order values are ascending, descending";

/// The sentence CodeCommit answers `InvalidApprovalRuleTemplateDescriptionException`
/// with, around the maximum a description may not exceed.
fn description_too_long(max_characters: usize) -> String {
    format!(
        "The description of the approval rule template is not valid. Approval rule descriptions \
         cannot exceed following number of characters: {max_characters}"
    )
}

/// Values that are NOT members of `FileModeTypeEnum`. Rows differ along what makes each
/// one fall outside it: a permission CodeCommit does not model (the two the behavioural
/// corpus drove, spelled both ways), a member of the enum in the wrong case, one with
/// trailing space, a numeric git mode, a directory, and the empty string.
const FILE_MODES_OUTSIDE_THE_ENUM: [&str; 7] = [
    "READ_ONLY",
    "READONLY",
    "normal",
    "SYMLINK ",
    "100644",
    "DIRECTORY",
    "",
];

/// Values that are NOT members of `OrderEnum`: a direction CodeCommit does not model, a
/// member of the enum in the wrong case, an abbreviation, one with trailing space, and
/// the empty string.
const ORDERS_OUTSIDE_THE_ENUM: [&str; 5] = ["upward", "ASCENDING", "desc", "ascending ", ""];

/// A repository with one commit on `main`, and that commit's id — the parent every write
/// below is made against.
async fn repository_with_a_commit(router: &MultiServiceRouter, name: &str) -> String {
    ok(router, "CreateRepository", &json!({ "repositoryName": name })).await;
    let seeded = ok(
        router,
        "PutFile",
        &json!({
            "repositoryName": name,
            "branchName": "main",
            "filePath": "README.md",
            "fileContent": base64(b"the first version"),
        }),
    )
    .await;
    string_at(&seeded, "/commitId")
}

#[tokio::test]
async fn a_file_mode_outside_the_enum_is_refused_with_the_published_list_sentence() {
    let router = emulator();
    let tip = repository_with_a_commit(&router, "file-mode-refusal-messages").await;

    for file_mode in FILE_MODES_OUTSIDE_THE_ENUM {
        // The two operations that write a file and read a `fileMode` for it: one file,
        // and a list of them.
        let requests: [(&str, Value); 2] = [
            (
                "PutFile",
                json!({
                    "repositoryName": "file-mode-refusal-messages",
                    "branchName": "main",
                    "filePath": "added.txt",
                    "fileContent": base64(b"content"),
                    "fileMode": file_mode,
                    "parentCommitId": tip,
                }),
            ),
            (
                "CreateCommit",
                json!({
                    "repositoryName": "file-mode-refusal-messages",
                    "branchName": "main",
                    "parentCommitId": tip,
                    "putFiles": [{
                        "filePath": "added.txt",
                        "fileContent": base64(b"content"),
                        "fileMode": file_mode,
                    }],
                }),
            ),
        ];
        for (operation, body) in requests {
            let case = format!("{operation} / {file_mode:?}");
            let (code, message) =
                error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
            assert_eq!(
                code, "InvalidFileModeException",
                "case {case:?}: expected InvalidFileModeException, got {code:?} saying {message:?}"
            );
            assert_eq!(
                message, INVALID_FILE_MODE,
                "case {case:?}: expected {INVALID_FILE_MODE:?}, got {message:?}"
            );
        }
    }

    // Every member of the enum IS served on the same path, and the mode is read back
    // off the stored file — so the rows above refused the value, not the request.
    let mut parent = tip;
    for file_mode in FILE_MODES {
        let path = format!("{}.txt", file_mode.to_ascii_lowercase());
        let written = ok(
            &router,
            "PutFile",
            &json!({
                "repositoryName": "file-mode-refusal-messages",
                "branchName": "main",
                "filePath": path,
                "fileContent": base64(file_mode.as_bytes()),
                "fileMode": file_mode,
                "parentCommitId": parent,
            }),
        )
        .await;
        parent = string_at(&written, "/commitId");
        let read = ok(
            &router,
            "GetFile",
            &json!({
                "repositoryName": "file-mode-refusal-messages",
                "filePath": path,
                "commitSpecifier": parent,
            }),
        )
        .await;
        let stored = string_at(&read, "/fileMode");
        assert_eq!(
            stored, file_mode,
            "case {file_mode:?}: expected the stored file mode {file_mode}, got {stored:?}"
        );
    }
}

#[tokio::test]
async fn an_order_outside_the_enum_is_refused_with_the_sentence_naming_both_values() {
    let router = emulator();
    for name in ["order-refusal-one", "order-refusal-two"] {
        ok(&router, "CreateRepository", &json!({ "repositoryName": name })).await;
    }

    for order in ORDERS_OUTSIDE_THE_ENUM {
        // The member is read on its own and beside a `sortBy`, so a row cannot pass by
        // being refused for the other sort member instead.
        for sort_by in [Value::Null, json!("repositoryName")] {
            let mut body = json!({ "order": order });
            if !sort_by.is_null() {
                body["sortBy"] = sort_by.clone();
            }
            let case = format!("{order:?} / sortBy {sort_by}");
            let (code, message) =
                error_with_message(&router, "ListRepositories", &body, CLIENT_ERROR_STATUS).await;
            assert_eq!(
                code, "InvalidOrderException",
                "case {case:?}: expected InvalidOrderException, got {code:?} saying {message:?}"
            );
            assert_eq!(
                message, INVALID_ORDER,
                "case {case:?}: expected {INVALID_ORDER:?}, got {message:?}"
            );
        }
    }

    // Both members of the enum ARE served, and each lists the repositories this account
    // holds — so the rows above refused the value, not the listing.
    for order in ORDERS {
        let listed = ok(&router, "ListRepositories", &json!({ "order": order })).await;
        let names: Vec<String> = listed
            .get("repositories")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {order:?}: no repositories in {listed}"))
            .iter()
            .map(|pair| string_at(pair, "/repositoryName"))
            .collect();
        assert_eq!(
            names.len(),
            2,
            "case {order:?}: expected both repositories, got {names:?}"
        );
    }
}

#[tokio::test]
async fn a_template_description_past_the_modelled_maximum_states_that_maximum() {
    let router = emulator();
    let content = document(1);

    // The bound itself is served and read back whole, so the rows below are about the
    // length past it rather than about long text.
    let at_the_bound = "d".repeat(MAX_DESCRIPTION_CHARACTERS);
    ok(
        &router,
        "CreateApprovalRuleTemplate",
        &json!({
            "approvalRuleTemplateName": "description-at-the-bound",
            "approvalRuleTemplateContent": content,
            "approvalRuleTemplateDescription": at_the_bound,
        }),
    )
    .await;
    let read = ok(
        &router,
        "GetApprovalRuleTemplate",
        &json!({ "approvalRuleTemplateName": "description-at-the-bound" }),
    )
    .await;
    let stored = string_at(&read, "/approvalRuleTemplate/approvalRuleTemplateDescription");
    assert_eq!(
        stored.chars().count(),
        MAX_DESCRIPTION_CHARACTERS,
        "a description at the bound reads back whole, got {} characters",
        stored.chars().count()
    );

    // Rows differ along how far past the bound the description runs, and along the
    // operation that reads it: the create that carries one, and the update that
    // replaces it.
    for past in [1_usize, 2, 500, 3_096] {
        let description = "z".repeat(MAX_DESCRIPTION_CHARACTERS + past);
        let requests: [(&str, Value); 2] = [
            (
                "CreateApprovalRuleTemplate",
                json!({
                    "approvalRuleTemplateName": format!("description-past-{past}"),
                    "approvalRuleTemplateContent": content,
                    "approvalRuleTemplateDescription": description,
                }),
            ),
            (
                "UpdateApprovalRuleTemplateDescription",
                json!({
                    "approvalRuleTemplateName": "description-at-the-bound",
                    "approvalRuleTemplateDescription": description,
                }),
            ),
        ];
        for (operation, body) in requests {
            let case = format!("{operation} / {} characters", description.chars().count());
            let (code, message) =
                error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
            assert_eq!(
                code, "InvalidApprovalRuleTemplateDescriptionException",
                "case {case:?}: expected InvalidApprovalRuleTemplateDescriptionException, got \
                 {code:?} saying {message:?}"
            );
            assert_eq!(
                message,
                description_too_long(MAX_DESCRIPTION_CHARACTERS),
                "case {case:?}: expected the sentence stating the maximum, got {message:?}"
            );
        }
    }

    // The over-length creates recorded nothing: the template the bound-length create
    // made is still the only one.
    let listed = ok(&router, "ListApprovalRuleTemplates", &json!({})).await;
    let names: Vec<String> = listed
        .get("approvalRuleTemplateNames")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("no approvalRuleTemplateNames in {listed}"))
        .iter()
        .map(|name| name.as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        names,
        vec!["description-at-the-bound".to_string()],
        "a refused description creates no template, got {names:?}"
    );
}

/// The `revisionId` a pull request currently holds, as `GetPullRequest` reports it.
async fn current_revision(router: &MultiServiceRouter, pull_request_id: &str) -> String {
    let read = ok(
        router,
        "GetPullRequest",
        &json!({ "pullRequestId": pull_request_id }),
    )
    .await;
    string_at(&read, "/pullRequest/revisionId")
}

#[tokio::test]
async fn a_request_against_a_superseded_revision_is_told_the_current_one() {
    let router = emulator();
    let pr = pull_request_on(&router, "superseded-revision-messages").await;
    let superseded = current_revision(&router, &pr.pull_request_id).await;

    // A commit on the source branch moves the pull request on, so the revision read
    // above is one the pull request has moved PAST — the state the refusal is about,
    // reached through the implemented write path rather than by fabricating a digest.
    ok(
        &router,
        "PutFile",
        &json!({
            "repositoryName": pr.repository,
            "branchName": "feature",
            "filePath": "another.txt",
            "fileContent": base64(b"a further change to review"),
            "parentCommitId": pr.after_commit,
        }),
    )
    .await;
    let current = current_revision(&router, &pr.pull_request_id).await;
    assert_ne!(
        current, superseded,
        "a commit on the source branch must move the revision, got {current}"
    );

    // Every operation that takes a `revisionId` of a pull request answers the same
    // sentence for a revision it has moved past, and each names the revision the pull
    // request holds NOW.
    let requests: [(&str, Value); 3] = [
        (
            "OverridePullRequestApprovalRules",
            json!({
                "pullRequestId": pr.pull_request_id,
                "revisionId": superseded,
                "overrideStatus": "OVERRIDE",
            }),
        ),
        (
            "UpdatePullRequestApprovalState",
            json!({
                "pullRequestId": pr.pull_request_id,
                "revisionId": superseded,
                "approvalState": "APPROVE",
            }),
        ),
        (
            "EvaluatePullRequestApprovalRules",
            json!({
                "pullRequestId": pr.pull_request_id,
                "revisionId": superseded,
            }),
        ),
    ];
    for (operation, body) in requests {
        let (code, message) =
            error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
        assert_eq!(
            code, "RevisionNotCurrentException",
            "case {operation:?}: expected RevisionNotCurrentException, got {code:?} saying \
             {message:?}"
        );
        assert_eq!(
            message,
            revision_not_current(&current),
            "case {operation:?}: expected the sentence carrying the current revision, got \
             {message:?}"
        );
        // The same assertion stated as the properties the text has to hold: it carries
        // the revision the pull request holds now, not the one the request named.
        assert!(
            message.contains(&current) && !message.contains(&superseded),
            "case {operation:?}: the message must name the current revision and not the \
             superseded one, got {message:?}"
        );
    }

    // None of those calls recorded anything: the rules are still in force.
    let override_state = ok(
        &router,
        "GetPullRequestOverrideState",
        &json!({
            "pullRequestId": pr.pull_request_id,
            "revisionId": current,
        }),
    )
    .await;
    assert_eq!(
        override_state.get("overridden").and_then(Value::as_bool),
        Some(false),
        "a refused override sets nothing aside, got {override_state}"
    );
}
