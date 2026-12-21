// SPDX-License-Identifier: CC0-1.0

//! The two members a READ of a build project resolves that a write of it does not, driven
//! over the wire the router serves.
//!
//! Two rules:
//!
//! * **A report of a project states its TAG SET.** `Project$tags` is a list the model bounds
//!   at `@length(min: 0, max: 50)`, so the empty list is a tag set a project may hold, and
//!   `BatchGetProjects` states the set the project holds — present and empty for one created
//!   with no tag — rather than dropping the member and leaving a client to tell "no tags" from
//!   "tags not reported". The calls that WRITE the project answer the record they stored and
//!   nothing more.
//! * **A project's `encryptionKey` is stored as the key's ARN.** The member is documented as
//!   "either the Amazon Resource Name (ARN) of the CMK or, if available, the CMK's alias
//!   (using the format `alias/<alias-name>`)", so the bare alias form is accepted on input and
//!   the record states the alias's own ARN —
//!   `arn:<partition>:kms:<region>:<account>:alias/<alias-name>`, whose partition, Region and
//!   account are the caller's own and whose alias name is the request's — while a value that
//!   already is an ARN is stored as given. A build inherits whichever key it runs with,
//!   resolved the same way, so `encryptionKeyOverride` in the alias form reaches the build as
//!   that alias's ARN too.

use serde_json::{json, Value};

use super::project_build_lifecycle::{call, create_project, emulator, REGION};

/// The ARN of the KMS alias `alias/<name>` in the Region and account every call below is made
/// in — the form a stored key reference takes.
fn alias_arn(name: &str) -> String {
    format!(
        "arn:aws:kms:{REGION}:{}:alias/{name}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The project `name` as `BatchGetProjects` reports it.
async fn read_project(router: &smithy_server_runtime::MultiServiceRouter, name: &str) -> Value {
    let (status, response) = call(router, "BatchGetProjects", json!({"names": [name]})).await;
    assert_eq!(
        status, 200,
        "BatchGetProjects {name:?}: expected 200, got {status} with {response}"
    );
    response["projects"][0].clone()
}

/// RULE: `BatchGetProjects` states the tag set a project holds, which for a project created
/// with no tag is the empty list — while the create that stored it answers the record it
/// stored, with no `tags` member at all.
///
/// The rows differ along what the rule generalises over: a project created with no `tags`
/// member, one created with the empty list, and ones created with one and with several tags,
/// so the member a read states is the SET the project holds rather than a fixed value.
#[tokio::test]
async fn a_read_of_a_project_states_the_tag_set_it_holds() {
    // (case, the `tags` the create carries, the set a read must report)
    let rows: Vec<(&str, Option<Value>, Value)> = vec![
        ("a project created with no tags member", None, json!([])),
        (
            "a project created with the empty tag list",
            Some(json!([])),
            json!([]),
        ),
        (
            "a project created with one tag",
            Some(json!([{"key": "team", "value": "platform"}])),
            json!([{"key": "team", "value": "platform"}]),
        ),
        (
            "a project created with several tags",
            Some(json!([
                {"key": "team", "value": "platform"},
                {"key": "cost-centre", "value": "4711"},
            ])),
            json!([
                {"key": "team", "value": "platform"},
                {"key": "cost-centre", "value": "4711"},
            ]),
        ),
    ];

    for (index, (case, tags, expected)) in rows.into_iter().enumerate() {
        let router = emulator();
        let name = format!("tagged-project-{index:02}");
        let extra = match &tags {
            Some(stated) => json!({"tags": stated}),
            None => json!({}),
        };
        let created = create_project(&router, &name, extra).await;
        // The write answers the record it stored: a create that named no tag names none.
        if tags.is_none() {
            assert_eq!(
                created.get("tags"),
                None,
                "case {case:?}: CreateProject must answer the record it stored, got {created}"
            );
        }

        let read = read_project(&router, &name).await;
        assert_eq!(
            read["tags"], expected,
            "case {case:?}: expected the tag set {expected}, got {read}"
        );
    }
}

/// RULE: a project's `encryptionKey` is stored as the key's ARN — the `alias/<alias-name>`
/// form expanded to the alias's own ARN in the caller's partition, Region and account, and a
/// value that already is an ARN as given — and the build a start mints carries the key it runs
/// with, resolved the same way.
///
/// The rows differ along what the rule generalises over: the FORM the key is named in (an
/// alias, a key ARN, an alias ARN, no key at all), the alias NAME (including the managed one
/// and a name carrying the path separator an alias may hold), and whether the key reaches the
/// build from the project or from the start's own override.
#[tokio::test]
async fn a_project_stores_the_arn_of_the_key_it_was_given() {
    // (case, the `encryptionKey` the create carries, the `encryptionKeyOverride` the start
    // carries, the key the project must report, the key the build must report)
    type Row = (
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
        String,
        String,
    );
    let rows: Vec<Row> = vec![
        (
            "a key named by its alias",
            Some("alias/build-artifacts"),
            None,
            alias_arn("build-artifacts"),
            alias_arn("build-artifacts"),
        ),
        (
            // An alias name may carry `/` after its prefix, which is how the managed keys are
            // named: the whole name travels into the ARN's resource.
            "a managed key named by its alias",
            Some("alias/aws/s3"),
            None,
            alias_arn("aws/s3"),
            alias_arn("aws/s3"),
        ),
        (
            "a key named by its own ARN",
            Some("arn:aws:kms:us-west-2:000000000000:key/9b0cb8a6-0d11-4a4a-9f4f-1d34d2a1f3c7"),
            None,
            "arn:aws:kms:us-west-2:000000000000:key/9b0cb8a6-0d11-4a4a-9f4f-1d34d2a1f3c7"
                .to_string(),
            "arn:aws:kms:us-west-2:000000000000:key/9b0cb8a6-0d11-4a4a-9f4f-1d34d2a1f3c7"
                .to_string(),
        ),
        (
            // Already the resource the alias form resolves to, so nothing is expanded twice.
            "a key named by its ALIAS ARN",
            Some("arn:aws:kms:us-west-2:000000000000:alias/given-as-an-arn"),
            None,
            "arn:aws:kms:us-west-2:000000000000:alias/given-as-an-arn".to_string(),
            "arn:aws:kms:us-west-2:000000000000:alias/given-as-an-arn".to_string(),
        ),
        (
            "no key at all, which is the account's managed object-store key",
            None,
            None,
            alias_arn("aws/s3"),
            alias_arn("aws/s3"),
        ),
        (
            "a start overriding the project's key with an alias",
            Some("alias/project-key"),
            Some("alias/build-key"),
            alias_arn("project-key"),
            alias_arn("build-key"),
        ),
    ];

    for (index, (case, configured, overridden, project_key, build_key)) in
        rows.iter().enumerate()
    {
        let router = emulator();
        let name = format!("keyed-project-{index:02}");
        let extra = match configured {
            Some(key) => json!({"encryptionKey": key}),
            None => json!({}),
        };
        let created = create_project(&router, &name, extra).await;
        assert_eq!(
            created["encryptionKey"],
            json!(project_key),
            "case {case:?}: CreateProject must store the key as {project_key:?}, got {created}"
        );

        let read = read_project(&router, &name).await;
        assert_eq!(
            read["encryptionKey"],
            json!(project_key),
            "case {case:?}: BatchGetProjects must report the stored key, got {read}"
        );

        let mut request = json!({"projectName": name});
        if let (Value::Object(members), Some(key)) = (&mut request, overridden) {
            members.insert("encryptionKeyOverride".to_string(), json!(key));
        }
        let (status, started) = call(&router, "StartBuild", request.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartBuild {request} expected 200, got {status} with {started}"
        );
        assert_eq!(
            started["build"]["encryptionKey"],
            json!(build_key),
            "case {case:?}: the build must run with {build_key:?}, got {started}"
        );
    }
}
