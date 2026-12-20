// SPDX-License-Identifier: CC0-1.0

//! Writing the tags of a profile and of a profile entry, end to end over the wire:
//! `TagResource` and `UntagResource`, read back through `ListTagsForResource`.
//!
//! The rule every case asserts: a tag write lands on the ONE persisted resource its
//! `resourceArn` names, by tag key — "A tag whose key the resource already has replaces that
//! tag's value" (`TagResource`), a key named for removal takes that tag away and no other
//! (`UntagResource`) — so the next read reports exactly the set the writes leave, and nothing
//! a write stores can drift from what the resource holds. What a resource may hold is what the
//! `TagMap` a read answers in admits, so a write that would take it past that stores nothing.
//!
//! The refusals are the resource-tagging layer's own, the same classes
//! `ListTagsForResource` answers (`tests/all/arn_and_catalog_reads.rs` asserts them over the
//! ARN forms for the READ; the rows here assert the two WRITES answer one ARN of each class
//! the same way, since each is its own request path).
//!
//! Each case drives its own emulator, so no case depends on another's writes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_entry, emulator, error_code, error_message, id_of, tag_map, uri_label, ACCOUNT,
    REGION, SECRETS_EXTENSION,
};

/// The sentence the resource-tagging layer answers for an ARN it resolved to no resource.
const TAG_NOT_FOUND: &str = "Resource was not found";

/// The class that not-found carries, which is the layer's own and not one this model declares.
const TAG_NOT_FOUND_CLASS: &str = "NotFoundException";

/// The class the layer's refusals of the value itself carry.
const TAG_BAD_REQUEST_CLASS: &str = "BadRequestException";

/// The sentence it answers for an ARN whose vendor field names another service.
const TAG_FOREIGN_VENDOR: &str = "Invalid input resource arn: expected vendor cloudextensions";

/// The sentence it answers for a `resourceArn` it could not parse as an ARN at all.
const TAG_BAD_SYNTAX: &str = "Invalid input resource arn: bad syntax";

/// The `/tags/{resourceArn}` address of `arn`, whose one non-greedy label carries the whole
/// ARN percent-escaped.
fn tags_uri(arn: &str) -> String {
    format!("/tags/{}", uri_label(arn))
}

/// [`tags_uri`] with the `tagKeys` `UntagResource` binds to the query string.
fn untag_uri(arn: &str, keys: &[&str]) -> String {
    let query: Vec<String> = keys
        .iter()
        .map(|key| format!("tagKeys={}", uri_label(key)))
        .collect();
    format!("{}?{}", tags_uri(arn), query.join("&"))
}

/// The tags `ListTagsForResource` reports for `arn`. Panics with the answer when the read did
/// not succeed or reported no map at all, so a case's own assertions are about the tags.
async fn listed_tags(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, body) = call(router, "GET", &tags_uri(arn), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: list the tags of {arn}: unexpected answer {body}"
    );
    match body.get("tags") {
        Some(tags) if tags.is_object() => tags.clone(),
        _ => panic!("case {case:?}: list the tags of {arn} must report a tags map, got {body}"),
    }
}

/// Create the profile `name` carrying `tags`, and answer its ARN.
async fn tagged_profile(router: &MultiServiceRouter, name: &str, tags: Value) -> String {
    let (status, body) = call(
        router,
        "POST",
        "/profiles",
        Some(&json!({ "name": name, "tags": tags })),
    )
    .await;
    assert_eq!(status, 201, "create profile {name}: unexpected answer {body}");
    arn_of(&body)
}

/// The `arn` member of a created resource's body.
fn arn_of(body: &Value) -> String {
    body.get("arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("no arn in {body}"))
        .to_string()
}

/// `TagResource` with the tags `added`, answered as its status and body.
async fn tag(
    router: &MultiServiceRouter,
    arn: &str,
    added: &[(&str, &str)],
) -> (u16, Value) {
    call(
        router,
        "POST",
        &tags_uri(arn),
        Some(&json!({ "tags": tag_map(added) })),
    )
    .await
}

/// One row of the merge table: the tags one `TagResource` call carries, and the whole set the
/// resource holds once it has been applied. The rows are CUMULATIVE — each is applied to the
/// resource the row before it left.
struct MergeCase {
    case: &'static str,
    added: &'static [(&'static str, &'static str)],
    expected: &'static [(&'static str, &'static str)],
}

/// RULE: a write merges by tag key. The tags the create stored stay, a key the resource
/// already holds replaces that tag's value, and every other key adds a tag — on either kind of
/// taggable resource.
///
/// The rows span what the rule generalises over: how many tags one call carries (none, one,
/// several), whether a key is new or already held, and what the value is (ordinary text, the
/// empty string, text outside ASCII).
#[tokio::test]
async fn a_write_merges_by_tag_key_on_every_taggable_resource() {
    const ROWS: &[MergeCase] = &[
        MergeCase {
            case: "a key the resource does not hold adds a tag",
            added: &[("owner", "team-a")],
            expected: &[("env", "prod"), ("owner", "team-a")],
        },
        MergeCase {
            case: "a key it already holds replaces that tag's value",
            added: &[("owner", "team-b")],
            expected: &[("env", "prod"), ("owner", "team-b")],
        },
        MergeCase {
            case: "a value may be the empty string",
            added: &[("cost-center", "")],
            expected: &[("cost-center", ""), ("env", "prod"), ("owner", "team-b")],
        },
        MergeCase {
            case: "several tags at once, one of them a replacement",
            added: &[("env", "staging"), ("équipe", "plateforme")],
            expected: &[
                ("cost-center", ""),
                ("env", "staging"),
                ("owner", "team-b"),
                ("équipe", "plateforme"),
            ],
        },
        MergeCase {
            case: "a request carrying no tags at all changes nothing",
            added: &[],
            expected: &[
                ("cost-center", ""),
                ("env", "staging"),
                ("owner", "team-b"),
                ("équipe", "plateforme"),
            ],
        },
    ];

    let router = emulator();
    let profile_arn = tagged_profile(&router, "merged-tags", tag_map(&[("env", "prod")])).await;
    let (status, entry) = create_entry(
        &router,
        "merged-tags",
        SECRETS_EXTENSION,
        json!({ "tags": tag_map(&[("env", "prod")]) }),
    )
    .await;
    assert_eq!(status, 201, "create a tagged entry: got {entry}");
    let entry_arn = arn_of(&entry);

    for (kind, arn) in [("profile", &profile_arn), ("profile entry", &entry_arn)] {
        for row in ROWS {
            let case = format!("{kind}: {}", row.case);
            let (status, answer) = tag(&router, arn, row.added).await;
            assert_eq!(
                status, 204,
                "case {case:?}: tag {arn}: unexpected answer {status} {answer}"
            );
            let listed = listed_tags(&router, &case, arn).await;
            assert_eq!(
                listed,
                tag_map(row.expected),
                "case {case:?}: unexpected tag set on {arn}"
            );
        }
    }

    // Each resource holds its OWN set: writing the entry's left the profile's as the rows
    // above made it, even though the entry is stored inside the profile's record.
    let case = "a profile's tags are not its entry's";
    assert_eq!(
        listed_tags(&router, case, &profile_arn).await,
        tag_map(&[
            ("cost-center", ""),
            ("env", "staging"),
            ("owner", "team-b"),
            ("équipe", "plateforme"),
        ]),
        "case {case:?}: writing the entry's tags must leave the profile's alone"
    );
}

/// One row of the removal table: the keys one `UntagResource` call names, and the whole set
/// the resource holds afterwards. Cumulative, like the merge table.
struct UntagCase {
    case: &'static str,
    removed: &'static [&'static str],
    expected: &'static [(&'static str, &'static str)],
}

/// RULE: a removal takes away the tags its keys name and no others, and a key the resource
/// does not hold removes nothing — so repeating a removal leaves the same resource, which is
/// what the operation's `@idempotent` trait says of it.
///
/// The rows span how many keys one call names (one, several), whether the resource holds them
/// (held, already removed, never held), and the set the last of them leaves (empty).
#[tokio::test]
async fn a_removal_takes_away_the_keys_it_names_and_no_others() {
    const ROWS: &[UntagCase] = &[
        UntagCase {
            case: "one of the keys the resource holds",
            removed: &["stage"],
            expected: &[("env", "prod"), ("owner", "team-a")],
        },
        UntagCase {
            case: "the same key again, now that it holds none",
            removed: &["stage"],
            expected: &[("env", "prod"), ("owner", "team-a")],
        },
        UntagCase {
            case: "a key the resource never held",
            removed: &["absent"],
            expected: &[("env", "prod"), ("owner", "team-a")],
        },
        UntagCase {
            case: "every key it still holds, named at once",
            removed: &["env", "owner"],
            expected: &[],
        },
    ];

    let router = emulator();
    let arn = tagged_profile(
        &router,
        "removed-tags",
        tag_map(&[("env", "prod"), ("owner", "team-a"), ("stage", "beta")]),
    )
    .await;

    for row in ROWS {
        let case = row.case;
        let keys = row.removed;
        let (status, answer) = call(&router, "DELETE", &untag_uri(&arn, keys), None).await;
        assert_eq!(
            status, 204,
            "case {case:?}: remove {keys:?}: unexpected answer {status} {answer}"
        );
        assert_eq!(
            listed_tags(&router, case, &arn).await,
            tag_map(row.expected),
            "case {case:?}: unexpected tag set after removing {keys:?}"
        );
    }

    // A resource whose last tag is gone reports the member EMPTY, as one created with none
    // does: its tags are known, and there are none.
    let case = "the set a removal emptied";
    assert_eq!(
        listed_tags(&router, case, &arn).await,
        json!({}),
        "case {case:?}: an emptied set is reported as an empty map"
    );
}

/// RULE: a resource holds at most the tags the `TagMap` a read answers in admits (50), so a
/// write that would take it past that stores nothing — while one that only replaces values is
/// served at the ceiling, because a key already held replaces a tag rather than adding one.
#[tokio::test]
async fn a_write_past_what_the_tag_map_admits_stores_nothing() {
    let router = emulator();
    let arn = tagged_profile(&router, "filled-tags", json!({})).await;

    // 50 tags in one call: the whole of what the request's own map admits, and of what the
    // resource may hold.
    let filled: Vec<(String, String)> = (0..50)
        .map(|index| (format!("key-{index:02}"), format!("value-{index:02}")))
        .collect();
    let entries: Vec<(&str, &str)> = filled
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let (status, answer) = tag(&router, &arn, &entries).await;
    assert_eq!(status, 204, "filling the set: unexpected answer {answer}");
    let case = "the whole set the map admits";
    let listed = listed_tags(&router, case, &arn).await;
    assert_eq!(
        listed.as_object().map(serde_json::Map::len),
        Some(50),
        "case {case:?}: every tag of a full set must be listed, got {listed}"
    );

    // One more KEY would leave the resource holding more than a read could report.
    let case = "one key past the ceiling";
    let (status, refused) = tag(&router, &arn, &[("key-50", "value-50")]).await;
    assert_eq!(
        status, 400,
        "case {case:?}: must be refused, got {status} {refused}"
    );
    assert_eq!(
        error_code(&refused),
        TAG_BAD_REQUEST_CLASS,
        "case {case:?}: the tagging layer's own class, got {refused}"
    );
    assert_eq!(
        error_message(&refused),
        "1 validation error detected: Value at 'addedTags' failed to satisfy constraint: \
         Member must have length less than or equal to 50",
        "case {case:?}: got {refused}"
    );
    let listed = listed_tags(&router, case, &arn).await;
    assert_eq!(
        listed.as_object().map(serde_json::Map::len),
        Some(50),
        "case {case:?}: a refused write must store nothing, got {listed}"
    );
    assert_eq!(
        listed.get("key-50"),
        None,
        "case {case:?}: the refused tag must not be stored, got {listed}"
    );

    // A key the resource already holds replaces a tag, so it is served at the ceiling.
    let case = "a replacement at the ceiling";
    let (status, answer) = tag(&router, &arn, &[("key-00", "replaced")]).await;
    assert_eq!(
        status, 204,
        "case {case:?}: unexpected answer {status} {answer}"
    );
    let listed = listed_tags(&router, case, &arn).await;
    assert_eq!(
        listed.as_object().map(serde_json::Map::len),
        Some(50),
        "case {case:?}: a replacement adds no tag, got {listed}"
    );
    assert_eq!(
        listed.get("key-00"),
        Some(&json!("replaced")),
        "case {case:?}: the replaced value must be the one listed, got {listed}"
    );

    // Removing one makes room again: the ceiling is the SET's, not a count of writes.
    let case = "room freed by a removal";
    let (status, answer) = call(&router, "DELETE", &untag_uri(&arn, &["key-00"]), None).await;
    assert_eq!(
        status, 204,
        "case {case:?}: remove one tag: unexpected answer {status} {answer}"
    );
    let (status, answer) = tag(&router, &arn, &[("key-50", "value-50")]).await;
    assert_eq!(
        status, 204,
        "case {case:?}: the freed room must take a tag, got {status} {answer}"
    );
    let listed = listed_tags(&router, case, &arn).await;
    assert_eq!(
        listed.get("key-50"),
        Some(&json!("value-50")),
        "case {case:?}: got {listed}"
    );
}

/// RULE: a tag key outside the length `TagKey` declares (1..128) is refused, and the resource
/// keeps the set it held — the key of a map is not a member the centralized constraint walk
/// reaches, so the service states that report itself, in the same words and under the same
/// class as every other tag report.
#[tokio::test]
async fn a_tag_key_outside_the_modelled_length_is_refused() {
    let router = emulator();
    let arn = tagged_profile(&router, "bounded-keys", tag_map(&[("env", "prod")])).await;

    let longest_key = "k".repeat(128);
    let past_bound = "k".repeat(129);
    // (case, the key the write carries, the status it is answered with)
    let rows: Vec<(&str, &str, u16)> = vec![
        ("the shortest key the model admits", "k", 204),
        ("the longest key it admits", longest_key.as_str(), 204),
        ("one character past that length", past_bound.as_str(), 400),
        ("no characters at all, one short of it", "", 400),
    ];

    let mut expected = tag_map(&[("env", "prod")]);
    for (case, key, status) in rows {
        let (answered, body) = tag(&router, &arn, &[(key, "v")]).await;
        assert_eq!(
            answered, status,
            "case {case:?}: a {}-character key: got {answered} {body}",
            key.chars().count()
        );
        if status == 204 {
            if let Some(members) = expected.as_object_mut() {
                members.insert(key.to_string(), json!("v"));
            }
        } else {
            assert_eq!(
                error_code(&body),
                TAG_BAD_REQUEST_CLASS,
                "case {case:?}: the tagging layer's own class, got {body}"
            );
            assert_eq!(
                error_message(&body),
                format!(
                    "1 validation error detected: Value '{{{key}=v}}' at 'addedTags' failed to \
                     satisfy constraint: Map keys must satisfy constraint: [Member must have \
                     length less than or equal to 128, Member must have length greater than or \
                     equal to 1]"
                ),
                "case {case:?}: got {body}"
            );
        }
        assert_eq!(
            listed_tags(&router, case, &arn).await,
            expected,
            "case {case:?}: unexpected tag set"
        );
    }
}

/// One row of the refusal table: an ARN, and how both writes answer it.
struct RefusalCase {
    case: &'static str,
    resource_arn: String,
    status: u16,
    class: &'static str,
    message: &'static str,
}

/// RULE: a write resolves its resource exactly as a read does, so it answers the same classes
/// of the resource-tagging layer for a value that names no resource of this service — and a
/// refused write leaves the store as it was.
///
/// The rows span the three answers that layer gives about a value: an ARN of this vendor it
/// resolves to nothing (a profile, an entry, and a resource class this service does not tag),
/// an ARN of another vendor, and a value that is no ARN at all.
#[tokio::test]
async fn a_write_to_an_arn_that_names_no_resource_is_refused_as_the_read_is() {
    let router = emulator();
    let (status, created) = call(
        &router,
        "POST",
        "/profiles",
        Some(&json!({ "name": "addressed-tags", "tags": tag_map(&[("env", "prod")]) })),
    )
    .await;
    assert_eq!(status, 201, "create a tagged profile: got {created}");
    let arn = arn_of(&created);
    let profile_id = id_of(&created);
    let (status, entry) =
        create_entry(&router, "addressed-tags", SECRETS_EXTENSION, json!({})).await;
    assert_eq!(status, 201, "create an entry: got {entry}");

    let rows = [
        RefusalCase {
            case: "a profile this account does not hold",
            resource_arn: format!("arn:aws:cloudextensions:{REGION}:{ACCOUNT}:profiles/aaaaaaaaaa11"),
            status: 404,
            class: TAG_NOT_FOUND_CLASS,
            message: TAG_NOT_FOUND,
        },
        RefusalCase {
            case: "an entry the profile does not hold",
            resource_arn: format!(
                "arn:aws:cloudextensions:{REGION}:{ACCOUNT}:profiles/{profile_id}/entries/absent"
            ),
            status: 404,
            class: TAG_NOT_FOUND_CLASS,
            message: TAG_NOT_FOUND,
        },
        RefusalCase {
            case: "the profile's own ARN in another Region",
            resource_arn: format!(
                "arn:aws:cloudextensions:eu-central-1:{ACCOUNT}:profiles/{profile_id}"
            ),
            status: 404,
            class: TAG_NOT_FOUND_CLASS,
            message: TAG_NOT_FOUND,
        },
        RefusalCase {
            case: "a published extension, a resource class this service does not tag",
            resource_arn: format!("arn:aws:cloudextensions::aws:extensions/{SECRETS_EXTENSION}"),
            status: 404,
            class: TAG_NOT_FOUND_CLASS,
            message: TAG_NOT_FOUND,
        },
        RefusalCase {
            case: "another vendor's resource",
            resource_arn: "arn:aws:s3:::some-bucket".to_string(),
            status: 400,
            class: TAG_BAD_REQUEST_CLASS,
            message: TAG_FOREIGN_VENDOR,
        },
        RefusalCase {
            case: "a value that is no ARN at all",
            resource_arn: "profiles/abc".to_string(),
            status: 400,
            class: TAG_BAD_REQUEST_CLASS,
            message: TAG_BAD_SYNTAX,
        },
    ];

    for RefusalCase {
        case,
        resource_arn,
        status: expected,
        class,
        message,
    } in &rows
    {
        for operation in ["TagResource", "UntagResource"] {
            let case = format!("{operation}: {case}");
            let (status, refused) = match operation {
                "TagResource" => tag(&router, resource_arn, &[("env", "prod")]).await,
                _ => call(
                    &router,
                    "DELETE",
                    &untag_uri(resource_arn, &["env"]),
                    None,
                )
                .await,
            };
            assert_eq!(
                status, *expected,
                "case {case:?}: expected {expected}, got {status} {refused}"
            );
            assert_eq!(
                error_code(&refused),
                *class,
                "case {case:?}: got {refused}"
            );
            assert_eq!(
                error_message(&refused),
                *message,
                "case {case:?}: got {refused}"
            );
        }
    }

    // None of those writes reached a resource: the profile still holds exactly its own tag.
    let case = "a refused write stores nothing";
    assert_eq!(
        listed_tags(&router, case, &arn).await,
        tag_map(&[("env", "prod")]),
        "case {case:?}: the addressed profile's tags must be untouched"
    );
}
