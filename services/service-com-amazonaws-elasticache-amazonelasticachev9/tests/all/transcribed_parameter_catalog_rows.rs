// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the per-parameter METADATA a cache parameter read
//! publishes for the rows whose published wording and published value set this
//! crate transcribes — `Parameter$Description` and `Parameter$AllowedValues`.
//!
//! The rule under test: a published catalog row's `Description` is the service's
//! own one-line wording for that setting and its `AllowedValues` is the set the
//! engine really constrains the setting to, both transcribed as published — never
//! a sentence or a wider range composed here — so every read that reports the row
//! reports the same text, every family whose line carries the setting reports it
//! alike, a setting the engine RENAMED reports one published row under either
//! spelling, and a write is held to exactly the published set (a value AWS
//! rejects is refused here too).
//!
//! The rows below therefore span what the rule generalises over: the SETTING
//! (five of them, a flag, two counters and the list encoding's size under both
//! of its spellings), the FAMILY that publishes it (four published lines of the
//! Redis OSS-compatible catalog, above and below the rename), the READ that
//! reports it (a group of one's own, the family's default group, and the
//! engine-default read) and, for the value sets, each published bound and one
//! past it.
//!
//! Every assertion goes over the wire through the same router the production
//! emulator mounts, reusing the harness in [`crate::harness`], the parameter
//! scanners in [`crate::describe_cache_parameters`] and the writer in
//! [`crate::modify_cache_parameter_group`]; only the HTTP status and the XML body
//! are inspected, so metadata that was not read out of the persisted catalog
//! cannot pass. The description and value-set columns are LITERALS, so a row
//! re-authored into prose of this crate's own fails here rather than being echoed
//! back.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::describe_cache_parameters::{create_group, describe_ok, one};
use crate::harness::{params, Emulator, Reply};
use crate::modify_cache_parameter_group::{effective, modify, modify_ok, refused};

/// The published description of the list encoding's size setting, which the
/// Redis OSS 7.0 listpack rename left word for word as it was — so both
/// spellings of that one row are asserted against the same sentence.
const LIST_ENCODING_SIZE: &str = "The number of entries allowed per internal list node can be \
                                  specified as a fixed maximum size or a maximum number of \
                                  elements";

/// The published value set of the same row: the engine's five size-based values
/// as discrete values, in front of the entry-count range.
const LIST_ENCODING_SIZE_VALUES: &str = "-5,-4,-3,-2,-1,1-";

/// One published row: the family whose catalog carries it, the parameter, the
/// published `Description` and the published `AllowedValues`.
///
/// Source: the published parameter tables of the Redis OSS-compatible engines —
/// the latency-tracking flag, the two LFU eviction counters, the quicklist
/// compression depth and the list encoding's size setting under both of its
/// spellings, each with that table's own wording (its own capitalisation and its
/// own stop or lack of one) and its own value set. The rows name four different
/// families, including the pre-rename spelling no current family publishes, so
/// the setting a recorded call happens to read is one row of several.
const PUBLISHED_ROWS: [(&str, &str, &str, &str); 8] = [
    (
        "redis7",
        "latency-tracking",
        "Track the per command latencies and enable exporting the percentile distribution via \
         the INFO latencystats command and cumulative latency distributions (histograms) via \
         the LATENCY command.",
        "yes,no",
    ),
    (
        "redis7",
        "lfu-decay-time",
        "The amount of time in minutes to decrement the key counter for LFU eviction policy",
        "0-",
    ),
    (
        "redis7",
        "lfu-log-factor",
        "The log factor for incrementing key counter for LFU eviction policy",
        "1-",
    ),
    (
        // The same row on another family of the same catalog: a published row is
        // the parameter's, not the family's.
        "valkey9",
        "lfu-log-factor",
        "The log factor for incrementing key counter for LFU eviction policy",
        "1-",
    ),
    (
        "redis7",
        "list-compress-depth",
        "Number of quicklist ziplist nodes from each side of the list to exclude from \
         compression. The head and tail of the list are always uncompressed for fast push/pop \
         operations",
        "0-",
    ),
    (
        "redis7",
        "list-max-listpack-size",
        LIST_ENCODING_SIZE,
        LIST_ENCODING_SIZE_VALUES,
    ),
    (
        "valkey7",
        "list-max-listpack-size",
        LIST_ENCODING_SIZE,
        LIST_ENCODING_SIZE_VALUES,
    ),
    (
        // The pre-rename spelling of that same setting, published by the lines
        // below Redis OSS 7.0 — a row no recorded call of the current family
        // names at all.
        "redis6.x",
        "list-max-ziplist-size",
        LIST_ENCODING_SIZE,
        LIST_ENCODING_SIZE_VALUES,
    ),
];

/// One write row: the family, the parameter, the value a client asks for and
/// whether the published set covers it.
///
/// Source: the published `AllowedValues` of the rows above, taken at each
/// bound they state and one step past it — the bottom of each open range and the
/// value below it, the lowest and the highest of the list encoding's discrete
/// size values and the value past each, and the gap between those values and the
/// entry-count range. A row whose published floor is zero is here too, so the
/// table does not assume one floor for every counter.
const WRITE_ROWS: [(&str, &str, &str, bool); 14] = [
    // The LFU log factor counts from one: zero is one step below the published
    // floor and is refused, as it is by the engine.
    ("redis7", "lfu-log-factor", "1", true),
    ("redis7", "lfu-log-factor", "100", true),
    ("redis7", "lfu-log-factor", "0", false),
    ("redis7", "lfu-log-factor", "-1", false),
    // The decay time's own published floor IS zero, which is what keeps the two
    // counters apart.
    ("redis7", "lfu-decay-time", "0", true),
    ("redis7", "lfu-decay-time", "-1", false),
    // The list encoding's size setting: the five discrete size values, the
    // entry-count range, and the values just outside each.
    ("redis7", "list-max-listpack-size", "-5", true),
    ("redis7", "list-max-listpack-size", "-1", true),
    ("redis7", "list-max-listpack-size", "1", true),
    ("redis7", "list-max-listpack-size", "128", true),
    ("redis7", "list-max-listpack-size", "-6", false),
    ("redis7", "list-max-listpack-size", "0", false),
    // The same set under the pre-rename spelling.
    ("redis6.x", "list-max-ziplist-size", "-5", true),
    ("redis6.x", "list-max-ziplist-size", "0", false),
];

/// The default group of `family`: the group every published family's catalog can
/// also be read through.
fn default_group(family: &str) -> String {
    format!("default.{family}")
}

/// Read the whole catalog of `group` in one page: the documented maximum
/// `MaxRecords` is 100, which is above every published family's parameter count.
async fn describe_whole(emulator: &Emulator, group: &str) -> Reply {
    describe_ok(emulator, group, &[("MaxRecords", "100")]).await
}

/// Read a family's engine defaults — the OTHER read that reports the same
/// catalog rows.
async fn engine_defaults(emulator: &Emulator, family: &str) -> Reply {
    let reply = emulator
        .call(
            "DescribeEngineDefaultParameters",
            &params(&[
                ("CacheParameterGroupFamily", family),
                ("MaxRecords", "100"),
            ]),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {family}: DescribeEngineDefaultParameters must answer 200, got {} {}",
        reply.status, reply.body
    );
    reply
}

/// A group of `family`'s own, named for `index`.
async fn own_group(emulator: &Emulator, index: usize, family: &str) -> String {
    let group = format!("transcribed-{index}");
    create_group(emulator, &group, family).await;
    group
}

#[tokio::test]
async fn a_published_row_reports_its_catalogs_own_wording_and_value_set_through_every_read() {
    let emulator = Emulator::new();

    for (index, (family, parameter, description, allowed)) in PUBLISHED_ROWS.into_iter().enumerate()
    {
        let group = own_group(&emulator, index, family).await;
        // The axis: the READ. A group of one's own is what a client creates and
        // then renders; the family's default group and the engine-default read
        // report the same published rows.
        let reads = [
            ("own-group", describe_whole(&emulator, &group).await),
            (
                "default-group",
                describe_whole(&emulator, &default_group(family)).await,
            ),
            ("engine-defaults", engine_defaults(&emulator, family).await),
        ];
        for (read, reply) in &reads {
            let case = format!("{family}/{parameter}/{read}");
            let row = one(reply, &case, parameter);
            assert_eq!(
                row.field("Description"),
                Some(description),
                "case {case}: expected the published description {description:?}, got {row:?}"
            );
            assert_eq!(
                row.field("AllowedValues"),
                Some(allowed),
                "case {case}: expected the published value set {allowed:?}, got {row:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_write_is_held_to_the_published_value_set_and_leaves_the_wording_alone() {
    let emulator = Emulator::new();

    for (index, (family, parameter, value, covered)) in WRITE_ROWS.into_iter().enumerate() {
        let group = own_group(&emulator, 100 + index, family).await;
        let case = format!("{family}/{parameter}={value:?}");
        let before = describe_whole(&emulator, &group).await;
        let published = one(&before, &case, parameter);
        let allowed = published
            .field("AllowedValues")
            .unwrap_or_default()
            .to_string();
        let description = published
            .field("Description")
            .unwrap_or_default()
            .to_string();
        let default = published
            .field("ParameterValue")
            .unwrap_or_default()
            .to_string();

        if covered {
            modify_ok(&emulator, &case, &group, &[(parameter, value)]).await;
            let (reported_value, source) = effective(&emulator, &case, &group, parameter).await;
            assert_eq!(
                (reported_value.as_str(), source.as_str()),
                (value, state::PARAMETER_SOURCE_USER),
                "case {case}: a value the published set covers is stored and reported as the \
                 customer's, got {reported_value:?}/{source:?}"
            );
        } else {
            let reply = modify(&emulator, &group, &[(parameter, value)]).await;
            let message = refused(&case, &reply, 400, "InvalidParameterValue").to_string();
            assert!(
                message.contains(&allowed) && message.contains(value),
                "case {case}: the refusal must name the published set {allowed} and the \
                 rejected value, got {message}"
            );
            let (reported_value, source) = effective(&emulator, &case, &group, parameter).await;
            assert_eq!(
                (reported_value.as_str(), source.as_str()),
                (default.as_str(), state::PARAMETER_SOURCE_SYSTEM),
                "case {case}: a refused write must leave the engine's own value in place, got \
                 {reported_value:?}/{source:?}"
            );
        }

        // Either way the row's published metadata is untouched: what a write
        // moves is the value and the source it is reported under.
        let after = describe_whole(&emulator, &group).await;
        let row = one(&after, &case, parameter);
        assert_eq!(
            (row.field("Description"), row.field("AllowedValues")),
            (Some(description.as_str()), Some(allowed.as_str())),
            "case {case}: a write must leave the published wording and value set alone, got \
             {row:?}"
        );
    }
}

#[tokio::test]
async fn one_setting_renamed_by_the_engine_publishes_one_row_under_either_spelling() {
    let emulator = Emulator::new();

    // The axis: the version line. A family whose line covers the release that
    // introduced the setting reports it under exactly one spelling — the one its
    // own engine release has — and the row it reports is the same published row
    // either way; a line below that release publishes neither spelling.
    let spellings = ["list-max-listpack-size", "list-max-ziplist-size"];
    // The release the list encoding's size setting replaced the earlier pair of
    // bounds at (`state::WITHDRAWN_PARAMETERS`: the entry-count and entry-size
    // rows are withdrawn from Redis OSS 3.2 on, which is where this one
    // arrives).
    let introduced = state::version_rank("3.2.4");
    for family in state::PARAMETER_GROUP_FAMILIES {
        // A list is a Redis OSS-compatible collection, so only the families of
        // those two engines publish the setting at all.
        let engine = state::family_engine(family);
        if engine != state::DEFAULT_ENGINE && engine != state::ENGINE_VALKEY {
            continue;
        }
        let (_, line, _) = state::family_line(family)
            .unwrap_or_else(|| panic!("case {family}: a published family names its line"));
        let expected = usize::from(line >= introduced);
        let reply = describe_whole(&emulator, &default_group(family)).await;
        let rows: Vec<_> = crate::describe_cache_parameters::reported(&reply)
            .into_iter()
            .filter(|row| spellings.contains(&row.name.as_str()))
            .collect();
        assert_eq!(
            rows.len(),
            expected,
            "case {family}: expected {expected} spelling(s) of the renamed setting, got {:?}",
            rows.iter().map(|row| row.name.clone()).collect::<Vec<_>>()
        );
        for row in &rows {
            assert_eq!(
                (row.field("Description"), row.field("AllowedValues")),
                (Some(LIST_ENCODING_SIZE), Some(LIST_ENCODING_SIZE_VALUES)),
                "case {family}/{}: both spellings carry the one published row, got {row:?}",
                row.name
            );
        }
    }
}
