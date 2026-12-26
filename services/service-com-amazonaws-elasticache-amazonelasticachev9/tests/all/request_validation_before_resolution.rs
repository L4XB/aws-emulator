// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHEN this service judges a request against WHAT it then resolves.
//!
//! The rules under test, both of them about order:
//!
//! * a paginated report that publishes a member selecting ONE resource does not serve that
//!   member together with the pagination token — the first selects a single record and the
//!   second resumes a listing, so the pair is two different answers and is refused as the
//!   incompatible set of parameters it is (HTTP 400, `InvalidParameterCombination`, the
//!   operation's own fixed sentence) whatever the token HOLDS, ahead of the token being
//!   decoded and ahead of the resource being resolved;
//! * the name a call gives for the serverless cache snapshot it READS has to be one a
//!   snapshot of this service could have been stored under — not blank, and within the
//!   identifier form — and that is judged BEFORE the name is used as a lookup key, so a
//!   request that named no snapshot is answered as the bad parameter value it is (HTTP 400,
//!   `InvalidParameterValue`) rather than as a snapshot the account does not hold.
//!
//! Each test is a table: the rows span what the rule generalises over — which operation is
//! asked, what the token holds, which other parameters travel beside it, the resource the
//! selector names, and the way a name misses the identifier form — and each carries the
//! control that shows the refusal is about the ORDER rather than about the parameter: the
//! selector alone is served, the token alone is judged as a token, and a name that could
//! identify a snapshot reaches the lookup.
//!
//! The expected sentences are written out here on purpose: a test that built them from the
//! same constant the service reads would pass whatever that constant said.

use crate::harness::{assert_refusal, params, settle_pending_changes, Emulator};

/// The awsQuery error code ElastiCache names an incompatible set of parameters with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// The awsQuery error code ElastiCache names a bad parameter value with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// How this service refuses a `Marker` that names no position at all: the identifier rule a
/// cursor is judged by, stated over the parameter, with nothing of the request in it.
const MALFORMED_MARKER: &str = "The parameter Marker is not a valid identifier. Identifiers must \
     begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end \
     with a hyphen or contain two consecutive hyphens.";

/// One paginated report, the member of it that selects a single resource, and what the
/// service answers for the two together.
struct ExclusiveWithMarker {
    /// The operation, as an awsQuery `Action`.
    action: &'static str,
    /// The member that names ONE resource.
    selector: &'static str,
    /// The whole sentence the pair is refused with: fixed text, naming the two parameters in
    /// the operation's own prose and interpolating nothing from the request.
    sentence: &'static str,
    /// A value of the selector the account holds no such resource under.
    absent: &'static str,
    /// The awsQuery code that absent resource is reported with when the selector travels
    /// ALONE — the lookup the combination refusal comes ahead of.
    not_found_code: &'static str,
}

/// The reports whose selector and pagination token this service does not serve together.
const EXCLUSIVE_WITH_MARKER: &[ExclusiveWithMarker] = &[
    ExclusiveWithMarker {
        action: "DescribeCacheParameterGroups",
        selector: "CacheParameterGroupName",
        sentence: "CacheParameterGroupName and Marker cannot both be provided.",
        absent: "no-such-parameter-group",
        not_found_code: "CacheParameterGroupNotFound",
    },
    ExclusiveWithMarker {
        action: "DescribeUserGroups",
        selector: "UserGroupId",
        sentence: "UserGroup id can't be specified at the same time as Marker.",
        absent: "no-such-user-group",
        not_found_code: "UserGroupNotFound",
    },
];

/// The user group id the setup below stores, which is one the account HOLDS.
const HELD_USER_GROUP: &str = "marker-rule-group-one";

/// Create a `default`-named user and three user groups, so the account holds records of its
/// own for a one-record page — which is how this suite gets a token the SERVICE minted
/// rather than one it wrote down.
async fn stand_up_user_groups(emulator: &Emulator) {
    let created = emulator
        .call(
            "CreateUser",
            &params(&[
                ("UserId", "marker-rule-default"),
                ("UserName", "default"),
                ("Engine", "redis"),
                ("AccessString", "on ~* +@all"),
                ("NoPasswordRequired", "true"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateUser must answer 200, got {} {}",
        created.status, created.body
    );
    for id in [
        HELD_USER_GROUP,
        "marker-rule-group-two",
        "marker-rule-group-three",
    ] {
        let created = emulator
            .call(
                "CreateUserGroup",
                &params(&[
                    ("UserGroupId", id),
                    ("Engine", "redis"),
                    ("UserIds.member.1", "marker-rule-default"),
                ]),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "setup: CreateUserGroup {id} must answer 200, got {} {}",
            created.status, created.body
        );
    }
    settle_pending_changes(emulator);
}

/// A single-resource selector sent together with the pagination token is refused as the
/// incompatible pair it is — whatever the token holds, whatever travels beside it, and
/// whether or not the account holds the resource the selector names.
#[tokio::test]
async fn a_selector_and_a_marker_are_refused_as_an_incompatible_pair() {
    let emulator = Emulator::new();
    stand_up_user_groups(&emulator).await;

    // The resources the selectors name are ASKED for, not written down: the parameter group
    // comes from the service's own unfiltered report, and the user group is the one the
    // setup stored.
    let catalogued = emulator.call("DescribeCacheParameterGroups", &[]).await;
    assert_eq!(
        catalogued.status, 200,
        "setup: the unfiltered report must be served, got {} {}",
        catalogued.status, catalogued.body
    );
    let held_parameter_group = catalogued
        .text("CacheParameterGroupName")
        .expect("the service publishes at least one cache parameter group")
        .to_string();

    // A token the SERVICE minted, taken from a one-record page of the account's own user
    // groups — so one row below sends a token that decodes to a real start key.
    let paged = emulator
        .call("DescribeUserGroups", &params(&[("MaxRecords", "1")]))
        .await;
    assert_eq!(
        paged.status, 200,
        "setup: a one-record page must be served, got {} {}",
        paged.status, paged.body
    );
    let minted = paged
        .marker()
        .expect("a page smaller than the account's user groups carries a marker")
        .to_string();

    // The axis the token is varied along: what it holds. None of it changes the answer,
    // because the rule is about which parameters the request carries.
    let long_token = "7a".repeat(64);
    let tokens: [(&str, &str); 5] = [
        ("a token nothing minted", "page-marker"),
        ("a token this service itself minted", minted.as_str()),
        ("a token of one character", "a"),
        ("a token of 128 characters", long_token.as_str()),
        ("a token carrying punctuation", "not/a+token=="),
    ];
    // What else travels with the pair: nothing, a page size inside the window both reports
    // serve, and one outside every window — which is itself a refusable VALUE, so a row with
    // it shows the combination is answered first.
    let beside: [(&str, &[(&str, &str)]); 3] = [
        ("alone", &[]),
        ("beside a page size inside the window", &[("MaxRecords", "20")]),
        (
            "beside a page size outside every window",
            &[("MaxRecords", "999")],
        ),
    ];

    for (rule, held) in EXCLUSIVE_WITH_MARKER
        .iter()
        .zip([held_parameter_group.as_str(), HELD_USER_GROUP])
    {
        // Whether the account HOLDS the resource the selector names is the other axis: the
        // pair is refused either way, because the refusal comes before the lookup.
        for (names, selector_value) in [("a resource the account holds", held), (
            "a resource the account does not hold",
            rule.absent,
        )] {
            for (holds, token) in tokens {
                for (extra, pairs) in beside {
                    let case = format!(
                        "{} / {names} / {holds} / {extra}",
                        rule.action
                    );
                    let mut request = params(&[
                        (rule.selector, selector_value),
                        ("Marker", token),
                    ]);
                    request.extend(params(pairs));
                    let refused = emulator.call(rule.action, &request).await;
                    assert_refusal(
                        &case,
                        &refused,
                        400,
                        INVALID_PARAMETER_COMBINATION,
                        rule.sentence,
                    );
                }
            }
        }

        // The controls. The selector ALONE is served for a resource the account holds, and
        // reaches the lookup for one it does not — so the pair is refused on the
        // combination and not because either member is unserved.
        let selected = emulator
            .call(rule.action, &params(&[(rule.selector, held)]))
            .await;
        assert_eq!(
            selected.status, 200,
            "case {} / the selector alone: must be served, got {} {}",
            rule.action, selected.status, selected.body
        );
        let absent = emulator
            .call(rule.action, &params(&[(rule.selector, rule.absent)]))
            .await;
        assert_eq!(
            (absent.status, absent.error_code()),
            (404, rule.not_found_code),
            "case {} / the selector alone naming no resource: expected 404 {}, got {} {}",
            rule.action,
            rule.not_found_code,
            absent.status,
            absent.body
        );

        // The token ALONE is judged as a token: one this service minted resumes a page, and
        // one that names no position at all is the bad parameter VALUE it is. That is the
        // answer the combination rule displaced, so the two surfaces stay observable apart.
        let resumed = emulator
            .call(rule.action, &params(&[("Marker", minted.as_str())]))
            .await;
        assert_eq!(
            resumed.status, 200,
            "case {} / a minted token alone: must be served, got {} {}",
            rule.action, resumed.status, resumed.body
        );
        let unminted = emulator
            .call(rule.action, &params(&[("Marker", "page--marker")]))
            .await;
        assert_refusal(
            &format!("{} / a malformed token alone", rule.action),
            &unminted,
            400,
            INVALID_PARAMETER_VALUE,
            MALFORMED_MARKER,
        );

        // And a selector sent EMPTY supplies nothing — an awsQuery client filtering on
        // nothing sends no value — so there is no pair to refuse and the request is answered
        // on what it does carry: the token, judged as the token it is.
        let empty = emulator
            .call(
                rule.action,
                &params(&[(rule.selector, ""), ("Marker", "page--marker")]),
            )
            .await;
        assert_refusal(
            &format!("{} / an empty selector beside a malformed token", rule.action),
            &empty,
            400,
            INVALID_PARAMETER_VALUE,
            MALFORMED_MARKER,
        );
    }
}

/// The serverless cache the source snapshot of the cases below is taken of.
const SNAPSHOT_SOURCE_CACHE: &str = "source-name-rule-cache";

/// The snapshot the account HOLDS, whose name is one a snapshot could be stored under.
const HELD_SNAPSHOT: &str = "source-name-rule-snapshot";

/// The destination bucket the export rows name: no bucket of that name exists, so a row
/// answered with the NAME's sentence shows the name is judged before the destination.
const UNHELD_BUCKET: &str = "elasticache-source-name-rule";

/// How this service words a blank name for the snapshot a call reads: wholly fixed text,
/// naming the snapshot as the SOURCE of the call.
const BLANK_SOURCE: &str = "Source serverless snapshot name must not be blank.";

/// How it words one outside the identifier form: the same subject, then the grammar every
/// identifier of this service satisfies.
const MALFORMED_SOURCE: &str = "Source serverless snapshot name specified is not a valid \
     identifier. Identifiers must begin with a letter; must contain only ASCII letters, \
     digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens.";

/// And one past the ceiling the member documents ("must be between 1 and 255 characters").
const OVER_LONG_SOURCE: &str = "Source serverless snapshot name cannot be longer than 255 \
     characters.";

/// A name for the snapshot a call READS that no snapshot could have been stored under is
/// refused as the bad parameter value it is, at every operation that reads one, before the
/// name is used as a lookup key.
#[tokio::test]
async fn a_source_snapshot_name_is_judged_before_it_is_resolved() {
    let emulator = Emulator::new();
    let created = emulator
        .call(
            "CreateServerlessCache",
            &params(&[
                ("ServerlessCacheName", SNAPSHOT_SOURCE_CACHE),
                ("Engine", "redis"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateServerlessCache must answer 200, got {} {}",
        created.status, created.body
    );
    settle_pending_changes(&emulator);
    let snapshotted = emulator
        .call(
            "CreateServerlessCacheSnapshot",
            &params(&[
                ("ServerlessCacheSnapshotName", HELD_SNAPSHOT),
                ("ServerlessCacheName", SNAPSHOT_SOURCE_CACHE),
            ]),
        )
        .await;
    assert_eq!(
        snapshotted.status, 200,
        "setup: CreateServerlessCacheSnapshot must answer 200, got {} {}",
        snapshotted.status, snapshotted.body
    );
    settle_pending_changes(&emulator);

    // The axis: the way the name misses what a snapshot could have been stored under —
    // blank in each of the forms a request can send a blank, and outside the identifier
    // grammar in each of the ways a value misses it, including one character past the
    // documented ceiling.
    let over_long = format!("a{}", "b".repeat(255));
    let rows: [(&str, &str, &str); 14] = [
        ("empty", "", BLANK_SOURCE),
        ("one space", " ", BLANK_SOURCE),
        ("several spaces", "   ", BLANK_SOURCE),
        ("a tab and a space", "\t ", BLANK_SOURCE),
        ("starting with a digit", "1-snapshot", MALFORMED_SOURCE),
        ("starting with a hyphen", "-snapshot", MALFORMED_SOURCE),
        ("ending with a hyphen", "snapshot-", MALFORMED_SOURCE),
        ("two consecutive hyphens", "snap--shot", MALFORMED_SOURCE),
        ("an underscore", "snap_shot", MALFORMED_SOURCE),
        ("a space inside the name", "snap shot", MALFORMED_SOURCE),
        ("a dot", "snap.shot", MALFORMED_SOURCE),
        ("a character outside ASCII", "snapsh\u{f6}t", MALFORMED_SOURCE),
        ("leading space before a good name", " snapshot", MALFORMED_SOURCE),
        ("one character past the ceiling", over_long.as_str(), OVER_LONG_SOURCE),
    ];

    for (misses, name, sentence) in rows {
        // The export names the snapshot it reads `ServerlessCacheSnapshotName`, and a
        // destination no bucket answers to — so a row refused with the name's sentence shows
        // the name is judged ahead of everything the request says about where the data goes.
        let exported = emulator
            .call(
                "ExportServerlessCacheSnapshot",
                &params(&[
                    ("ServerlessCacheSnapshotName", name),
                    ("S3BucketName", UNHELD_BUCKET),
                ]),
            )
            .await;
        assert_refusal(
            &format!("ExportServerlessCacheSnapshot / {misses}"),
            &exported,
            400,
            INVALID_PARAMETER_VALUE,
            sentence,
        );

        // The copy names the same snapshot `SourceServerlessCacheSnapshotName` and states
        // the same two rules over it, with a target that is itself a name a copy could be
        // stored under.
        let copied = emulator
            .call(
                "CopyServerlessCacheSnapshot",
                &params(&[
                    ("SourceServerlessCacheSnapshotName", name),
                    ("TargetServerlessCacheSnapshotName", "source-name-rule-copy"),
                ]),
            )
            .await;
        assert_refusal(
            &format!("CopyServerlessCacheSnapshot / {misses}"),
            &copied,
            400,
            INVALID_PARAMETER_VALUE,
            sentence,
        );
    }

    // The controls. A name that COULD identify a snapshot reaches the lookup, and each
    // operation words the snapshot it did not find its own way — a name at the documented
    // ceiling among them, so the bound admits what it says it admits.
    let at_the_ceiling = format!("a{}", "b".repeat(254));
    for (case, name) in [
        ("a name the account holds no snapshot under", "no-such-snapshot"),
        ("the same name in upper case", "NO-SUCH-SNAPSHOT"),
        ("a single-character name", "q"),
        ("a name at the documented ceiling", at_the_ceiling.as_str()),
    ] {
        let exported = emulator
            .call(
                "ExportServerlessCacheSnapshot",
                &params(&[
                    ("ServerlessCacheSnapshotName", name),
                    ("S3BucketName", UNHELD_BUCKET),
                ]),
            )
            .await;
        assert_refusal(
            &format!("ExportServerlessCacheSnapshot / {case}"),
            &exported,
            404,
            "ServerlessCacheSnapshotNotFoundFault",
            "Serverless cache snapshot with specified name does not exists.",
        );
        let copied = emulator
            .call(
                "CopyServerlessCacheSnapshot",
                &params(&[
                    ("SourceServerlessCacheSnapshotName", name),
                    ("TargetServerlessCacheSnapshotName", "source-name-rule-copy"),
                ]),
            )
            .await;
        assert_refusal(
            &format!("CopyServerlessCacheSnapshot / {case}"),
            &copied,
            404,
            "ServerlessCacheSnapshotNotFoundFault",
            "Source serverless cache snapshot does not exist.",
        );
    }

    // And the snapshot the account DOES hold is copied, so a well-formed name is resolved
    // and served rather than merely not refused. The copy is read back through the
    // describe, so what is asserted is the persisted record.
    let copied = emulator
        .call(
            "CopyServerlessCacheSnapshot",
            &params(&[
                ("SourceServerlessCacheSnapshotName", HELD_SNAPSHOT),
                ("TargetServerlessCacheSnapshotName", "source-name-rule-copy"),
            ]),
        )
        .await;
    assert_eq!(
        copied.status, 200,
        "case the snapshot the account holds: the copy must be served, got {} {}",
        copied.status, copied.body
    );
    settle_pending_changes(&emulator);
    let described = emulator
        .call(
            "DescribeServerlessCacheSnapshots",
            &params(&[("ServerlessCacheSnapshotName", "source-name-rule-copy")]),
        )
        .await;
    assert_eq!(
        described.text("ServerlessCacheSnapshotName"),
        Some("source-name-rule-copy"),
        "case the snapshot the account holds: the copy must be stored, got {} {}",
        described.status,
        described.body
    );
}
