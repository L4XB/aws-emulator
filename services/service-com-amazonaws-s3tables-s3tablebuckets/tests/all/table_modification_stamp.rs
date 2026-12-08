// SPDX-License-Identifier: CC0-1.0

//! WHEN a table carries a modification stamp, across every class of write that
//! reaches one record.
//!
//! RULE — a table's modification stamp stands for a modification that actually
//! happened: the record carries none until an operation CHANGES the table, so
//! `GetTable` answers `modifiedAt` and `modifiedBy` — "the date and time the
//! table was last modified on" and "the ID of the account that last modified
//! the table" — only from the first such change on, and before one it answers
//! NEITHER member. The two travel together, because neither fact exists without
//! the other, and the account is the 12-digit id (`AccountId`: `@length(12, 12)`,
//! `@pattern("^[0-9].*$")`) of the account that made that change. Neither a read
//! nor a REFUSED write is a change, so neither puts a stamp on the record.
//!
//! The other view of the same record keeps its own shape: a `ListTables` row's
//! `modifiedAt` is answered on every row and never says WHO changed the table,
//! so it reports the instant the record last changed — the create's until
//! something modifies the table, and the change's from then on (recorded
//! behaviour: a listing row of a freshly created table carries the member,
//! while a read of the same table carries neither member of the pair).
//!
//! The rows span what the rule generalises over: how the record was written (a
//! caller's `CreateTable`, a create describing the table's metadata, and the
//! in-process create another emulated service reaches), WHICH write then changes
//! it (a rename in place, a move to another namespace, a metadata-location
//! update, an Iceberg metadata commit) and nothing changing it at all, crossed
//! with both forms a read addresses a table by.
//!
//! The response shape itself is declared from this crate's overlay model
//! (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`),
//! because the published snapshot marks both members `@required`; the last test
//! here pins that the overlay restates the snapshot in everything else.

use serde_json::{json, Value};

use crate::harness::{timestamp_seconds, Emulator, Reply, ACCOUNT};
use crate::wire_forms::summary_of;

/// The region every case works in.
const REGION: &str = "us-west-2";

/// The namespace a case's table is created in, and the one a move takes it to.
/// Both satisfy `NamespaceName`'s `^[0-9a-z_]*$`.
const NAMESPACE: &str = "stamp_source";
const TARGET_NAMESPACE: &str = "stamp_target";

/// The table under test and the sibling whose name the refused rename collides
/// with. Both satisfy `TableName`'s `^[0-9a-z_]*$`.
const TABLE: &str = "user_events";
const SIBLING: &str = "user_events_sibling";

/// The name a rename moves the table to.
const RENAMED: &str = "user_events_renamed";

/// The one open table format `CreateTable$format` admits (`OpenTableFormat`).
const TABLE_FORMAT: &str = "ICEBERG";

/// The error code a rename onto a name another table already occupies is refused
/// with (`smithy_query(query="operation", operation="RenameTable")`:
/// `ConflictException`, HTTP 409).
const CONFLICT: &str = "ConflictException";

/// How the record under test was WRITTEN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Creation {
    /// A caller's `CreateTable` over the wire.
    Caller,
    /// The same create, describing the table's Iceberg metadata, which is what
    /// gives the table a metadata document to commit to.
    CallerWithMetadata,
    /// The create another emulated service reaches in-process while
    /// provisioning a table on a caller's behalf.
    InProcess,
}

/// What then CHANGES the record — one class of write each, and none at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    /// Nothing: the record still stands as its create left it.
    None,
    /// A rename inside the same namespace.
    Renamed,
    /// A move to [`TARGET_NAMESPACE`], keeping the table's name.
    Moved,
    /// A new metadata file the table is pointed at.
    MetadataLocation,
    /// An Iceberg catalog commit against the table's metadata document.
    Committed,
}

/// One case of the table below.
#[derive(Debug, Clone, Copy)]
struct Case {
    label: &'static str,
    creation: Creation,
    change: Change,
}

/// The cases: every creation path with nothing changing the record, and every
/// class of write that does change one.
const CASES: &[Case] = &[
    Case {
        label: "a caller's create, nothing has changed it",
        creation: Creation::Caller,
        change: Change::None,
    },
    Case {
        label: "a create describing the table's metadata, nothing has changed it",
        creation: Creation::CallerWithMetadata,
        change: Change::None,
    },
    Case {
        label: "an in-process create, nothing has changed it",
        creation: Creation::InProcess,
        change: Change::None,
    },
    Case {
        label: "a rename in place",
        creation: Creation::Caller,
        change: Change::Renamed,
    },
    Case {
        label: "an in-process create, then renamed",
        creation: Creation::InProcess,
        change: Change::Renamed,
    },
    Case {
        label: "a move to another namespace",
        creation: Creation::CallerWithMetadata,
        change: Change::Moved,
    },
    Case {
        label: "a metadata-location update",
        creation: Creation::Caller,
        change: Change::MetadataLocation,
    },
    Case {
        label: "an Iceberg metadata commit",
        creation: Creation::CallerWithMetadata,
        change: Change::Committed,
    },
];

/// The metadata a create carries when the case describes the table's.
fn iceberg_metadata() -> Value {
    json!({ "iceberg": { "schema": { "fields": [
        { "name": "id", "type": "long", "required": true },
        { "name": "payload", "type": "string", "required": false },
    ]}}})
}

/// Where the table under test sits, and the handles the writes below need.
struct Subject {
    bucket_arn: String,
    table_arn: String,
    namespace: String,
    name: String,
    version_token: String,
    warehouse_location: String,
    created_at: String,
}

/// Assert `reply` answered the status the call is served with.
fn assert_status(reply: &Reply, expected: u16, what: &str, case: &str) {
    assert_eq!(
        reply.status, expected,
        "case {case:?}: {what} must answer {expected}, got {status} {body}",
        status = reply.status,
        body = reply.body
    );
}

/// Create the bucket, both namespaces, the sibling and the table under test.
async fn set_up(emulator: &Emulator, bucket: &str, case: &Case) -> Subject {
    let made = emulator
        .create_table_bucket(REGION, &json!({ "name": bucket }))
        .await;
    assert_status(&made, 200, "CreateTableBucket", case.label);
    let bucket_arn = made.text("arn");

    for namespace in [NAMESPACE, TARGET_NAMESPACE] {
        let created = emulator
            .create_namespace(REGION, &bucket_arn, &json!({ "namespace": [namespace] }))
            .await;
        assert_status(&created, 200, "CreateNamespace", case.label);
    }

    let sibling = emulator
        .create_table(
            REGION,
            &bucket_arn,
            NAMESPACE,
            &json!({ "name": SIBLING, "format": TABLE_FORMAT }),
        )
        .await;
    assert_status(&sibling, 200, "CreateTable of the sibling", case.label);

    let mut request = json!({ "name": TABLE, "format": TABLE_FORMAT });
    if case.creation == Creation::CallerWithMetadata {
        request
            .as_object_mut()
            .expect("the create request is an object")
            .insert("metadata".to_string(), iceberg_metadata());
    }
    let created = if case.creation == Creation::InProcess {
        emulator
            .create_table_in_process(REGION, &bucket_arn, NAMESPACE, &request)
            .await
    } else {
        emulator
            .create_table(REGION, &bucket_arn, NAMESPACE, &request)
            .await
    };
    assert_status(&created, 200, "CreateTable", case.label);

    let read = emulator.get_table(REGION, &bucket_arn, NAMESPACE, TABLE).await;
    assert_status(&read, 200, "GetTable", case.label);
    Subject {
        bucket_arn,
        table_arn: read.text("tableARN"),
        namespace: NAMESPACE.to_string(),
        name: TABLE.to_string(),
        version_token: read.text("versionToken"),
        warehouse_location: read.text("warehouseLocation"),
        created_at: read.text("createdAt"),
    }
}

/// Assert `read` carries NEITHER member of the modification pair, the answer for
/// a record nothing has changed since its create.
fn assert_no_stamp(read: &Reply, case: &str) {
    assert_status(read, 200, "GetTable", case);
    for member in ["modifiedAt", "modifiedBy"] {
        assert!(
            read.body.get(member).is_none(),
            "case {case:?}: a table nothing has modified answers no {member}, got {actual:?}",
            actual = read.body.get(member)
        );
    }
}

/// Assert `read` carries BOTH members, the account that made the change and an
/// instant no earlier than the create's, and answer the instant's text.
fn assert_stamped(read: &Reply, created_at: &str, case: &str) -> String {
    assert_status(read, 200, "GetTable", case);
    let modified_by = read.optional_text("modifiedBy").unwrap_or_else(|| {
        panic!(
            "case {case:?}: a modified table answers modifiedBy, got {body}",
            body = read.body
        )
    });
    assert!(
        modified_by.chars().count() == 12
            && modified_by.starts_with(|first: char| first.is_ascii_digit()),
        "case {case:?}: modifiedBy must be a 12-digit account id, got {modified_by:?}"
    );
    assert_eq!(
        modified_by, ACCOUNT,
        "case {case:?}: the account that made the change is the one reported as having \
         modified the table, got {modified_by:?}"
    );
    let modified_at = timestamp_seconds(&read.body, "modifiedAt", case);
    let created_seconds = timestamp_seconds(&json!({ "createdAt": created_at }), "createdAt", case);
    assert!(
        modified_at >= created_seconds,
        "case {case:?}: the table was last modified at {modified_at}, before it was created \
         at {created_seconds}"
    );
    read.text("modifiedAt")
}

/// The listing row's `modifiedAt`, which every row answers.
async fn row_modified_at(emulator: &Emulator, subject: &Subject, case: &str) -> String {
    let listed = emulator
        .list_tables(
            REGION,
            &subject.bucket_arn,
            &[("namespace", subject.namespace.clone())],
        )
        .await;
    assert_status(&listed, 200, "ListTables", case);
    let rows = listed.list("tables");
    let row = summary_of(&rows, &subject.name, case);
    let actual = row.get("modifiedAt");
    assert!(
        actual.is_some_and(Value::is_string),
        "case {case:?}: every row answers modifiedAt as an RFC 3339 date-time string, got \
         {actual:?}"
    );
    actual
        .and_then(Value::as_str)
        .expect("the member was just read as a string")
        .to_string()
}

/// Apply the case's change to the record, and answer where the table sits
/// afterwards.
async fn apply(emulator: &Emulator, subject: &mut Subject, case: &Case) {
    match case.change {
        Change::None => {}
        Change::Renamed | Change::Moved => {
            let request = if case.change == Change::Renamed {
                json!({ "newName": RENAMED })
            } else {
                json!({ "newNamespaceName": TARGET_NAMESPACE })
            };
            let renamed = emulator
                .rename_table(
                    REGION,
                    &subject.bucket_arn,
                    &subject.namespace,
                    &subject.name,
                    &request,
                )
                .await;
            assert_status(&renamed, 204, "RenameTable", case.label);
            if case.change == Change::Renamed {
                subject.name = RENAMED.to_string();
            } else {
                subject.namespace = TARGET_NAMESPACE.to_string();
            }
        }
        Change::MetadataLocation => {
            let location = format!(
                "{warehouse}/metadata/00001-a4b0c1d2e3f40516273849506172838a.metadata.json",
                warehouse = subject.warehouse_location
            );
            let pointed = emulator
                .update_table_metadata_location(
                    REGION,
                    &subject.bucket_arn,
                    &subject.namespace,
                    &subject.name,
                    &json!({
                        "metadataLocation": location,
                        "versionToken": subject.version_token,
                    }),
                )
                .await;
            assert_status(&pointed, 200, "UpdateTableMetadataLocation", case.label);
        }
        Change::Committed => {
            let committed = emulator
                .commit_table(
                    REGION,
                    &subject.bucket_arn,
                    &subject.namespace,
                    &subject.name,
                    &json!({
                        "requirements": [],
                        "updates": [
                            { "action": "set-properties", "updates": { "owner": "analytics" } },
                        ],
                    }),
                )
                .await;
            assert_status(&committed, 200, "the catalog commit", case.label);
        }
    }
}

#[tokio::test]
async fn a_table_answers_its_modification_pair_for_exactly_the_writes_that_changed_it() {
    for (index, case) in CASES.iter().enumerate() {
        let label = case.label;
        let emulator = Emulator::new();
        let mut subject = set_up(&emulator, &format!("stamp-{index}"), case).await;

        // Before anything changes the record: neither member, under both forms a
        // read addresses the table by — and the listing row stands at the
        // instant the table was created.
        for (form, read) in [
            (
                "the triple",
                emulator
                    .get_table(REGION, &subject.bucket_arn, &subject.namespace, &subject.name)
                    .await,
            ),
            (
                "the table ARN",
                emulator.get_table_by_arn(REGION, &subject.table_arn).await,
            ),
        ] {
            assert_no_stamp(&read, &format!("{label} / before, addressed by {form}"));
        }
        let listed_before = row_modified_at(&emulator, &subject, &format!("{label} / before")).await;
        assert_eq!(
            listed_before, subject.created_at,
            "case {label:?}: the row of a table nothing has modified reports the instant it \
             was created, got {listed_before:?}"
        );

        // Reading it again changes nothing: a read is not a modification.
        assert_no_stamp(
            &emulator.get_table_by_arn(REGION, &subject.table_arn).await,
            &format!("{label} / read twice over"),
        );

        // Nor is a REFUSED write: a rename onto the sibling's name is a conflict,
        // and the record it did not move carries no stamp either.
        let refused = emulator
            .rename_table(
                REGION,
                &subject.bucket_arn,
                &subject.namespace,
                &subject.name,
                &json!({ "newName": SIBLING }),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (409, Some(CONFLICT)),
            "case {label:?}: a rename onto an occupied name must be refused 409 {CONFLICT}, \
             got {status} {body}",
            status = refused.status,
            body = refused.body
        );
        assert_no_stamp(
            &emulator.get_table_by_arn(REGION, &subject.table_arn).await,
            &format!("{label} / after a refused rename"),
        );

        // Then the case's own write, if it has one.
        apply(&emulator, &mut subject, case).await;

        let by_arn = emulator.get_table_by_arn(REGION, &subject.table_arn).await;
        let by_triple = emulator
            .get_table(REGION, &subject.bucket_arn, &subject.namespace, &subject.name)
            .await;
        if case.change == Change::None {
            for (form, read) in [("the triple", &by_triple), ("the table ARN", &by_arn)] {
                assert_no_stamp(read, &format!("{label} / after, addressed by {form}"));
            }
            let listed = row_modified_at(&emulator, &subject, &format!("{label} / after")).await;
            assert_eq!(
                listed, subject.created_at,
                "case {label:?}: nothing changed the record, so its row still reports the \
                 instant it was created, got {listed:?}"
            );
            continue;
        }

        let mut stamps = Vec::new();
        for (form, read) in [("the triple", &by_triple), ("the table ARN", &by_arn)] {
            stamps.push(assert_stamped(
                read,
                &subject.created_at,
                &format!("{label} / after, addressed by {form}"),
            ));
        }
        assert_eq!(
            stamps[0], stamps[1],
            "case {label:?}: the two addressing forms report different modification instants"
        );
        // The row reports the same change the read reports, now that one has
        // happened.
        let listed = row_modified_at(&emulator, &subject, &format!("{label} / after")).await;
        assert_eq!(
            listed, stamps[0],
            "case {label:?}: the row reports modifiedAt as {listed:?}, not the {expected:?} the \
             read of the same table reports",
            expected = stamps[0]
        );
    }
}

/// The published model snapshot this crate is generated from, embedded at compile
/// time so the local declaration is checked against the model rather than against
/// a copy of it.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-s3tables-s3tablebuckets.json"
));

/// The overlay model the response shape is declared from, embedded for the same
/// reason: what it restates of the snapshot must still match it.
const OVERLAY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

/// The shape the overlay restates with two requirements fewer than the snapshot
/// declares.
const RESPONSE_SHAPE: &str = "com.amazonaws.s3tables#GetTableResponse";

/// The members of it the snapshot marks `@required` and the overlay leaves
/// optional, because a table nothing has modified answers with neither.
const RELAXED_MEMBERS: &[&str] = &["modifiedAt", "modifiedBy"];

/// The `shapes` object of one model document.
fn model_shapes(model: &str) -> Value {
    let parsed: Value = serde_json::from_str(model).expect("a model document must be JSON");
    Value::Object(
        parsed["shapes"]
            .as_object()
            .expect("a model document must carry a shapes object")
            .clone(),
    )
}

/// `declaration` with every documentation trait dropped, recursively — and with a
/// traits object left empty by that dropped too, so a member the snapshot
/// documents and nothing else compares equal to the same member restated with no
/// traits at all.
///
/// Documentation is prose: the overlay restates what codegen READS — targets,
/// types, enum values and constraint traits — so comparing declarations has to
/// ignore the one trait that carries no behaviour.
fn without_docs(declaration: &Value) -> Value {
    match declaration {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(key, _)| key.as_str() != "smithy.api#documentation")
                .map(|(key, value)| (key.clone(), without_docs(value)))
                .filter(|(key, value)| {
                    key.as_str() != "traits" || !value.as_object().is_some_and(|t| t.is_empty())
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_docs).collect()),
        other => other.clone(),
    }
}

/// `declaration` with the `@required` trait dropped as well: how a member the
/// overlay leaves optional must otherwise match the snapshot's.
fn without_required(declaration: &Value) -> Value {
    let mut stripped = without_docs(declaration);
    if let Some(traits) = stripped.get_mut("traits").and_then(Value::as_object_mut) {
        traits.remove("smithy.api#required");
        if traits.is_empty() {
            stripped
                .as_object_mut()
                .expect("the declaration is an object")
                .remove("traits");
        }
    }
    stripped
}

/// Whether `declaration` is a bare structure: a target the overlay names only so
/// the member schema knows its shape kind, whose own members are declared by the
/// generated module the snapshot renders.
fn is_target_stub(declaration: &Value) -> bool {
    declaration["type"] == json!("structure")
        && declaration.get("members").is_none()
        && declaration.get("traits").is_none()
}

/// The response is declared from the overlay model beside the snapshot
/// (`smithy-model/LOCAL-ADDITIONS.md`), so anything the overlay restates of the
/// snapshot — a member's target, a shape's type, an enum's value set, a length or
/// a pattern — must still BE what the snapshot says. The only thing it may differ
/// in is the requirement AWS does not hold a never-modified table to.
///
/// A refreshed snapshot that relaxes those two requirements itself, adds a member
/// the overlay does not restate, or changes a target, value set or constraint
/// fails here rather than silently narrowing what this service reports.
#[test]
fn the_local_additions_overlay_restates_the_snapshot_but_for_the_modification_pair() {
    let snapshot = model_shapes(SNAPSHOT);
    let overlay = model_shapes(OVERLAY);
    let restated = overlay
        .as_object()
        .expect("the overlay carries a shapes object");

    for (shape_id, declared) in restated {
        let modelled = &snapshot[shape_id];
        assert!(
            !modelled.is_null(),
            "case {shape_id:?}: the overlay restates a shape the snapshot no longer declares"
        );

        if shape_id == RESPONSE_SHAPE {
            let declared_members = declared["members"]
                .as_object()
                .expect("the overlay declares the response's members");
            let modelled_members = modelled["members"]
                .as_object()
                .expect("the snapshot declares the response's members");
            assert_eq!(
                declared_members.keys().collect::<Vec<_>>(),
                modelled_members.keys().collect::<Vec<_>>(),
                "case {shape_id:?}: it must restate exactly the snapshot's members"
            );
            for (member, modelled_member) in modelled_members {
                if RELAXED_MEMBERS.contains(&member.as_str()) {
                    assert_eq!(
                        modelled_member["traits"]["smithy.api#required"],
                        json!({}),
                        "case {shape_id:?}: the snapshot no longer requires {member}, so the \
                         local declaration should give way to the modelled shape"
                    );
                    assert_eq!(
                        without_docs(&declared_members[member]),
                        without_required(modelled_member),
                        "case {shape_id:?}: {member} must be restated as the snapshot declares \
                         it but for its requirement, got {actual:?}",
                        actual = declared_members.get(member)
                    );
                    continue;
                }
                assert_eq!(
                    without_docs(&declared_members[member]),
                    without_docs(modelled_member),
                    "case {shape_id:?}: member {member} must be restated as the snapshot \
                     declares it ({expected:?}), got {actual:?}",
                    expected = without_docs(modelled_member),
                    actual = declared_members.get(member)
                );
            }
            continue;
        }

        if is_target_stub(declared) {
            // A target named only for its shape kind: the kind is all this claims
            // of it.
            assert_eq!(
                declared["type"], modelled["type"],
                "case {shape_id:?}: the snapshot declares another kind of shape"
            );
            continue;
        }

        assert_eq!(
            without_docs(declared),
            without_docs(modelled),
            "case {shape_id:?}: it must be restated exactly as the snapshot declares it \
             ({expected:?}), got {actual:?}",
            expected = without_docs(modelled),
            actual = without_docs(declared)
        );
    }

    // And every shape the restated members target is itself restated, so nothing
    // the local declaration reads comes from outside the overlay.
    for (member, declared) in restated[RESPONSE_SHAPE]["members"]
        .as_object()
        .expect("the overlay declares the response's members")
    {
        let target = declared["target"].as_str().unwrap_or_default();
        assert!(
            restated.contains_key(target) || target.starts_with("smithy.api#"),
            "case {member:?}: its target {target:?} must be restated in the overlay too"
        );
    }
}
