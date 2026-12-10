// SPDX-License-Identifier: CC0-1.0

//! How a stored export applies the caller's `s3KeyPrefix` to every key it renders.
//!
//! RULE: wherever this service renders a key for an export, the `s3KeyPrefix` the start
//! named is reproduced verbatim and joined to the rendering that follows it with exactly
//! one separator, and an export that carries no prefix renders that tail alone. The two
//! renderings a client sees are rendered through that one join: the key space the
//! export's run WRITES its artifacts under (reached by `StartDomainExport`) and the
//! value a finished export PUBLISHES for its `exportManifest` member (reached by
//! `GetExport`), which differ in their tail and in nothing else.
//!
//! `s3KeyPrefix` is "the prefix string to be used to generate the S3 object keys for
//! export artifacts" (`smithy_query(query="operation",operation="StartDomainExport")`),
//! so the prefix is the caller's own text and the service contributes the separator that
//! follows it.
//!
//! Each row drives both renderings off the SAME stored record, and compares them against
//! that record's own tails taken with the prefix removed — so a join applied in one place
//! and not the other, or applied differently in the two places, fails here. The rows
//! differ along what the rule generalises over: whether a prefix was named at all and the
//! form it takes (a trailing separator, none, nested elements, a space and dots, the
//! modelled 850-character maximum).

use std::sync::Arc;

use serde_json::{json, Value};

use service_com_amazonaws_simpledbv2_simpledbv2::state::domain_export_run::{
    export_objects, ExportObject,
};
use service_com_amazonaws_simpledbv2_simpledbv2::state::ComAmazonawsSimpledbv2Simpledbv2State;

use crate::domain_export_lifecycle::{
    declare_domains, emulator_over, member, ok_call, poll_until_succeeded, LONGEST_KEY_PREFIX,
};

/// The bucket every export below is pointed at — a name the modelled `S3BucketName`
/// pattern admits, so no row is refused on it.
const BUCKET: &str = "key-prefix-join-bucket";

/// One row: the case, the `s3KeyPrefix` the start names (`None` names none at all), and
/// the domain it exports.
type Row = (&'static str, Option<&'static str>, &'static str);

fn rows() -> Vec<Row> {
    vec![
        ("no key prefix at all", None, "join-unprefixed"),
        (
            "a prefix ending in a separator",
            Some("exports/"),
            "join-trailing-separator",
        ),
        (
            "a prefix with no trailing separator",
            Some("exports"),
            "join-no-separator",
        ),
        ("a nested prefix", Some("tenant/42/daily/"), "join-nested"),
        (
            "a prefix carrying a space and dots",
            Some("my dumps/v1.2/"),
            "join.spaced-prefix_9",
        ),
        (
            "a prefix at the modelled 850-character maximum",
            Some(LONGEST_KEY_PREFIX),
            "join-longest",
        ),
    ]
}

/// `tail` under `prefix`, as the rule joins them: the caller's text verbatim, one
/// separator, then the tail — and the tail alone when no prefix was named.
fn under(prefix: Option<&str>, tail: &str) -> String {
    match prefix {
        Some(prefix) => format!("{prefix}/{tail}"),
        None => tail.to_string(),
    }
}

/// The written key space and the published manifest rendering of the export `arn`, each
/// taken from the record the handler really stored with its prefix REMOVED: the tails the
/// join is applied to.
fn tails_without_prefix(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    arn: &str,
) -> (String, String) {
    let state = engine.state::<ComAmazonawsSimpledbv2Simpledbv2State>();
    let store = state.lock();
    let stored = store
        .export(arn)
        .unwrap_or_else(|| panic!("case {case:?}: the start stored the export {arn:?}"));
    let mut bare = stored.clone();
    bare.s3_key_prefix = None;
    (bare.export_key_prefix(), bare.reported_manifest_key())
}

/// The objects the export `arn` writes, composed off the record the handler stored and
/// the domain the store really holds.
fn written_objects(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    arn: &str,
    domain: &str,
) -> Vec<ExportObject> {
    let state = engine.state::<ComAmazonawsSimpledbv2Simpledbv2State>();
    let store = state.lock();
    let stored = store
        .export(arn)
        .unwrap_or_else(|| panic!("case {case:?}: the start stored the export {arn:?}"));
    let held = store
        .domain(domain)
        .unwrap_or_else(|| panic!("case {case:?}: the account holds {domain:?}"));
    export_objects(stored, held)
}

/// The body of the start one row makes.
fn start_body(prefix: Option<&str>, domain: &str, round: usize) -> Value {
    let mut request = json!({
        "domainName": domain,
        "s3Bucket": BUCKET,
        // A token of this row's own, so no start is the idempotent repeat of another.
        "clientToken": format!("key-prefix-join-token-{round}"),
    });
    if let Some(prefix) = prefix {
        request["s3KeyPrefix"] = json!(prefix);
    }
    request
}

#[tokio::test]
async fn every_key_an_export_renders_joins_the_callers_prefix_the_same_way() {
    let rows = rows();
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let domains: Vec<&str> = rows.iter().map(|(_, _, domain)| *domain).collect();
    declare_domains(&engine, &domains);
    let router = emulator_over(Arc::clone(&engine));

    // Every row's export is started first, so the clock runs all of them at once and no
    // row waits on another's span.
    let mut started: Vec<(Row, String)> = Vec::new();
    for (round, row) in rows.into_iter().enumerate() {
        let (case, prefix, domain) = row;
        let accepted =
            ok_call(&router, "StartDomainExport", &start_body(prefix, domain, round)).await;
        let arn = member(&accepted, "exportArn")
            .unwrap_or_else(|| panic!("case {case:?}: no exportArn in {accepted:?}"));
        started.push((row, arn));
    }

    for ((case, prefix, domain), arn) in started {
        let (written_tail, published_tail) = tails_without_prefix(&engine, case, &arn);

        // The key space `StartDomainExport`'s run writes under: every object of it sits
        // under the caller's prefix joined to that space's own tail.
        let space = under(prefix, &written_tail);
        let objects = written_objects(&engine, case, &arn, domain);
        let keys: Vec<&String> = objects.iter().map(|object| &object.key).collect();
        assert!(
            !keys.is_empty(),
            "case {case:?}: the export writes at least one object"
        );
        for key in &keys {
            assert!(
                key.starts_with(&space),
                "case {case:?}: every written key sits under {space:?}, got {key:?}"
            );
        }

        // The value `GetExport` publishes once the export finished: the same prefix,
        // joined the same way, to a tail of its own.
        let succeeded = poll_until_succeeded(&router, case, &arn).await;
        let published = member(&succeeded, "exportManifest");
        let expected = under(prefix, &published_tail);
        assert_eq!(
            published.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the published manifest key {expected:?}, got \
             {published:?} in {succeeded:?}"
        );
        let published = published.unwrap_or_default();

        match prefix {
            Some(prefix) => {
                // The caller's text travels verbatim at the head of both renderings, and
                // the service adds exactly one separator of its own after it: the tail
                // the prefix is removed from begins with no separator at all.
                for (what, rendered, tail) in [
                    ("written key space", &space, &written_tail),
                    ("published manifest key", &published, &published_tail),
                ] {
                    assert_eq!(
                        rendered.strip_prefix(prefix).map(str::to_string),
                        Some(format!("/{tail}")),
                        "case {case:?}: the {what} is the prefix {prefix:?} verbatim, one \
                         separator, then {tail:?}, got {rendered:?}"
                    );
                    assert!(
                        !tail.starts_with('/'),
                        "case {case:?}: the {what}'s tail contributes no separator of its \
                         own, got {tail:?}"
                    );
                }
            }
            None => {
                // Nothing to join to: each rendering is its tail alone, with no leading
                // separator standing in for the prefix nobody named.
                assert_eq!(
                    (space.as_str(), published.as_str()),
                    (written_tail.as_str(), published_tail.as_str()),
                    "case {case:?}: with no prefix each rendering is its tail alone, got \
                     {space:?} and {published:?}"
                );
            }
        }

        // Both renderings carry the caller's prefix, and still differ: the published value
        // is a rendering of the export's manifest, not the key its artifacts were written
        // at.
        assert_ne!(
            published, space,
            "case {case:?}: the published manifest key is not the written key space"
        );
    }
}
