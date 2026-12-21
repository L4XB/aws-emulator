// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the tag set a MicroVM image VERSION reports, driven over the
//! same router the emulator boots.
//!
//! RULE: a version's `tags` are "Key-value pairs associated with the version"
//! (`smithy_query(query="operation", operation="GetMicrovmImageVersion")`), so every
//! projection of a version — its own read, its row in the version listing and the answer
//! to a status publication — reports exactly the pairs recorded for THAT version when it
//! was minted, and omits the member entirely for a version that carries none. A version is
//! not an addressable resource of this API: `TagResource` takes an image ARN
//! (`smithy_query(query="operation", operation="TagResource")`) and nothing addresses a
//! version's pairs, so the IMAGE's tag set — what `GetMicrovmImage` and `ListTags` report
//! — moves on its own and never becomes a version's.
//!
//! Each test states that rule and exercises it over a SET of inputs; the values any one
//! row happens to carry are examples, not the specification. The wire harness
//! (`emulator`, `call`, `image_body`, `poll_until`, …) is the one `microvm_lifecycle`
//! owns, the version read and the update are `base_image_release_as_of`'s, the version
//! listing is `image_version_listing`'s, the version delete is `image_version_deletion`'s
//! and the tagging calls are `resource_tagging`'s and `list_tags_read_path`'s.

use serde_json::{json, Value};
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    FIRST_IMAGE_VERSION, MAX_TAGS_PER_RESOURCE, VERSION_STATUS_ACTIVE, VERSION_STATUS_INACTIVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::base_image_release_as_of::{
    get_version, poll_until_updatable, update_image, update_version_status,
};
use crate::image_version_deletion::{delete_version, poll_until_version_gone};
use crate::image_version_listing::list_versions;
use crate::list_tags_read_path::list_tags;
use crate::microvm_image_and_instance_paths::get_image;
use crate::microvm_lifecycle::{as_uri_value, call, emulator, expected_image_arn, image_body};
use crate::resource_tagging::{
    numbered_tags, tag_map, tag_resource, MAX_TAG_KEY_LENGTH, MAX_TAG_VALUE_LENGTH,
};

/// `POST /2025-09-09/microvm-images` with whatever `extra` adds, asserting the create.
async fn create_image(router: &MultiServiceRouter, case: &str, name: &str, extra: Value) -> Value {
    let (status, body) = call(
        router,
        "POST",
        "/2025-09-09/microvm-images",
        Some(image_body(name, extra)),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: creating {name:?} expected 201, got {status} {body}"
    );
    body
}

/// `DELETE /2017-03-31/tags/{Resource}?tagKeys=…` — the tag-removal URI this model binds,
/// with one repeated query parameter per key (`TagKeys` is `@httpQuery("tagKeys")` on a
/// list; `smithy_query(query="operation", operation="UntagResource")`). The keys these
/// tests remove are plain ASCII, so they travel as they are written.
async fn untag_resource(
    router: &MultiServiceRouter,
    resource: &str,
    tag_keys: &[&str],
) -> (u16, Value) {
    let query = tag_keys
        .iter()
        .map(|key| format!("tagKeys={key}"))
        .collect::<Vec<String>>()
        .join("&");
    let uri = format!("/2017-03-31/tags/{}?{query}", as_uri_value(resource));
    call(router, "DELETE", &uri, None).await
}

/// The rows the version listing of `identifier` reports, newest first.
async fn listed_rows(router: &MultiServiceRouter, case: &str, identifier: &str) -> Vec<Value> {
    let (status, body) = list_versions(router, identifier, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: the version listing of {identifier} got {status} {body}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: items is a list, got {body}"))
        .clone()
}

/// Assert that every projection of the version `image_version` of the image `identifier`
/// — its own read and its row in the version listing — reports `expected` as its `tags`.
///
/// `expected` is `Value::Null` for a version carrying no pairs at all, which is the member
/// left OUT of the body rather than written as an empty map or a null, so that case is
/// asserted on the keys of the body too.
async fn assert_version_tags(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    image_version: &str,
    expected: &Value,
) {
    let (status, read) = get_version(router, identifier, image_version).await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading version {image_version} expected 200, got {status} {read}"
    );
    assert_eq!(
        read["tags"], *expected,
        "case {case:?}: version {image_version}'s read reports the pairs recorded for that \
         version ({expected}), got {:?}",
        read["tags"]
    );

    let rows = listed_rows(router, case, identifier).await;
    let row = rows
        .iter()
        .find(|row| row["imageVersion"] == json!(image_version))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the listing holds a row for version {image_version}")
        });
    assert_eq!(
        row["tags"], *expected,
        "case {case:?}: the listing row for version {image_version} reports {expected}, got \
         {:?}",
        row["tags"]
    );

    if expected.is_null() {
        assert!(
            read.get("tags").is_none(),
            "case {case:?}: a version carrying no pair leaves the member unwritten, got {read}"
        );
        assert!(
            row.get("tags").is_none(),
            "case {case:?}: the row for a version carrying no pair leaves the member unwritten, \
             got {row}"
        );
    }
}

/// Assert that both IMAGE-addressed tag read paths report `expected` for `identifier`.
async fn assert_image_tags(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    expected: &Value,
) {
    let (status, image) = get_image(router, identifier).await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading {identifier:?} back got {status} {image}"
    );
    assert_eq!(
        image["tags"], *expected,
        "case {case:?}: the image read reports the image's tag set ({expected}), got {:?}",
        image["tags"]
    );

    let (status, listed) = list_tags(router, &expected_image_arn(identifier)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: listing {identifier:?}'s tags got {status} {listed}"
    );
    assert_eq!(
        listed["Tags"], *expected,
        "case {case:?}: the tag listing reports the image's tag set ({expected}), got {:?}",
        listed["Tags"]
    );
}

/// RULE: the version a create mints carries the pairs that create recorded for it, so
/// every projection of that version reports exactly those pairs — and none at all when the
/// create carried none.
#[tokio::test]
async fn a_created_version_reports_the_pairs_its_create_recorded() {
    let router = emulator();

    // Rows differ in the tag set the create carries, which is what the version it mints
    // records: none at all, the empty map, one pair, several pairs, and the most pairs one
    // resource may carry (`state::MAX_TAGS_PER_RESOURCE`). A version with no pair leaves a
    // version projection with nothing to report, which is the member left out.
    let rows: Vec<(&str, &str, Value, Value, Value)> = vec![
        (
            "no tags member at all",
            "untagged",
            json!({}),
            json!({}),
            Value::Null,
        ),
        (
            "an empty tag map",
            "empty",
            json!({"tags": {}}),
            json!({}),
            Value::Null,
        ),
        (
            "one pair",
            "single",
            json!({"tags": {"team": "platform"}}),
            tag_map(&[("team", "platform")]),
            tag_map(&[("team", "platform")]),
        ),
        (
            "several pairs",
            "several",
            json!({"tags": {"team": "platform", "cost-centre": "1234"}}),
            tag_map(&[("team", "platform"), ("cost-centre", "1234")]),
            tag_map(&[("team", "platform"), ("cost-centre", "1234")]),
        ),
        (
            "the most pairs a resource may carry",
            "capped",
            json!({"tags": numbered_tags(MAX_TAGS_PER_RESOURCE, "capped")}),
            numbered_tags(MAX_TAGS_PER_RESOURCE, "capped"),
            numbered_tags(MAX_TAGS_PER_RESOURCE, "capped"),
        ),
    ];

    for (case, name, extra, image_tags, version_tags) in rows {
        let created = create_image(&router, case, name, extra).await;
        let version = created["imageVersion"]
            .as_str()
            .unwrap_or(FIRST_IMAGE_VERSION)
            .to_string();
        assert_eq!(
            created["tags"],
            if image_tags == json!({}) {
                Value::Null
            } else {
                image_tags.clone()
            },
            "case {case:?}: the create echoes the pairs it recorded, got {:?}",
            created["tags"]
        );

        // The image resource's own set, through both image-addressed read paths …
        assert_image_tags(&router, case, name, &image_tags).await;
        // … and the version that create minted reports the pairs recorded for it.
        assert_version_tags(&router, case, name, &version, &version_tags).await;
    }
}

/// RULE: a version's reported pairs are the ones recorded for it at mint time and nothing
/// else — a version an update mints records none (the update carries no `tags` at all), so
/// it reports none even while the image holding it is tagged and while a sibling version
/// reports its own pairs; editing the image's tag set moves the image-addressed read paths
/// only; and deleting a sibling version moves none of it.
#[tokio::test]
async fn a_version_reports_only_the_pairs_recorded_for_it() {
    let router = emulator();

    let case = "two generations of a tagged image through a tag edit";
    let name = "generations";
    let created = create_image(
        &router,
        case,
        name,
        json!({"tags": {"team": "platform", "tier": "gold"}}),
    )
    .await;
    let created_tags = tag_map(&[("team", "platform"), ("tier", "gold")]);
    let first = created["imageVersion"]
        .as_str()
        .unwrap_or(FIRST_IMAGE_VERSION)
        .to_string();

    // An update mints a FURTHER version, which is the second path a version record is
    // written by; it takes no `tags` input at all, so the version it mints has no pairs
    // recorded for it and reports none, however the image it belongs to is tagged.
    poll_until_updatable(&router, name, case).await;
    let (status, updated) = update_image(&router, name, name, json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the update expected 200, got {status} {updated}"
    );
    let second = updated["imageVersion"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_ne!(
        second, first,
        "case {case:?}: the update mints a further generation, got {updated}"
    );

    assert_image_tags(&router, case, name, &created_tags).await;
    assert_version_tags(&router, case, name, &first, &created_tags).await;
    assert_version_tags(&router, case, name, &second, &Value::Null).await;

    // Rows of ONE listing of ONE image therefore differ from one another: the generation
    // the create minted carries pairs, the generation the update minted carries none.
    let rows = listed_rows(&router, case, name).await;
    let carrying: Vec<&Value> = rows
        .iter()
        .filter(|row| row.get("tags").is_some())
        .collect();
    assert_eq!(
        carrying.len(),
        1,
        "case {case:?}: exactly the created generation's row carries pairs, got {rows:?}"
    );
    assert_eq!(
        carrying[0]["imageVersion"],
        json!(first),
        "case {case:?}: the row carrying pairs is version {first}'s, got {:?}",
        carrying[0]
    );

    // Each step edits the IMAGE's tag set — the only resource this API's tagging operations
    // can address — and no version's pairs move with it: a merge that adds a pair, a removal
    // of one key, and a removal of the rest, which leaves the image carrying nothing while
    // the generation the create minted still reports what was recorded for it.
    let added = tag_map(&[
        ("team", "platform"),
        ("tier", "gold"),
        ("owner", "payments"),
    ]);
    let (status, tagged) = tag_resource(
        &router,
        &expected_image_arn(name),
        tag_map(&[("owner", "payments")]),
    )
    .await;
    assert_eq!(
        status, 204,
        "case {case:?}: tagging the image expected 204, got {status} {tagged}"
    );
    assert_image_tags(&router, case, name, &added).await;
    assert_version_tags(&router, case, name, &first, &created_tags).await;
    assert_version_tags(&router, case, name, &second, &Value::Null).await;

    // The publication that answers for a version projects the same record, so it reports the
    // pairs recorded for THAT version — none for the generation the update minted, even
    // though the image is tagged.
    poll_until_updatable(&router, name, case).await;
    let (status, published) = update_version_status(&router, name, &second, "ACTIVE").await;
    assert_eq!(
        status, 200,
        "case {case:?}: publishing version {second} expected 200, got {status} {published}"
    );
    assert!(
        published.get("tags").is_none(),
        "case {case:?}: publishing a version that records no pair writes no member, got \
         {published}"
    );

    let reduced = tag_map(&[("team", "platform"), ("owner", "payments")]);
    let (status, untagged) = untag_resource(&router, &expected_image_arn(name), &["tier"]).await;
    assert_eq!(
        status, 204,
        "case {case:?}: removing one key expected 204, got {status} {untagged}"
    );
    assert_image_tags(&router, case, name, &reduced).await;
    assert_version_tags(&router, case, name, &first, &created_tags).await;
    assert_version_tags(&router, case, name, &second, &Value::Null).await;

    let (status, cleared) =
        untag_resource(&router, &expected_image_arn(name), &["team", "owner"]).await;
    assert_eq!(
        status, 204,
        "case {case:?}: removing the remaining keys expected 204, got {status} {cleared}"
    );
    assert_image_tags(&router, case, name, &json!({})).await;
    assert_version_tags(&router, case, name, &first, &created_tags).await;
    assert_version_tags(&router, case, name, &second, &Value::Null).await;

    // Deleting a version takes that version's record and nothing else: the surviving
    // generation keeps reporting what was recorded for it, which is nothing here, and the
    // image keeps the tag set it carries.
    let (status, retagged) = tag_resource(
        &router,
        &expected_image_arn(name),
        tag_map(&[("team", "platform")]),
    )
    .await;
    assert_eq!(
        status, 204,
        "case {case:?}: tagging the image again expected 204, got {status} {retagged}"
    );
    let (status, deleted) = delete_version(&router, name, &first).await;
    assert_eq!(
        status, 200,
        "case {case:?}: deleting version {first} expected 200, got {status} {deleted}"
    );
    poll_until_version_gone(&router, case, name, &first).await;

    assert_image_tags(&router, case, name, &tag_map(&[("team", "platform")])).await;
    assert_version_tags(&router, case, name, &second, &Value::Null).await;
}

/// RULE: the answer to a status publication is a projection of the same version record, so
/// it reports the pairs recorded for that version — whatever pairs that set holds and
/// whichever status the call publishes — and agrees with the version's own read and with
/// its listing row.
#[tokio::test]
async fn a_status_publication_reports_the_version_s_own_pairs() {
    let router = emulator();

    // Rows differ in the SHAPE of the tag set the create records for the version and in the
    // status the publication writes, which the reported set does not depend on: no pairs at
    // all, a pair whose value is empty (`TagValue` is `@length(0..256)`, so the empty string
    // is a value), a pair at both published length bounds (`TagKey` `@length(1..128)`,
    // `TagValue` `@length(0..256)`), keys drawn from the punctuation `TagKey`'s pattern
    // admits (`^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`), and the most pairs one resource may
    // carry (`state::MAX_TAGS_PER_RESOURCE`). All four constraints are
    // `smithy_query(query="shape", shape="Tags")`.
    let longest_key = "k".repeat(MAX_TAG_KEY_LENGTH);
    let longest_value = "v".repeat(MAX_TAG_VALUE_LENGTH);
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "no pairs at all",
            "publish-untagged",
            json!({}),
            VERSION_STATUS_INACTIVE,
        ),
        (
            "a pair whose value is empty",
            "publish-empty-value",
            tag_map(&[("environment", "")]),
            VERSION_STATUS_ACTIVE,
        ),
        (
            "a pair at both length bounds",
            "publish-longest",
            tag_map(&[(longest_key.as_str(), longest_value.as_str())]),
            VERSION_STATUS_ACTIVE,
        ),
        (
            "keys using the punctuation the key pattern admits",
            "publish-punctuated",
            tag_map(&[
                ("cost:centre/unit=1+2-3@aws", "ledger.42"),
                ("owner_team", "payments"),
            ]),
            VERSION_STATUS_INACTIVE,
        ),
        (
            "the most pairs a resource may carry",
            "publish-capped",
            numbered_tags(MAX_TAGS_PER_RESOURCE, "capped"),
            VERSION_STATUS_ACTIVE,
        ),
    ];

    for (case, name, image_tags, status) in rows {
        let created = create_image(&router, case, name, json!({"tags": image_tags.clone()})).await;
        let version = created["imageVersion"]
            .as_str()
            .unwrap_or(FIRST_IMAGE_VERSION)
            .to_string();

        // A version carrying no pair leaves a version projection nothing to report, which is
        // the member left out rather than written as an empty map; the image-addressed read
        // paths answer with the map either way.
        let projected = if image_tags == json!({}) {
            Value::Null
        } else {
            image_tags.clone()
        };

        poll_until_updatable(&router, name, case).await;
        let (code, published) = update_version_status(&router, name, &version, status).await;
        assert_eq!(
            code, 200,
            "case {case:?}: publishing {status} for version {version} expected 200, got {code} \
             {published}"
        );
        assert_eq!(
            published["status"],
            json!(status),
            "case {case:?}: the publication reports the status it wrote ({status}), got {:?}",
            published["status"]
        );
        assert_eq!(
            published["tags"], projected,
            "case {case:?}: the publication reports the version's own pairs ({projected}), got \
             {:?}",
            published["tags"]
        );
        if projected.is_null() {
            // Left OUT of the body, which indexing alone cannot tell from a written null.
            assert!(
                published.get("tags").is_none(),
                "case {case:?}: a version carrying no pair leaves the member unwritten, got \
                 {published}"
            );
        }

        // The same set through every other path that projects the version, beside the
        // image's own tag set, which this call does not touch.
        assert_image_tags(&router, case, name, &image_tags).await;
        assert_version_tags(&router, case, name, &version, &projected).await;
    }
}
