// SPDX-License-Identifier: CC0-1.0

//! What a REPLACING update records for a resource that an earlier in-place update already
//! changed, and what becomes of the content the replaced physical resource still holds — end to
//! end over the awsQuery wire, with Amazon S3 answering for the bucket.
//!
//! RULE under test: **an update that asks a resource for a value one of its create-only
//! properties cannot take REPLACES it, so every event the stack records for that logical id in
//! that update belongs to the UPDATE family — `UPDATE_IN_PROGRESS` carrying the sentence that
//! announces a new physical resource, `UPDATE_IN_PROGRESS` reporting that create initiated, then
//! `UPDATE_COMPLETE` carrying the NEW physical id — however many in-place updates preceded it;
//! and what becomes of the physical resource it superseded is that resource's own
//! `UpdateReplacePolicy` and not its `DeletionPolicy`: `Retain` asks the owning service for
//! NOTHING and records one `DELETE_SKIPPED` against the old physical id, so everything that
//! resource holds survives the update untouched, while any other value deletes it and records
//! `DELETE_IN_PROGRESS` then `DELETE_COMPLETE`.**
//!
//! Sources: "With the `UpdateReplacePolicy` attribute you can specify how CloudFormation handles
//! the replacement of the resource" and `Retain` "keeps the resource without deleting" it;
//! `crate::state::resource_status_reasons` carries the two fixed reasons a replacement records,
//! and `crate::state::deletion_policy` the values the attribute takes.
//!
//! Why it matters: a client that reads `DescribeStackEvents` to decide what an update did cannot
//! tell a replacement from a first create unless the rows belong to the UPDATE family and carry
//! the replacement sentence; and a template that renames a bucket under `UpdateReplacePolicy`
//! `Retain` — the documented way to carry data across a rename — loses that data if the cleanup
//! issues a delete at all. On content the owning service would refuse to delete, that delete also
//! turns a successful rename into a failure report about a resource the template asked to be kept.
//!
//! The rows differ along what the rule generalises over: WHAT the replaced bucket still holds
//! (nothing, several objects under prefixes, and several versions of one key behind a delete
//! marker — the shape whose delete Amazon S3 refuses), whether an in-place update ran against
//! that same logical resource before the replacement (turning versioning on, which is what makes
//! the versions above possible), and the `(DeletionPolicy, UpdateReplacePolicy)` pair the
//! declaration carries, including a pair whose two values DISAGREE in each direction — which is
//! what says the cleanup reads the replacement attribute rather than the deletion one.
//!
//! Nothing here sleeps for a span: a stack's terminal status is due at an INSTANT this service
//! records, so every wait LOOKS AGAIN until the stack reports a status no operation is in flight
//! in (`crate::harness::settled_stack_status`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{
    deletion_policy, resource_status, status, RESOURCE_CREATION_INITIATED,
    RESOURCE_REPLACEMENT_IN_PROGRESS,
};

use crate::harness::{
    call, create_stack, member, router, settled_stack_status, xml_blocks, xml_text, REGION,
};
use crate::stack_resource_provisioning::s3;

/// The logical id the replaced bucket is declared under in every revision below.
const LOGICAL_ID: &str = "Store";

/// The tag every revision declares on the bucket, so the declaration a row replaces carries
/// properties beside the name — exactly as a template that renames a bucket in use does.
const TAG_KEY: &str = "Owner";
const TAG_VALUE: &str = "replaced-bucket-content-retention";

/// The bytes stored at `key`, so an object read back after the update is recognisably the one
/// the write before it put there.
fn bytes_at(key: &str) -> String {
    format!("the bytes stored at {key}")
}

/// One `StackEvent` of one logical resource, reduced to the three members a replacement is read
/// through.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Event {
    status: String,
    reason: Option<String>,
    physical_id: Option<String>,
}

/// EVERY event the stack has recorded for `LOGICAL_ID`, oldest first and in no family at all:
/// an assertion about a replacement is about the rows the replacement ADDS, so the reader keeps
/// the `CREATE_*` rows of the revisions before it too and the caller slices off the tail.
async fn events(case: &str, router: &MultiServiceRouter, stack: &str) -> Vec<Event> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents must answer 200, got {code} {body}"
    );
    let mut recorded: Vec<Event> = xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "LogicalResourceId").as_deref() == Some(LOGICAL_ID))
        .map(|event| Event {
            status: xml_text(event, "ResourceStatus").unwrap_or_default(),
            reason: xml_text(event, "ResourceStatusReason"),
            physical_id: xml_text(event, "PhysicalResourceId"),
        })
        .collect();
    // `DescribeStackEvents` answers "events ... with the most recently added events first".
    recorded.reverse();
    recorded
}

/// Whether Amazon S3 still holds `bucket`, read through that service's own wire.
async fn bucket_is_held(case: &str, router: &MultiServiceRouter, bucket: &str) -> bool {
    let head = s3(router, "HEAD", &format!("/{bucket}"), b"").await;
    match head.status {
        200 => true,
        404 => false,
        other => panic!(
            "case {case:?}: a HEAD of {bucket:?} must answer 200 or 404, got {other} {}",
            head.body
        ),
    }
}

/// Every `(key, version id)` Amazon S3 holds in `bucket` — its versions AND its delete markers,
/// which is everything a delete of the bucket would have to take away.
async fn held_versions(
    case: &str,
    router: &MultiServiceRouter,
    bucket: &str,
) -> Vec<(String, String)> {
    let listed = s3(router, "GET", &format!("/{bucket}?versions"), b"").await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: a version listing of {bucket:?} must answer 200, got {} {}",
        listed.status, listed.body
    );
    let mut held = Vec::new();
    for entry in ["Version", "DeleteMarker"] {
        for block in xml_blocks(&listed.body, entry) {
            let Some(key) = xml_text(&block, "Key") else {
                continue;
            };
            held.push((key, xml_text(&block, "VersionId").unwrap_or_default()));
        }
    }
    held.sort();
    held
}

/// The body Amazon S3 answers for the current version of `key`, or `None` where it no longer
/// serves one.
async fn object_body(
    case: &str,
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
) -> Option<String> {
    let read = s3(router, "GET", &format!("/{bucket}/{key}"), b"").await;
    match read.status {
        200 => Some(read.body),
        404 => None,
        other => panic!(
            "case {case:?}: a GET of {bucket:?}/{key:?} must answer 200 or 404, got {other} {}",
            read.body
        ),
    }
}

/// `PutObject` of [`bytes_at`], asserted accepted.
async fn put_object(case: &str, router: &MultiServiceRouter, bucket: &str, key: &str) {
    let written = s3(
        router,
        "PUT",
        &format!("/{bucket}/{key}"),
        bytes_at(key).as_bytes(),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case {case:?}: the write of {key:?} must be accepted, got {} {}",
        written.status, written.body
    );
}

/// `UpdateStack` with one template body, asserted accepted and then waited out: the status the
/// stack settles in comes back.
async fn update_stack(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    template: &str,
) -> String {
    let (code, body) = call(
        router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", template),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the update must be accepted, got {code} {body}"
    );
    settled_stack_status(case, router, REGION, stack).await
}

/// One row: what the replaced bucket holds, whether an in-place update precedes the rename, and
/// the two policy attributes the declaration carries.
struct Row {
    /// What the row is about, named in every assertion.
    case: &'static str,
    /// The stack name, which the two bucket names are derived from.
    stack: &'static str,
    /// The `DeletionPolicy` the declaration carries, `None` where it declares none.
    deletion_policy: Option<&'static str>,
    /// The `UpdateReplacePolicy` the declaration carries — the attribute the rule reads —
    /// `None` where it declares none.
    update_replace_policy: Option<&'static str>,
    /// The object keys written into the bucket after the create settles.
    writes: &'static [&'static str],
    /// Whether an in-place update turns versioning on before the rename: the revision that
    /// changes a property of the resource that is already there, which the replacement's own
    /// rows must not be confused with.
    enables_versioning: bool,
    /// The keys written again once versioning is on, each of which becomes a further version.
    writes_again: &'static [&'static str],
    /// The keys then deleted naming NO version id: on a versioning-enabled bucket that lays a
    /// delete marker and leaves every version behind it stored.
    hides: &'static [&'static str],
    /// Whether the superseded bucket must survive the replacement — true exactly where the
    /// `UpdateReplacePolicy` retains it.
    retains_the_old: bool,
}

impl Row {
    /// The bucket the create provisions, and the one the replacing revision asks for; derived
    /// from the stack so no two rows can collide.
    fn first(&self) -> String {
        format!("{}-one", self.stack)
    }

    fn second(&self) -> String {
        format!("{}-two", self.stack)
    }

    /// One revision's template: the bucket under `name`, carrying the row's policy attributes,
    /// its tag, and `VersioningConfiguration` where `versioned` says this revision declares it.
    fn template(&self, name: &str, versioned: bool) -> String {
        let mut properties = json!({
            "BucketName": name,
            "Tags": [{"Key": TAG_KEY, "Value": TAG_VALUE}],
        });
        if versioned {
            properties
                .as_object_mut()
                .expect("the properties are an object")
                .insert(
                    "VersioningConfiguration".to_string(),
                    json!({"Status": "Enabled"}),
                );
        }
        let mut declaration = json!({"Type": "AWS::S3::Bucket", "Properties": properties});
        let members = declaration
            .as_object_mut()
            .expect("the declaration is an object");
        for (attribute, value) in [
            ("DeletionPolicy", self.deletion_policy),
            ("UpdateReplacePolicy", self.update_replace_policy),
        ] {
            if let Some(value) = value {
                members.insert(attribute.to_string(), Value::String(value.to_string()));
            }
        }
        json!({"Resources": {LOGICAL_ID: declaration}}).to_string()
    }

    /// The keys whose CURRENT version Amazon S3 must still serve out of the old bucket: every
    /// key the row wrote that it did not then hide behind a delete marker.
    fn visible_keys(&self) -> Vec<&'static str> {
        let mut keys: Vec<&'static str> = self
            .writes
            .iter()
            .chain(self.writes_again)
            .copied()
            .filter(|key| !self.hides.contains(key))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }
}

/// The statuses a replacement records for the logical resource: the UPDATE family's three, then
/// what the `UpdateReplacePolicy` owes the superseded physical resource.
fn owed_statuses(retains_the_old: bool) -> Vec<&'static str> {
    let mut owed = vec![
        resource_status::UPDATE_IN_PROGRESS,
        resource_status::UPDATE_IN_PROGRESS,
        resource_status::UPDATE_COMPLETE,
    ];
    if retains_the_old {
        owed.push(resource_status::DELETE_SKIPPED);
    } else {
        owed.extend([
            resource_status::DELETE_IN_PROGRESS,
            resource_status::DELETE_COMPLETE,
        ]);
    }
    owed
}

/// Drive one row: deploy the bucket, fill it, optionally change it in place, then rename it and
/// assert what the replacement recorded and what became of the content the old bucket held.
async fn drive(row: &Row) {
    let case = row.case;
    let router = router();
    let (first, second) = (row.first(), row.second());

    // The revision that CREATES the bucket, under the first name.
    let (code, body) = create_stack(&router, row.stack, &row.template(&first, false), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the create must be accepted, got {code} {body}"
    );
    let created = settled_stack_status(case, &router, REGION, row.stack).await;
    assert_eq!(
        created,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {created:?}"
    );
    assert!(
        bucket_is_held(case, &router, &first).await,
        "case {case:?}: expected Amazon S3 to hold {first:?} after the create"
    );
    for key in row.writes {
        put_object(case, &router, &first, key).await;
    }

    // ...the IN-PLACE revision, where the row has one: the same bucket with another property,
    // which is applied to the resource that is already there.
    if row.enables_versioning {
        let in_place = update_stack(case, &router, row.stack, &row.template(&first, true)).await;
        assert_eq!(
            in_place,
            status::UPDATE_COMPLETE,
            "case {case:?}: expected the in-place update to complete, got {in_place:?}"
        );
        let versioning = s3(&router, "GET", &format!("/{first}?versioning"), b"").await;
        assert_eq!(
            xml_text(&versioning.body, "Status").as_deref(),
            Some("Enabled"),
            "case {case:?}: expected the declared versioning state in force on {first:?}, got {} {}",
            versioning.status,
            versioning.body
        );
        for key in row.writes_again {
            put_object(case, &router, &first, key).await;
        }
        for key in row.hides {
            let hidden = s3(&router, "DELETE", &format!("/{first}/{key}"), b"").await;
            assert_eq!(
                hidden.status, 204,
                "case {case:?}: the delete of {key:?} must be accepted, got {} {}",
                hidden.status, hidden.body
            );
        }
    }

    // What the old bucket holds, and how far its event stream has got, right before the rename.
    let before = held_versions(case, &router, &first).await;
    assert_eq!(
        before.is_empty(),
        row.writes.is_empty() && row.writes_again.is_empty(),
        "case {case:?}: expected {first:?} to hold what the row wrote into it, got {before:?}"
    );
    let baseline = events(case, &router, row.stack).await.len();

    // ...and the revision that asks for ANOTHER name, which is a value the bucket that exists
    // cannot take: the update replaces it.
    let replaced = update_stack(
        case,
        &router,
        row.stack,
        &row.template(&second, row.enables_versioning),
    )
    .await;
    assert_eq!(
        replaced,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the replacing update to complete, got {replaced:?}"
    );

    // Every row the replacement ADDED, which is the whole of what it reported: the UPDATE
    // family's three, then the one cleanup the policy owes — and no `CREATE_*` row at all,
    // because nothing here was created for the first time.
    let recorded = events(case, &router, row.stack).await;
    let added: Vec<Event> = recorded.get(baseline..).unwrap_or_default().to_vec();
    let owed = owed_statuses(row.retains_the_old);
    assert_eq!(
        added
            .iter()
            .map(|event| event.status.as_str())
            .collect::<Vec<&str>>(),
        owed,
        "case {case:?}: expected the replacement to record {owed:?} and nothing else, got \
         {added:?} (the whole stream being {recorded:?})"
    );
    assert_eq!(
        added[0].reason.as_deref(),
        Some(RESOURCE_REPLACEMENT_IN_PROGRESS),
        "case {case:?}: expected the opening row to announce a new physical resource, got {:?}",
        added[0]
    );
    assert_eq!(
        (added[1].reason.as_deref(), added[1].physical_id.as_deref()),
        (Some(RESOURCE_CREATION_INITIATED), Some(second.as_str())),
        "case {case:?}: expected the create of {second:?} to be reported as initiated, got {:?}",
        added[1]
    );
    assert_eq!(
        added[2].physical_id.as_deref(),
        Some(second.as_str()),
        "case {case:?}: expected the completed replacement to carry the new physical id, got {:?}",
        added[2]
    );
    // ...and the row that CONCLUDES the cleanup names the OLD physical resource, carrying no
    // reason: nothing failed, so there is nothing to explain.
    let concluded = added.last().expect("the replacement recorded a conclusion");
    assert_eq!(
        (concluded.physical_id.as_deref(), concluded.reason.as_deref()),
        (Some(first.as_str()), None),
        "case {case:?}: expected {} to name {first:?} with no reason, got {concluded:?}",
        concluded.status
    );

    // ...and as Amazon S3 answers: the replacement is there and holds nothing of its own, so no
    // content moved...
    assert!(
        bucket_is_held(case, &router, &second).await,
        "case {case:?}: expected Amazon S3 to hold the replacement {second:?}"
    );
    let moved = held_versions(case, &router, &second).await;
    assert!(
        moved.is_empty(),
        "case {case:?}: expected the replacement {second:?} to hold nothing, got {moved:?}"
    );
    // ...while the bucket it superseded is exactly where its `UpdateReplacePolicy` leaves it,
    // still holding every version and every object it held before the update.
    let held = bucket_is_held(case, &router, &first).await;
    assert_eq!(
        held, row.retains_the_old,
        "case {case:?}: with DeletionPolicy {:?} and UpdateReplacePolicy {:?} declared, expected \
         Amazon S3 to {} {first:?}, got held {held}",
        row.deletion_policy,
        row.update_replace_policy,
        if row.retains_the_old {
            "still hold"
        } else {
            "no longer hold"
        }
    );
    if !row.retains_the_old {
        return;
    }
    let after = held_versions(case, &router, &first).await;
    assert_eq!(
        after, before,
        "case {case:?}: expected {first:?} to hold exactly what it held before the update, got \
         {after:?}"
    );
    for key in row.visible_keys() {
        let body = object_body(case, &router, &first, key).await;
        assert_eq!(
            body.as_deref(),
            Some(bytes_at(key).as_str()),
            "case {case:?}: expected {first:?} to still serve {key:?}, got {body:?}"
        );
    }
}

/// The rows whose superseded bucket is RETAINED: `UpdateReplacePolicy: Retain`, over what the
/// bucket holds and over a `DeletionPolicy` that says the opposite.
const RETAINED: &[Row] = &[
    Row {
        case: "a versioned bucket holding versions behind a delete marker, retained by its \
               UpdateReplacePolicy while its DeletionPolicy says Delete",
        stack: "replaced-content-versioned-retain",
        deletion_policy: Some(deletion_policy::DELETE),
        update_replace_policy: Some(deletion_policy::RETAIN),
        writes: &["held.txt", "kept/data.json"],
        enables_versioning: true,
        writes_again: &["held.txt"],
        hides: &["held.txt"],
        retains_the_old: true,
    },
    Row {
        case: "an unversioned bucket holding several objects under prefixes, retained by its \
               UpdateReplacePolicy",
        stack: "replaced-content-objects-retain",
        deletion_policy: None,
        update_replace_policy: Some(deletion_policy::RETAIN),
        writes: &["a/one.txt", "a/b/two.txt", "three.txt"],
        enables_versioning: false,
        writes_again: &[],
        hides: &[],
        retains_the_old: true,
    },
    Row {
        case: "an empty bucket retained by its UpdateReplacePolicy",
        stack: "replaced-content-empty-retain",
        deletion_policy: Some(deletion_policy::DELETE),
        update_replace_policy: Some(deletion_policy::RETAIN),
        writes: &[],
        enables_versioning: false,
        writes_again: &[],
        hides: &[],
        retains_the_old: true,
    },
];

/// The rows whose superseded bucket is DELETED: every other value the attribute takes, and a
/// declaration that states none — the contrast that says `Retain` is what keeps the old bucket
/// rather than the replacement itself.
///
/// Each of these buckets is EMPTY when the cleanup reaches it, so the delete the policy owes is
/// one Amazon S3 serves.
const DELETED: &[Row] = &[
    Row {
        case: "an empty bucket deleted by its UpdateReplacePolicy while its DeletionPolicy says \
               Retain",
        stack: "replaced-content-empty-delete",
        deletion_policy: Some(deletion_policy::RETAIN),
        update_replace_policy: Some(deletion_policy::DELETE),
        writes: &[],
        enables_versioning: false,
        writes_again: &[],
        hides: &[],
        retains_the_old: false,
    },
    Row {
        case: "a versioned bucket emptied before the rename, with no policy declared at all",
        stack: "replaced-content-versioned-default",
        deletion_policy: None,
        update_replace_policy: None,
        writes: &[],
        enables_versioning: true,
        writes_again: &[],
        hides: &[],
        retains_the_old: false,
    },
];

/// RULE: see the module header — a replacement records the UPDATE family, and a superseded
/// resource its `UpdateReplacePolicy` retains keeps everything it held.
#[tokio::test]
async fn a_replacement_retains_the_content_of_the_bucket_it_superseded() {
    for row in RETAINED {
        drive(row).await;
    }
}

/// RULE: see the module header — the same replacement rows, where the `UpdateReplacePolicy` does
/// NOT retain the superseded resource: the cleanup deletes it and reports the pair that says so.
#[tokio::test]
async fn a_replacement_deletes_the_bucket_it_superseded_unless_the_policy_retains_it() {
    for row in DELETED {
        drive(row).await;
    }
}
