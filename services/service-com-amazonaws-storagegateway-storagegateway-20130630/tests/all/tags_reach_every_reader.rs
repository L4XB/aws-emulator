// SPDX-License-Identifier: CC0-1.0

//! What a tag written by `AddTagsToResource` makes EVERY reader of that resource report,
//! end to end over HTTP.
//!
//! The rule under test: the tags of a resource live on that resource's ONE record, so a
//! write of them changes what every reading of that resource answers alike — the tag
//! reading (`ListTagsForResource`) and the resource's own describe — and never what any
//! other resource reports. The describe reports them sorted alphabetically by key name:
//! `smithy_query(query="doc",shape="DescribeGatewayInformationOutput",member="Tags")` and
//! `smithy_query(query="doc",shape="NFSFileShareInfo",member="Tags")` both state "A list of
//! up to 50 tags assigned to the … sorted alphabetically by key name".
//!
//! The request harness (`emulator`, `call`) is the gateway suite's — see
//! `gateway_nfs_share_lifecycle` — and the tagging helpers are `resource_tags`', so this
//! suite drives the same emulator the same way rather than building a second one.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_nfs_share_lifecycle::{call, emulator};
use crate::resource_tags::{
    activate_gateway, add_tags, all_tags, create_share, expected_tags, remove_tags, tag,
};

/// The describe that reports a resource's OWN record, per taggable kind a describe of this
/// service reaches.
#[derive(Debug, Clone, Copy)]
enum Reader {
    /// `DescribeGatewayInformation`, which carries `Tags` on the answer itself.
    Gateway,
    /// `DescribeNFSFileShares`, which carries them on the one `NFSFileShareInfo` it reports.
    NfsFileShare,
}

impl Reader {
    /// The operation this reader calls, for the case a failed assertion names.
    fn operation(self) -> &'static str {
        match self {
            Self::Gateway => "DescribeGatewayInformation",
            Self::NfsFileShare => "DescribeNFSFileShares",
        }
    }
}

/// The tags the resource's own describe reports for `resource_arn`: key to value, and the
/// keys in the order that describe listed them.
async fn described_tags(
    router: &MultiServiceRouter,
    reader: Reader,
    resource_arn: &str,
) -> (BTreeMap<String, String>, Vec<String>) {
    let request = match reader {
        Reader::Gateway => json!({ "GatewayARN": resource_arn }),
        Reader::NfsFileShare => json!({ "FileShareARNList": [resource_arn] }),
    };
    let operation = reader.operation();
    let answer = call(router, operation, request).await;
    assert_eq!(
        answer.status, 200,
        "case {resource_arn}: expected HTTP 200 from {operation}, got {} with {:?}",
        answer.status, answer.body
    );
    let reported = match reader {
        Reader::Gateway => answer.body["Tags"].clone(),
        Reader::NfsFileShare => answer.body["NFSFileShareInfoList"][0]["Tags"].clone(),
    };
    let listed = reported.as_array().cloned().unwrap_or_else(|| {
        panic!(
            "case {resource_arn}: {operation} must report the resource's tags, got {:?}",
            answer.body
        )
    });
    let order: Vec<String> = listed
        .iter()
        .map(|entry| entry["Key"].as_str().unwrap_or_default().to_string())
        .collect();
    (expected_tags(&listed), order)
}

/// What one step of the sequence below asks of a resource's tags.
enum Change {
    /// Tags `AddTagsToResource` puts on the resource.
    Add(Vec<Value>),
    /// Keys `RemoveTagsFromResource` drops from it.
    Remove(Vec<String>),
}

/// One step: what it changes and the tags the resource must report to every reader
/// afterwards.
struct Step {
    case: &'static str,
    change: Change,
    reported: Vec<Value>,
}

/// The keys `keys` names, as `TagKeys` carries them.
fn keys(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| (*key).to_string()).collect()
}

/// The sequence every resource below is taken through, differing in the COUNT of tags a
/// step names (none, one, several), in whether a named key is one the resource already
/// CARRIES, and in the FORM of the key — the punctuation `TagKey`'s pattern
/// `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$` admits, from
/// `smithy_query(query="shape",shape="Tag")`. The keys are deliberately given out of
/// alphabetical order, so the order a describe reports is the service's and not the
/// request's.
fn steps() -> Vec<Step> {
    vec![
        Step {
            case: "one key the resource does not carry",
            change: Change::Add(vec![tag("team", "backup")]),
            reported: vec![tag("env", "staging"), tag("team", "backup")],
        },
        Step {
            case: "several keys at once, one of them already carried",
            change: Change::Add(vec![
                tag("env", "prod"),
                tag("cost-center", "4711"),
                tag("backup:window", "02:00"),
            ]),
            reported: vec![
                tag("backup:window", "02:00"),
                tag("cost-center", "4711"),
                tag("env", "prod"),
                tag("team", "backup"),
            ],
        },
        Step {
            case: "the same pairs once more",
            change: Change::Add(vec![
                tag("env", "prod"),
                tag("cost-center", "4711"),
                tag("backup:window", "02:00"),
            ]),
            reported: vec![
                tag("backup:window", "02:00"),
                tag("cost-center", "4711"),
                tag("env", "prod"),
                tag("team", "backup"),
            ],
        },
        Step {
            case: "no tag at all",
            change: Change::Add(Vec::new()),
            reported: vec![
                tag("backup:window", "02:00"),
                tag("cost-center", "4711"),
                tag("env", "prod"),
                tag("team", "backup"),
            ],
        },
        Step {
            case: "a key it carries dropped",
            change: Change::Remove(keys(&["cost-center"])),
            reported: vec![
                tag("backup:window", "02:00"),
                tag("env", "prod"),
                tag("team", "backup"),
            ],
        },
        Step {
            case: "a key it does not carry dropped",
            change: Change::Remove(keys(&["nothing-carries-this"])),
            reported: vec![
                tag("backup:window", "02:00"),
                tag("env", "prod"),
                tag("team", "backup"),
            ],
        },
    ]
}

/// RULE: a resource's tags live on that resource's one record, so a write of them — a tag
/// added, a carried key given another value, a key dropped — changes what every reading of
/// that resource reports, the tag reading and the resource's own describe alike, and leaves
/// every other resource reporting exactly what it reported before. The describe reports a
/// resource's tags sorted alphabetically by key name.
#[tokio::test]
async fn a_tag_write_changes_what_every_reader_of_that_resource_reports() {
    let router = emulator();
    let created = vec![tag("env", "staging")];
    let gateway = activate_gateway(&router, "reader-host-gw", &created).await;
    let share = create_share(&router, &gateway, "reader-share-token", &created).await;

    // Every kind of resource a describe of this service reports the record of. The gateway
    // is walked first and the share second, so the final check below also shows the share's
    // writes left the gateway it lives on alone.
    let resources = [
        ("a gateway", Reader::Gateway, gateway.clone()),
        ("an NFS file share", Reader::NfsFileShare, share.clone()),
    ];
    let mut finally: Vec<(&str, Reader, String, Vec<Value>)> = Vec::new();

    for (kind, reader, resource) in resources {
        let mut last = created.clone();
        for step in steps() {
            let Step {
                case,
                change,
                reported,
            } = step;
            match &change {
                Change::Add(tags) => {
                    let answer = add_tags(&router, &resource, tags).await;
                    assert_eq!(
                        answer.status, 200,
                        "case {kind}, {case}: expected HTTP 200 from AddTagsToResource, got \
                         {} with {:?}",
                        answer.status, answer.body
                    );
                }
                Change::Remove(dropped) => {
                    let answer = remove_tags(&router, &resource, dropped).await;
                    assert_eq!(
                        answer.status, 200,
                        "case {kind}, {case}: expected HTTP 200 from \
                         RemoveTagsFromResource, got {} with {:?}",
                        answer.status, answer.body
                    );
                }
            }

            let expected = expected_tags(&reported);
            let (listed, _) = all_tags(&router, &resource, None).await;
            assert_eq!(
                listed, expected,
                "case {kind}, {case}: expected ListTagsForResource to report {expected:?}, \
                 got {listed:?}"
            );

            let (described, order) = described_tags(&router, reader, &resource).await;
            assert_eq!(
                described, expected,
                "case {kind}, {case}: expected {} to report {expected:?}, got {described:?}",
                reader.operation()
            );
            let mut sorted = order.clone();
            sorted.sort();
            assert_eq!(
                order,
                sorted,
                "case {kind}, {case}: {} must report the tags sorted by key name, got \
                 {order:?}",
                reader.operation()
            );

            last = reported;
        }
        finally.push((kind, reader, resource, last));
    }

    // Every resource still reports exactly what its own last write left it carrying: a
    // write reaches the one resource its `ResourceARN` names.
    for (kind, reader, resource, expected) in finally {
        let expected = expected_tags(&expected);
        let (listed, _) = all_tags(&router, &resource, None).await;
        assert_eq!(
            listed, expected,
            "case {kind} after every other write: expected ListTagsForResource to report \
             {expected:?}, got {listed:?}"
        );
        let (described, _) = described_tags(&router, reader, &resource).await;
        assert_eq!(
            described, expected,
            "case {kind} after every other write: expected {} to report {expected:?}, got \
             {described:?}",
            reader.operation()
        );
    }
}
