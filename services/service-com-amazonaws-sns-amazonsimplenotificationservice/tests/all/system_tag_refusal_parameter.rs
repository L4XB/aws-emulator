// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE Amazon SNS refuses a caller's attempt to mutate a tag in the reserved
//! `aws:` namespace with, driven end-to-end over the awsQuery wire.
//!
//! The rule asserted here: the refusal names the resource's TAG SET as the offending
//! parameter — the guard is on the tags a write would leave the topic holding — so the
//! same `InvalidParameter` sentence comes back whichever call carried the write and
//! whichever input member the keys travelled in, including the call that removes tags by
//! KEY. The refused write also leaves the topic's tags exactly as they were.
//!
//! The rows differ along what the rule generalises over: the operation and so the input
//! member (`CreateTopic`'s and `TagResource`'s `Tags`, `UntagResource`'s `TagKeys`), the
//! reserved key (each namespace a provisioning service writes in, the bare prefix, a
//! cased spelling), the key's position in a list that also carries a key of the caller's
//! own, and whether the topic already holds the key being written or removed.

use super::topics_subscriptions_publish::{Answer, Sns};

/// The whole sentence SNS refuses a caller's write to the reserved tag namespace with,
/// spelled out as the recorded refusal states it rather than imported from the
/// implementation: the TEXT is what the rule owes a caller, so an expectation that read
/// the service's own constant could not catch a text regression.
const SYSTEM_TAG_REFUSAL: &str = "Invalid parameter: Tags Reason: Caller is an end user \
                                  and not allowed to mutate system tags";

/// The awsQuery error code the condition carries.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// Which write of a topic's tag set a row drives, and therefore which input member the
/// keys arrive in.
#[derive(Debug, Clone, Copy)]
enum Path {
    /// `CreateTopic`, whose tags arrive in `Tags`.
    Create,
    /// `TagResource`, whose tags arrive in `Tags`.
    Tag,
    /// `UntagResource`, whose keys arrive in `TagKeys`.
    Untag,
}

/// Drive `keys` through `path` against `topic` (or, on the create path, as the tags of a
/// new topic named `fresh_name`).
async fn write_tag_keys(
    sns: &Sns,
    path: Path,
    topic: &str,
    fresh_name: &str,
    keys: &[&str],
) -> Answer {
    let mut params: Vec<(String, String)> = Vec::new();
    match path {
        Path::Create => params.push(("Name".to_string(), fresh_name.to_string())),
        Path::Tag | Path::Untag => {
            params.push(("ResourceArn".to_string(), topic.to_string()))
        }
    }
    for (index, key) in keys.iter().enumerate() {
        let position = index + 1;
        match path {
            Path::Create | Path::Tag => {
                params.push((format!("Tags.member.{position}.Key"), (*key).to_string()));
                params.push((
                    format!("Tags.member.{position}.Value"),
                    "written-by-a-caller".to_string(),
                ));
            }
            Path::Untag => {
                params.push((format!("TagKeys.member.{position}"), (*key).to_string()))
            }
        }
    }
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let action = match path {
        Path::Create => "CreateTopic",
        Path::Tag => "TagResource",
        Path::Untag => "UntagResource",
    };
    sns.call(action, &borrowed).await
}

/// The tags `ListTagsForResource` reports for `topic`, as `(key, value)` pairs in the
/// order the response lists them.
async fn listed_tags(sns: &Sns, topic: &str) -> Vec<(String, String)> {
    let answer = sns
        .call("ListTagsForResource", &[("ResourceArn", topic)])
        .await;
    assert_eq!(
        answer.status, 200,
        "ListTagsForResource: expected 200, got {} / {}",
        answer.status, answer.body
    );
    let keys = answer.elements("Key");
    let values = answer.elements("Value");
    keys.into_iter().zip(values).collect()
}

/// Every write of a topic's tag set refuses a key in the reserved namespace with the
/// sentence that names the TAG SET — never the input member the keys happened to arrive
/// in — and the refused write changes nothing the topic holds.
#[tokio::test]
async fn a_reserved_tag_key_refusal_names_the_tag_set_on_every_write_path() {
    let sns = Sns::new();
    let topic = sns.topic("system-tag-refusal").await;

    // What a provisioning service recorded on the topic from inside the emulator: the
    // keys a client is then not allowed to remove. Written straight into the record,
    // which is the state that path leaves behind, plus one tag of the caller's own.
    let planted: &[(&str, &str)] = &[
        ("aws:cloudformation:stack-name", "a-stack"),
        ("aws:cloudformation:stack-id", "a-stack-id"),
        ("aws:cloudformation:logical-id", "a-logical-id"),
        ("team", "payments"),
    ];
    {
        let state = sns.state();
        let mut store = state.lock();
        let record = store
            .topics
            .get_mut(&topic)
            .expect("the created topic is in the store");
        for (key, value) in planted {
            record.tags.insert((*key).to_string(), (*value).to_string());
        }
    }

    // (case, the path, the keys the request carries)
    let cases: &[(&str, Path, &[&str])] = &[
        // The three keys a provisioning service records on a resource it creates.
        (
            "removing the stack name a resource belongs to",
            Path::Untag,
            &["aws:cloudformation:stack-name"],
        ),
        (
            "removing that stack's id",
            Path::Untag,
            &["aws:cloudformation:stack-id"],
        ),
        (
            "removing the resource's logical id",
            Path::Untag,
            &["aws:cloudformation:logical-id"],
        ),
        // A reserved key the topic does not hold: the namespace is refused, not the
        // absence of the tag.
        (
            "removing another service's own namespace",
            Path::Untag,
            &["aws:servicecatalog:provisioned"],
        ),
        (
            "removing the bare prefix as the whole key",
            Path::Untag,
            &["aws:"],
        ),
        (
            "removing the prefix in mixed case",
            Path::Untag,
            &["Aws:CloudFormation:Stack-Name"],
        ),
        // The reserved key behind a key of the caller's own: the whole request is
        // refused, wherever in the list the offending key sits.
        (
            "removing a caller's key and a reserved one together",
            Path::Untag,
            &["team", "aws:cloudformation:stack-name"],
        ),
        // The two paths that ADD tags answer the same sentence, on the same keys.
        (
            "overwriting the stack name a resource belongs to",
            Path::Tag,
            &["aws:cloudformation:stack-name"],
        ),
        (
            "adding a key in another service's namespace",
            Path::Tag,
            &["aws:servicecatalog:provisioned"],
        ),
        (
            "adding a caller's key and a reserved one together",
            Path::Tag,
            &["team", "Aws:Reserved"],
        ),
        (
            "creating a topic carrying a stack id",
            Path::Create,
            &["aws:cloudformation:stack-id"],
        ),
        (
            "creating a topic carrying the bare prefix",
            Path::Create,
            &["aws:"],
        ),
    ];

    for (index, (case, path, keys)) in cases.iter().enumerate() {
        let fresh_name = format!("system-tag-refusal-fresh-{index}");
        let answer = write_tag_keys(&sns, *path, &topic, &fresh_name, keys).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} / {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.code(),
            INVALID_PARAMETER,
            "case {case:?}: expected the {INVALID_PARAMETER} code, got {}",
            answer.body
        );
        assert_eq!(
            answer.element("Message").as_deref(),
            Some(SYSTEM_TAG_REFUSAL),
            "case {case:?}: expected the sentence naming the tag set, got {}",
            answer.body
        );
        assert!(
            !answer.body.contains("TagKeys"),
            "case {case:?}: the refusal must not name the input member the keys arrived \
             in, got {}",
            answer.body
        );
    }

    // Nothing the refused writes asked for happened: the planted tags are all still
    // there, with their values, and no caller value replaced one.
    let held = listed_tags(&sns, &topic).await;
    for (key, value) in planted {
        assert!(
            held.contains(&((*key).to_string(), (*value).to_string())),
            "case {key:?}: the refused writes must leave the tag as it was, got {held:?}"
        );
    }
    assert_eq!(
        held.len(),
        planted.len(),
        "the refused writes must have added no tag, got {held:?}"
    );

    // And the rule refuses only the reserved namespace: a key of the caller's own is
    // still the caller's to remove, through the very member the refusals do not name.
    let removed = write_tag_keys(&sns, Path::Untag, &topic, "unused", &["team"]).await;
    assert_eq!(
        removed.status, 200,
        "a key of the caller's own must be removable, got {} / {}",
        removed.status, removed.body
    );
    let held = listed_tags(&sns, &topic).await;
    assert!(
        !held.iter().any(|(key, _)| key == "team"),
        "the removed key must be gone, got {held:?}"
    );
    assert_eq!(
        held.len(),
        planted.len() - 1,
        "removing one key must leave the rest, got {held:?}"
    );
}
