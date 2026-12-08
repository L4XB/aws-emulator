// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the member set `DescribeOrderableDBInstanceOptions` publishes on an
//! option of a CLUSTER engine — one whose DB instances are members of a DB cluster — and for
//! the one member of that set whose presence is the option's own CLASS.
//!
//! One Query front door serves three control planes (`src/service.rs`), and it answers this
//! report from its own record rather than from the model of the view a client addressed, so
//! every option it answers with carries the same member set:
//!
//! 1. an option of a cluster engine reports `SupportedEngineModes`, carrying the engine modes
//!    the engine-version report publishes for that option's OWN version — read from that
//!    report here, so the two cannot disagree about the modes a version is offered in — while
//!    an option of an engine whose DB instance owns its storage joins no cluster, is ordered
//!    in no mode and carries no such member at all;
//! 2. `AvailabilityZones` is reported for a class ordered as a HOST the service places in one
//!    zone, and for the serverless capacity class — capacity a cluster scales, which nothing
//!    is ordered per zone for — the member is absent; where it is reported it names the zones
//!    of the Region the request was signed for;
//! 3. everything else about the set is the same from row to row: two options of one engine
//!    that differ in class, storage type or version carry the same member names, so a client
//!    that branches on a capability reads a definite value on every row rather than absence
//!    on some of them.
//!
//! The rows span what the rules generalise over: three cluster engines (both the engines of
//! the sibling control planes this door serves and an Aurora edition of its own), an engine
//! whose instance owns its storage for the other side of rule 1, the serverless capacity
//! class beside family-and-size classes of three different families, the oldest and the
//! newest release each engine publishes, both storage types a cluster member is ordered with,
//! and two Regions whose published zone lists differ in length.
//!
//! The harness (`emulator`, `call`, `call_in`, `expect_ok` and the element readers, the member
//! scanner `member_names` among them) is the [`crate::db_instances`] suite's, and the option
//! reader and the zone rule are [`crate::orderable_db_instance_options`]'s, reused rather than
//! copied.

use std::collections::BTreeMap;

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call, call_in, emulator, expect_ok, member_names, subtrees, text, texts, REGION,
};
use crate::neptune_engine_catalog::scalars_of;
use crate::orderable_db_instance_options::{options, zones_of_an_option_in, SERVERLESS_CLASS};

/// The report under test.
const OPTIONS_ACTION: &str = "DescribeOrderableDBInstanceOptions";

/// The report the engine modes of a version are read from, so this suite states the rule
/// rather than a second copy of the catalogue.
const VERSIONS_ACTION: &str = "DescribeDBEngineVersions";

/// The cluster engines this suite spans: the graph and document engines of the sibling
/// control planes this one door serves, and an Aurora edition of its own.
const CLUSTER_ENGINES: [&str; 3] = ["neptune", "docdb", "aurora-postgresql"];

/// An engine whose DB INSTANCE owns its storage, for the other side of rule 1.
const STANDALONE_ENGINE: &str = "mysql";

/// The classes rule 2 is asserted over: the serverless capacity class, which is ordered in no
/// zone, and family-and-size classes of three different families, which are.
const CLASSES: [&str; 4] = [
    SERVERLESS_CLASS,
    "db.r5.large",
    "db.r6g.4xlarge",
    "db.t3.medium",
];

/// A second Region whose published zone list is a different length from [`REGION`]'s, so the
/// zone half of rule 2 is asserted over more than one answer.
const ANOTHER_REGION: &str = "us-east-1";

/// The engine modes the engine-version report publishes for each available version of
/// `engine`, keyed by `EngineVersion`.
///
/// The report is paged to exhaustion, so a version that fell outside one page cannot make an
/// option below look as if it were offered for a version the engine does not publish.
async fn engine_modes_of_each_version(
    router: &MultiServiceRouter,
    engine: &str,
) -> BTreeMap<String, Vec<String>> {
    let mut modes = BTreeMap::new();
    let mut marker: Option<String> = None;
    loop {
        // "Default: 100 Constraints: Minimum 20, maximum 100" is this report's own page bound,
        // so the widest page plus the `Marker` walk is what reads the whole list.
        let mut params: Vec<(&str, String)> = vec![
            ("Engine", engine.to_string()),
            ("MaxRecords", "100".to_string()),
        ];
        if let Some(from) = &marker {
            params.push(("Marker", from.clone()));
        }
        let body = expect_ok(
            &format!("the published versions of {engine}"),
            call(router, VERSIONS_ACTION, &params).await,
        );
        for entry in subtrees(&body, "DBEngineVersion") {
            // An upgrade target carries its own `SupportedEngineModes`, so the entry's own
            // members are read off the entry with its targets stripped.
            let scalars = scalars_of(&entry);
            let reported = subtrees(&scalars, "SupportedEngineModes");
            modes.insert(
                text(&scalars, "EngineVersion"),
                reported
                    .first()
                    .map(|list| texts(list, "member"))
                    .unwrap_or_default(),
            );
        }
        match crate::db_instances::optional_text(&body, "Marker") {
            Some(next) => marker = Some(next),
            None => break,
        }
        assert!(
            modes.len() < 10_000,
            "case {engine:?}: paging the engine-version report did not terminate"
        );
    }
    modes
}

/// Every option `engine` is offered in `class`, in the Region `region`.
async fn options_for(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    engine: &str,
    class: &str,
) -> Vec<crate::orderable_db_instance_options::OrderableOption> {
    let body = expect_ok(
        case,
        call_in(
            router,
            region,
            OPTIONS_ACTION,
            &[
                ("Engine", engine),
                ("DBInstanceClass", class),
                // "Default: 100 Constraints: Minimum 20, maximum 1000" — the widest page, so
                // one call carries every option of the class rather than a window onto them.
                ("MaxRecords", "1000"),
            ],
        )
        .await,
    );
    options(&body)
}

#[tokio::test]
async fn an_option_of_a_cluster_engine_reports_the_engine_modes_of_its_own_version() {
    let router = emulator();

    for engine in CLUSTER_ENGINES {
        let published = engine_modes_of_each_version(&router, engine).await;
        assert!(
            !published.is_empty(),
            "case {engine:?}: the engine-version report must publish a version to order"
        );
        for class in CLASSES {
            let case = format!("{engine} on {class}");
            let offered = options_for(&router, &case, REGION, engine, class).await;
            if offered.is_empty() {
                // A class this engine's own control plane publishes no option in is reported
                // for nothing, which the suites of those catalogues cover; rule 1 is about
                // the options that ARE offered.
                continue;
            }
            for option in &offered {
                let case = format!("{case} {} {}", option.engine_version, option.storage_type);
                let reported = subtrees(&option.xml, "SupportedEngineModes");
                assert_eq!(
                    reported.len(),
                    1,
                    "case {case:?}: an option of a cluster engine reports the engine modes it \
                     is ordered in, once, got {}",
                    option.xml
                );
                let expected = published.get(&option.engine_version).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: an option is offered for a version the engine-version \
                         report publishes, got {}",
                        option.xml
                    )
                });
                assert!(
                    !expected.is_empty(),
                    "case {case:?}: the engine-version report must publish a mode for the \
                     version an option is offered for, got {expected:?}"
                );
                assert_eq!(
                    &texts(&reported[0], "member"),
                    expected,
                    "case {case:?}: an option reports the engine modes its own version is \
                     offered in, got {}",
                    option.xml
                );
            }
        }
    }
}

#[tokio::test]
async fn an_option_of_an_engine_that_joins_no_cluster_reports_no_engine_mode() {
    let router = emulator();

    // The other side of rule 1, over every class this engine is offered on rather than one of
    // them: an engine whose DB instance owns its storage is ordered in no DB engine mode.
    let case = format!("{STANDALONE_ENGINE}, over every class it is offered on");
    let body = expect_ok(
        &case,
        call(
            &router,
            OPTIONS_ACTION,
            &[("Engine", STANDALONE_ENGINE), ("MaxRecords", "1000")],
        )
        .await,
    );
    let offered = options(&body);
    assert!(
        !offered.is_empty(),
        "case {case:?}: this service offers this engine, so it must report options"
    );
    for option in &offered {
        let case = format!("{case}: {}", option.db_instance_class);
        assert!(
            subtrees(&option.xml, "SupportedEngineModes").is_empty(),
            "case {case:?}: an engine whose DB instance owns its storage joins no cluster and \
             is ordered in no mode, so its options carry no such member, got {}",
            option.xml
        );
    }
}

#[tokio::test]
async fn an_options_zones_are_the_ones_its_class_is_ordered_in() {
    let router = emulator();

    for region in [REGION, ANOTHER_REGION] {
        for engine in CLUSTER_ENGINES {
            for class in CLASSES {
                let case = format!("{engine} on {class} in {region}");
                for option in options_for(&router, &case, region, engine, class).await {
                    let case = format!("{case} {}", option.storage_type);
                    let expected = zones_of_an_option_in(&option.db_instance_class, region);
                    let reported = subtrees(&option.xml, "AvailabilityZones");
                    assert_eq!(
                        reported.len(),
                        usize::from(!expected.is_empty()),
                        "case {case:?}: the zone list is reported for a class ordered as a \
                         host in a zone and absent for one ordered in none, got {}",
                        option.xml
                    );
                    if let Some(zones) = reported.first() {
                        assert_eq!(
                            texts(zones, "Name"),
                            expected,
                            "case {case:?}: an option names the zones the Region the request \
                             was signed for publishes, got {}",
                            option.xml
                        );
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn every_option_of_one_engine_carries_the_same_member_set() {
    let router = emulator();

    for engine in CLUSTER_ENGINES {
        // Every option of the engine, across every class, version and storage type it is
        // offered in: rule 3 is about the set being one set, so the rows are read together.
        let case = format!("the member set of {engine}");
        let body = expect_ok(
            &case,
            call(
                &router,
                OPTIONS_ACTION,
                &[("Engine", engine), ("MaxRecords", "1000")],
            )
            .await,
        );
        let offered = options(&body);
        assert!(
            offered.len() > 1,
            "case {case:?}: this engine is offered in more than one combination, got {}",
            offered.len()
        );

        // The set a row ordered as a host in a zone carries, taken from the first such row.
        let host = offered
            .iter()
            .find(|option| !option.db_instance_class.eq_ignore_ascii_case(SERVERLESS_CLASS))
            .map(|option| member_names(&option.xml))
            .unwrap_or_else(|| panic!("case {case:?}: this engine is offered on a host class"));
        assert!(
            host.contains(&"AvailabilityZones".to_string()),
            "case {case:?}: a host class names the zones it is placed in, got {host:?}"
        );
        for option in &offered {
            let case = format!(
                "{case}: {} {} {}",
                option.db_instance_class, option.engine_version, option.storage_type
            );
            // The one member whose presence is the class's (rule 2); every other member is on
            // every row of the engine, in the same order.
            let expected: Vec<String> = match option
                .db_instance_class
                .eq_ignore_ascii_case(SERVERLESS_CLASS)
            {
                true => host
                    .iter()
                    .filter(|member| *member != "AvailabilityZones")
                    .cloned()
                    .collect(),
                false => host.clone(),
            };
            assert_eq!(
                member_names(&option.xml),
                expected,
                "case {case:?}: every option of one engine carries the same member set, bar \
                 the zone list of a class ordered in no zone, got {}",
                option.xml
            );
        }
    }
}
