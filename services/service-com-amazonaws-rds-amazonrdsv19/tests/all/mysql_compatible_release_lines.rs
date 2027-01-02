// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the MySQL release LINES the MySQL-compatible engines of this front
//! door are offered in, and for what a create naming one of their builds is provisioned on.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST carrying the SigV4 credential scope the
//! router keys on. The assertions read the XML the emulator answered with, so a handler that
//! computed nothing could not pass them.
//!
//! The rules under test:
//!
//! * the engine-version report and the create path answer from ONE published list — every
//!   version the report offers for an engine is a version a create of that engine may name and
//!   is provisioned on, and a version it offers none of names nothing to provision, so that
//!   create is refused `InvalidParameterCombination` with
//!   `Cannot find version <version> for <engine>` and stores nothing;
//! * a request that names only a published major version is provisioned on that line's own
//!   DEFAULT build, the build the report answers `DefaultOnly` with for the line;
//! * every published build names its own line: its `MajorEngineVersion` is the line and its
//!   `DBParameterGroupFamily` is the engine's family of that line, and the major-version
//!   report carries the line with the support windows its engine is offered.
//!
//! The tables span what those rules generalise over: both MySQL-compatible engines this front
//! door serves a MySQL release line for — the instance engine and the cluster engine, whose
//! creates are different operations — each MySQL line those engines publish (not only the one
//! an issue cited), every build the cluster engine offers of each of its lines, the bare
//! major-version form beside the exact-build form, and three forms of a version no line
//! publishes.

use std::collections::BTreeMap;

use smithy_server_runtime::MultiServiceRouter;

use crate::db_clusters::the_cluster;
use crate::db_engine_versions::all_versions_of;
use crate::db_instances::{call, emulator, expect_error, expect_ok, subtrees, text, the_instance};

/// The MySQL-compatible engines whose versions name a MySQL release line, and whose creates
/// resolve a version against the one engine-version catalogue: the INSTANCE engine (RDS for
/// MySQL, created by `CreateDBInstance`) and the CLUSTER engine (Aurora MySQL, created by
/// `CreateDBCluster`). Amazon RDS for MariaDB speaks the same parameter vocabulary but numbers
/// its own releases against no MySQL line, so it names none of the lines below.
const INSTANCE_ENGINE: &str = "mysql";
const CLUSTER_ENGINE: &str = "aurora-mysql";

/// The MySQL long-term-support lines each of those engines is offered in: the community 8.0
/// line and the 8.4 LTS line that follows it. Both engines publish a family of each — the
/// report's own answer is what every assertion below is made against, and each row is checked
/// to be published rather than assumed.
///
/// SOURCE: the engine-version report of this front door itself
/// (`DescribeDBEngineVersions(Engine=…)`, whose `MajorEngineVersion` is "the part of the
/// version an upgrade within it is a minor upgrade of"), read back per engine by
/// [`offered_builds`]. The two lines are named here so the rule is asserted on the line an
/// issue cited AND on the line before it, for the engine it cited and for the engine it did
/// not.
const LTS_LINES: [(&str, &str); 4] = [
    (INSTANCE_ENGINE, "8.0"),
    (INSTANCE_ENGINE, "8.4"),
    (CLUSTER_ENGINE, "8.0"),
    (CLUSTER_ENGINE, "8.4"),
];

/// The status the report carries for a version a create may name.
const OFFERED: &str = "available";

/// The status a cluster and an instance report while their create is still owed.
const CREATING: &str = "creating";

/// The two `LifecycleSupportName` values the major-version report publishes, both of which an
/// engine offered Amazon RDS Extended Support carries.
const STANDARD_SUPPORT: &str = "open-source-rds-standard-support";
const EXTENDED_SUPPORT: &str = "open-source-rds-extended-support";

/// The lines above AWS publishes no support CALENDAR for, as `(Engine, MajorEngineVersion)`:
/// the major version is published and the engine's release calendar states no support dates
/// for it, so the report carries the line with an EMPTY `SupportedEngineLifecycles`. The
/// Aurora MySQL release calendar publishes none for the family of the MySQL 8.4 LTS line.
const NO_PUBLISHED_CALENDAR: [(&str, &str); 1] = [(CLUSTER_ENGINE, "8.4")];

/// The DB instance class an instance create below asks for.
const INSTANCE_CLASS: &str = "db.t4g.micro";

/// The master credentials every create below carries.
const MASTER_USERNAME: &str = "emuadmin";
const MASTER_PASSWORD: &str = "a-strong-password";

/// The builds `engine` is OFFERED in, grouped by the line each names, in reported order.
async fn offered_builds(
    router: &MultiServiceRouter,
    engine: &str,
) -> BTreeMap<String, Vec<String>> {
    let mut lines: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for version in all_versions_of(router, engine).await {
        if version.status != OFFERED {
            continue;
        }
        lines
            .entry(version.major_engine_version.clone())
            .or_default()
            .push(version.engine_version.clone());
    }
    lines
}

/// The parameter-group family the report carries for each build of `engine`, keyed by build.
async fn offered_families(router: &MultiServiceRouter, engine: &str) -> BTreeMap<String, String> {
    all_versions_of(router, engine)
        .await
        .into_iter()
        .filter(|version| version.status == OFFERED)
        .map(|version| (version.engine_version, version.parameter_group_family))
        .collect()
}

/// The build the report itself names as the DEFAULT of the `line` of `engine`: `DefaultOnly`
/// reports "only the default version of the specified engine or the engine and major version
/// combination", so narrowing it to one line names that line's own default build.
async fn line_default_build(router: &MultiServiceRouter, case: &str, engine: &str, line: &str) -> String {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeDBEngineVersions",
            &[
                ("Engine", engine.to_string()),
                ("EngineVersion", line.to_string()),
                ("DefaultOnly", "true".to_string()),
            ],
        )
        .await,
    );
    let reported = subtrees(&body, "DBEngineVersion");
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: DefaultOnly narrowed to one line reports that line's one default \
         build, got {body}"
    );
    text(&reported[0], "EngineVersion")
}

/// `CreateDBCluster` for `identifier` on `version`, with the members an Aurora create carries.
async fn create_cluster(
    router: &MultiServiceRouter,
    identifier: &str,
    version: &str,
) -> (u16, String) {
    call(
        router,
        "CreateDBCluster",
        &[
            ("DBClusterIdentifier", identifier.to_string()),
            ("Engine", CLUSTER_ENGINE.to_string()),
            ("EngineVersion", version.to_string()),
            ("MasterUsername", MASTER_USERNAME.to_string()),
            ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ],
    )
    .await
}

/// `CreateDBInstance` for `identifier` on `version` of the instance engine.
async fn create_instance(
    router: &MultiServiceRouter,
    identifier: &str,
    version: &str,
) -> (u16, String) {
    call(
        router,
        "CreateDBInstance",
        &[
            ("DBInstanceIdentifier", identifier.to_string()),
            ("Engine", INSTANCE_ENGINE.to_string()),
            ("DBInstanceClass", INSTANCE_CLASS.to_string()),
            ("EngineVersion", version.to_string()),
            ("MasterUsername", MASTER_USERNAME.to_string()),
            ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ],
    )
    .await
}

/// `DescribeDBClusters` narrowed to one identifier.
async fn describe_cluster(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", identifier.to_string())],
    )
    .await
}

/// `DescribeDBInstances` narrowed to one identifier.
async fn describe_instance(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBInstances",
        &[("DBInstanceIdentifier", identifier.to_string())],
    )
    .await
}

/// A create of `engine` at `version`, as the engine's own create operation: the cluster engine
/// is created as a DB cluster and the instance engine as a DB instance.
async fn create_on(
    router: &MultiServiceRouter,
    engine: &str,
    identifier: &str,
    version: &str,
) -> (u16, String) {
    match engine == CLUSTER_ENGINE {
        true => create_cluster(router, identifier, version).await,
        false => create_instance(router, identifier, version).await,
    }
}

/// An identifier for `case_index`, in the form both create operations accept: letters, digits
/// and hyphens, so a version string's dots and underscores never reach it.
fn identifier(prefix: &str, case_index: usize) -> String {
    format!("emu-mysqlline-{prefix}-{case_index}")
}

#[tokio::test]
async fn each_mysql_compatible_engine_publishes_its_lts_lines_with_their_own_families() {
    let router = emulator();

    for (engine, line) in LTS_LINES {
        let case = format!("{engine} {line}");
        let lines = offered_builds(&router, engine).await;
        let builds = lines.get(line).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the engine must offer the line at all, got the lines {:?}",
                lines.keys().collect::<Vec<_>>()
            )
        });
        assert!(
            !builds.is_empty(),
            "case {case:?}: a published line must offer at least one build a create may name"
        );

        let families = offered_families(&router, engine).await;
        for build in builds {
            // Every build names its own line: the line is the leading components of the build
            // and the rest of the build follows it after a dot.
            assert!(
                build
                    .strip_prefix(line)
                    .is_some_and(|rest| rest.starts_with('.')),
                "case {case:?}: the build {build:?} must be a release OF the line"
            );
            let family = families.get(build).map(String::as_str).unwrap_or_default();
            assert_eq!(
                family,
                format!("{engine}{line}"),
                "case {case:?}: the build {build:?} must carry the engine's parameter group \
                 family of this line, got {family:?}"
            );
        }
    }
}

#[tokio::test]
async fn each_published_line_is_reported_as_a_major_engine_version_with_its_support_windows() {
    let router = emulator();

    for (engine, line) in LTS_LINES {
        let case = format!("{engine} {line}");
        let body = expect_ok(
            &case,
            call(
                &router,
                "DescribeDBMajorEngineVersions",
                &[
                    ("Engine", engine.to_string()),
                    ("MajorEngineVersion", line.to_string()),
                ],
            )
            .await,
        );
        let reported = subtrees(&body, "DBMajorEngineVersion");
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: the published line must be reported once as a major engine \
             version, got {body}"
        );
        let names: Vec<String> = subtrees(&reported[0], "SupportedEngineLifecycle")
            .iter()
            .map(|window| text(window, "LifecycleSupportName"))
            .collect();
        // A line whose support calendar AWS has not published yet carries the member EMPTY
        // rather than windows nothing publishes ([`NO_PUBLISHED_CALENDAR`]).
        let expected: Vec<String> = if NO_PUBLISHED_CALENDAR.contains(&(engine, line)) {
            Vec::new()
        } else {
            vec![STANDARD_SUPPORT.to_string(), EXTENDED_SUPPORT.to_string()]
        };
        assert_eq!(
            names, expected,
            "case {case:?}: an engine offered Amazon RDS Extended Support reports both \
             windows for every line whose support calendar is published, got {:?}",
            reported[0]
        );
    }
}

#[tokio::test]
async fn every_offered_build_of_the_cluster_engine_is_created_and_read_back_on_that_build() {
    let router = emulator();

    let lines = offered_builds(&router, CLUSTER_ENGINE).await;
    assert!(
        lines.len() >= 2,
        "case {CLUSTER_ENGINE:?}: the engine must offer several lines, got {lines:?}"
    );

    let mut created: Vec<(String, String, String)> = Vec::new();
    for (index, (line, builds)) in lines.iter().enumerate() {
        for (build_index, build) in builds.iter().enumerate() {
            let case = format!("{CLUSTER_ENGINE} {line} created on {build}");
            let identifier = identifier(&format!("c{index}"), build_index);
            let body = expect_ok(&case, create_cluster(&router, &identifier, build).await);
            assert_eq!(
                text(&body, "EngineVersion"),
                *build,
                "case {case:?}: the cluster must be provisioned on the build the request \
                 named, got {body}"
            );
            assert_eq!(
                text(&body, "Status"),
                CREATING,
                "case {case:?}: a create that has not settled yet reports the transient \
                 status, got {body}"
            );
            created.push((case, identifier, build.clone()));
        }
    }
    assert!(
        created.len() >= 4,
        "case {CLUSTER_ENGINE:?}: the engine must offer several builds to create on, got {}",
        created.len()
    );

    for (case, identifier, build) in created {
        let body = expect_ok(&case, describe_cluster(&router, &identifier).await);
        let cluster = the_cluster(&case, &body);
        assert_eq!(
            text(&cluster, "EngineVersion"),
            build,
            "case {case:?}: the stored cluster must report the build it was created on, got \
             {cluster}"
        );
    }
}

#[tokio::test]
async fn the_newest_offered_build_of_each_instance_engine_line_is_created_on_that_build() {
    let router = emulator();

    let lines = offered_builds(&router, INSTANCE_ENGINE).await;
    assert!(
        lines.len() >= 2,
        "case {INSTANCE_ENGINE:?}: the engine must offer several lines, got {lines:?}"
    );

    for (index, (line, builds)) in lines.iter().enumerate() {
        let build = builds
            .last()
            .unwrap_or_else(|| panic!("case {INSTANCE_ENGINE} {line}: the line offers builds"));
        let case = format!("{INSTANCE_ENGINE} {line} created on {build}");
        let identifier = identifier("i", index);
        let body = expect_ok(&case, create_instance(&router, &identifier, build).await);
        assert_eq!(
            text(&body, "EngineVersion"),
            *build,
            "case {case:?}: the instance must be provisioned on the build the request named, \
             got {body}"
        );
        let read_back = expect_ok(&case, describe_instance(&router, &identifier).await);
        let instance = the_instance(&case, &read_back);
        assert_eq!(
            text(&instance, "EngineVersion"),
            *build,
            "case {case:?}: the stored instance must report the build it was created on, got \
             {instance}"
        );
    }
}

#[tokio::test]
async fn a_create_naming_only_a_published_line_is_provisioned_on_that_lines_default_build() {
    let router = emulator();

    for (index, &(engine, line)) in LTS_LINES.iter().enumerate() {
        let case = format!("{engine} {line} named as a bare major version");
        let default_build = line_default_build(&router, &case, engine, line).await;
        let identifier = identifier("d", index);
        let body = expect_ok(&case, create_on(&router, engine, &identifier, line).await);
        assert_eq!(
            text(&body, "EngineVersion"),
            default_build,
            "case {case:?}: a request naming only the line must be provisioned on that \
             line's default build {default_build:?}, got {body}"
        );
    }
}

#[tokio::test]
async fn a_version_no_published_line_carries_is_refused_and_stores_nothing() {
    let router = emulator();

    // (case, engine, the version the create names) — a build of a line the engine publishes
    // whose own release number it does not, a build of a line no engine of this product
    // publishes, and a bare major version that names no line.
    let rows: [(&str, &str, &str); 4] = [
        (
            "an Aurora release the published 8.4 line does not carry",
            CLUSTER_ENGINE,
            "8.4.mysql_aurora.4.0.0",
        ),
        (
            "a line the cluster engine does not publish",
            CLUSTER_ENGINE,
            "9.1.mysql_aurora.9.1.0",
        ),
        (
            "a bare major version that names no published line",
            CLUSTER_ENGINE,
            "8.5",
        ),
        (
            "a community build the instance engine's 8.4 line does not carry",
            INSTANCE_ENGINE,
            "8.4.999",
        ),
    ];

    for (index, &(case, engine, version)) in rows.iter().enumerate() {
        // The row is only a refusal case while the report offers no such version: read that
        // from the report itself, so a line the catalogue later publishes cannot leave this
        // asserting the opposite of the rule.
        let offered = offered_builds(&router, engine).await;
        assert!(
            !offered.iter().any(|(line, builds)| {
                line == version || builds.iter().any(|build| build == version)
            }),
            "case {case:?}: the engine must offer no such version for this to be a refusal \
             case, got {offered:?}"
        );

        let identifier = identifier("r", index);
        let refused = expect_error(
            case,
            create_on(&router, engine, &identifier, version).await,
            400,
            "InvalidParameterCombination",
        );
        assert_eq!(
            text(&refused, "Message"),
            format!("Cannot find version {version} for {engine}"),
            "case {case:?}: expected the sentence naming the version and the engine, got \
             {refused}"
        );

        // And the refusal stored nothing: the identifier names no resource, which is what the
        // modelled read error of each resource reports.
        let (expected_status, expected_code, read) = match engine == CLUSTER_ENGINE {
            true => (
                404,
                "DBClusterNotFoundFault",
                describe_cluster(&router, &identifier).await,
            ),
            false => (
                404,
                "DBInstanceNotFound",
                describe_instance(&router, &identifier).await,
            ),
        };
        expect_error(case, read, expected_status, expected_code);
    }
}
