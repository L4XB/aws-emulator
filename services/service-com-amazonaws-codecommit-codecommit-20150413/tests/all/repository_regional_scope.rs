// SPDX-License-Identifier: CC0-1.0

//! The REGION a repository is reachable in, driven as awsJson1_1 requests through the
//! router that serves the real emulator.
//!
//! The rule under test: a repository exists in the Region that created it and nowhere
//! else. Its ARN names that Region, and so every other Region's endpoint holds no such
//! repository: a request addressed there is answered with the modelled
//! `RepositoryDoesNotExistException` ("The specified repository does not exist", client,
//! 400) exactly as it is for a name no repository of the account ever had, nothing of the
//! repository is read, and nothing of it is changed. The reads that report per repository
//! rather than refusing — the listing and the batch read — report the repositories of the
//! Region they were addressed to, and the delete removes nothing anywhere else.
//!
//! The table spans what the rule generalises over: the Region pair (both directions, and
//! Regions of different name lengths), the way the request ADDRESSES the repository (by
//! `repositoryName`, by the `oldName` of a rename, by the `resourceArn` of a tagging
//! call), and whether the call reads metadata, reads contents or writes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_lifecycle::{base64, emulator, string_at, REGION};
use crate::wire::{call_as_in_region, ok_as_in_region, DEFAULT_ACCESS_KEY_ID};

/// The modelled refusal every cross-Region call below carries.
const NO_REPOSITORY: &str = "RepositoryDoesNotExistException";

/// Every client error of this `awsJson1_1` service carries this status.
const CLIENT_STATUS: u16 = 400;

/// The code of an awsJson error answer, without its namespace.
fn code_of(case: &str, payload: &Value) -> String {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .map(|shape| shape.rsplit('#').next().unwrap_or(shape).to_string())
        .unwrap_or_else(|| panic!("case {case:?}: no __type in {payload}"))
}

/// A repository of `region` holding one file on `main`, answered as its ARN and the tip
/// of that branch (what a later write on it is made a child of).
async fn given_repository(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
) -> (String, String) {
    let created = ok_as_in_region(
        router,
        DEFAULT_ACCESS_KEY_ID,
        region,
        "CreateRepository",
        &json!({ "repositoryName": name }),
    )
    .await;
    let written = ok_as_in_region(
        router,
        DEFAULT_ACCESS_KEY_ID,
        region,
        "PutFile",
        &json!({
            "repositoryName": name,
            "branchName": "main",
            "filePath": "README.md",
            "fileContent": base64(b"the stored bytes"),
        }),
    )
    .await;
    (
        string_at(&created, "/repositoryMetadata/Arn"),
        string_at(&written, "/commitId"),
    )
}

/// RULE: every call that addresses ONE repository by name is answered by the Region
/// holding it and refused by every other Region, whichever member carries the address and
/// whether the call reads or writes.
#[tokio::test]
async fn another_regions_endpoint_holds_no_repository_of_this_region() {
    let router = emulator();

    // (the Region that holds the repository, the Region the call is addressed to)
    let regions = [
        (REGION, "eu-west-1"),
        ("eu-west-1", REGION),
        ("ap-southeast-4", "us-east-1"),
    ];

    for (home, elsewhere) in regions {
        let name = format!("regional-{home}");
        let (arn, tip) = given_repository(&router, home, &name).await;

        // (what the call is, the operation, the body addressing the repository)
        let calls: Vec<(&str, &str, Value)> = vec![
            (
                "a metadata read",
                "GetRepository",
                json!({ "repositoryName": name }),
            ),
            (
                "a content read",
                "GetFile",
                json!({ "repositoryName": name, "filePath": "README.md" }),
            ),
            (
                "a reference read",
                "GetBranch",
                json!({ "repositoryName": name, "branchName": "main" }),
            ),
            (
                "a reference listing",
                "ListBranches",
                json!({ "repositoryName": name }),
            ),
            (
                "a content write",
                "PutFile",
                json!({
                    "repositoryName": name,
                    "branchName": "main",
                    "filePath": "added.md",
                    "fileContent": base64(b"a write from the wrong Region"),
                    "parentCommitId": tip,
                }),
            ),
            (
                "a metadata write",
                "UpdateRepositoryDescription",
                json!({ "repositoryName": name, "repositoryDescription": "from elsewhere" }),
            ),
            (
                "a tagging call, addressed by the repository's ARN",
                "TagResource",
                json!({ "resourceArn": arn, "tags": {"team": "platform"} }),
            ),
            (
                "a read of the key the repository is encrypted under",
                "UpdateRepositoryEncryptionKey",
                json!({ "repositoryName": name, "kmsKeyId": "alias/aws/codecommit" }),
            ),
        ];

        for (what, operation, body) in calls {
            let case = format!("{what} of a {home} repository, addressed to {elsewhere}");
            let (status, payload) =
                call_as_in_region(&router, DEFAULT_ACCESS_KEY_ID, elsewhere, operation, &body)
                    .await;
            assert_eq!(
                (status, code_of(&case, &payload).as_str()),
                (CLIENT_STATUS, NO_REPOSITORY),
                "case {case:?}: expected {NO_REPOSITORY}, got {status} with {payload}"
            );
            // The SAME call is served by the Region that holds the repository, so the
            // refusal is about the endpoint and not about the request.
            ok_as_in_region(&router, DEFAULT_ACCESS_KEY_ID, home, operation, &body).await;
        }

        // A rename is addressed by the name the ACCOUNT holds the repository under, and is
        // refused the same way; it takes a repository of its own, because the served
        // control moves the name every other row addresses.
        let subject = format!("regional-rename-{home}");
        let renamed = format!("{subject}-renamed");
        given_repository(&router, home, &subject).await;
        let rename = json!({ "oldName": subject, "newName": renamed });
        let case = format!("a rename of a {home} repository, addressed to {elsewhere}");
        let (status, payload) = call_as_in_region(
            &router,
            DEFAULT_ACCESS_KEY_ID,
            elsewhere,
            "UpdateRepositoryName",
            &rename,
        )
        .await;
        assert_eq!(
            (status, code_of(&case, &payload).as_str()),
            (CLIENT_STATUS, NO_REPOSITORY),
            "case {case:?}: expected {NO_REPOSITORY}, got {status} with {payload}"
        );
        // The refused rename changed nothing: the repository still answers to the name it
        // was created under, in its own Region, and the name it would have taken is held by
        // nothing.
        ok_as_in_region(
            &router,
            DEFAULT_ACCESS_KEY_ID,
            home,
            "GetRepository",
            &json!({ "repositoryName": subject }),
        )
        .await;
        let (status, gone) = call_as_in_region(
            &router,
            DEFAULT_ACCESS_KEY_ID,
            home,
            "GetRepository",
            &json!({ "repositoryName": renamed }),
        )
        .await;
        assert_eq!(
            (status, code_of(&case, &gone).as_str()),
            (CLIENT_STATUS, NO_REPOSITORY),
            "case {case:?}: the new name must be held by nothing, got {status} with {gone}"
        );
        // The same rename is served by the Region that holds the repository.
        ok_as_in_region(
            &router,
            DEFAULT_ACCESS_KEY_ID,
            home,
            "UpdateRepositoryName",
            &rename,
        )
        .await;
    }
}

/// RULE: the reads that report PER repository report the repositories of the Region they
/// were addressed to, and the delete — which models no such refusal and reports what it
/// removed — removes nothing in any other Region.
#[tokio::test]
async fn a_listing_a_batch_read_and_a_delete_see_only_their_own_region() {
    let router = emulator();
    let home = REGION;
    let elsewhere = "eu-west-1";
    given_repository(&router, home, "regional-listing-here").await;
    given_repository(&router, elsewhere, "regional-listing-there").await;

    // Each Region lists its own repository and only that one.
    for (region, held, other) in [
        (home, "regional-listing-here", "regional-listing-there"),
        (elsewhere, "regional-listing-there", "regional-listing-here"),
    ] {
        let listed = ok_as_in_region(
            &router,
            DEFAULT_ACCESS_KEY_ID,
            region,
            "ListRepositories",
            &json!({}),
        )
        .await;
        let names: Vec<String> = listed
            .get("repositories")
            .and_then(Value::as_array)
            .unwrap_or(&Vec::new())
            .iter()
            .filter_map(|entry| entry.get("repositoryName").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        assert_eq!(
            names,
            vec![held.to_string()],
            "case \"a listing in {region}\": expected only {held:?}, got {listed}"
        );

        // The batch read reports the name of the other Region's repository as one this
        // endpoint holds none for, rather than refusing the whole call.
        let batch = ok_as_in_region(
            &router,
            DEFAULT_ACCESS_KEY_ID,
            region,
            "BatchGetRepositories",
            &json!({ "repositoryNames": [held, other] }),
        )
        .await;
        let found: Vec<String> = batch
            .get("repositories")
            .and_then(Value::as_array)
            .unwrap_or(&Vec::new())
            .iter()
            .filter_map(|entry| entry.get("repositoryName").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        assert_eq!(
            found,
            vec![held.to_string()],
            "case \"a batch read in {region}\": expected only {held:?}, got {batch}"
        );
        assert_eq!(
            batch
                .get("repositoriesNotFound")
                .and_then(Value::as_array)
                .map(|names| names
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect::<Vec<_>>()),
            Some(vec![other.to_string()]),
            "case \"a batch read in {region}\": the other Region's name must be reported as not \
             found, got {batch}"
        );
    }

    // A delete addressed to the wrong Region removes nothing and reports nothing, and the
    // repository is still served by its own Region.
    let untouched = ok_as_in_region(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        elsewhere,
        "DeleteRepository",
        &json!({ "repositoryName": "regional-listing-here" }),
    )
    .await;
    assert_eq!(
        untouched.get("repositoryId"),
        None,
        "case \"a delete addressed to the wrong Region\": nothing must be reported removed, got \
         {untouched}"
    );
    ok_as_in_region(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        home,
        "GetRepository",
        &json!({ "repositoryName": "regional-listing-here" }),
    )
    .await;

    // Its own Region's delete does remove it.
    let removed = ok_as_in_region(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        home,
        "DeleteRepository",
        &json!({ "repositoryName": "regional-listing-here" }),
    )
    .await;
    assert!(
        removed.get("repositoryId").and_then(Value::as_str).is_some(),
        "case \"a delete in the repository's own Region\": the id removed must be reported, got \
         {removed}"
    );
}
