// SPDX-License-Identifier: CC0-1.0

//! WHICH Region's environments a call can see and name.
//!
//! The rule under test:
//!
//! > An Elastic Beanstalk environment belongs to the Region the call that created
//! > it was made in. Its name is unique only within that Region —
//! > `CreateEnvironment$EnvironmentName` is "a unique name for the environment"
//! > whose "name must be unique within a region in your account. If the specified
//! > name already exists in the region, Elastic Beanstalk returns an
//! > `InvalidParameterValue` error" — and neither that name nor its
//! > `EnvironmentId` names it to a call made in any OTHER Region: such a call
//! > finds no environment, and is refused exactly as one naming an environment
//! > that was never created is.
//!
//! What that leaves of the account's namespaces is the model's own division: an
//! environment name is a name within a Region, while an application name "must be
//! unique within your account" (`CreateApplication$ApplicationName`), so the
//! application a call in another Region names is the same application and only its
//! environments are elsewhere.
//!
//! The tables below differ along what the rule generalises over: WHICH operation
//! resolves the identifier (every environment-scoped read and action this service
//! serves), WHICH member carried it (`EnvironmentName` or the `EnvironmentId` the
//! launch minted), and WHICH Region the call was made in (two Regions other than
//! the launch's, one of them holding an environment of the same name).

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::harness::{wait_for_status_in_region, Answer, Emulator, SOLUTION_STACK, TEST_REGION};

/// The application every environment below is launched under — one name, since an
/// application name is a namespace of the whole account.
const APPLICATION: &str = "region-scope";

/// A Region other than [`TEST_REGION`], where the account holds no environment of
/// the launched name.
const ELSEWHERE: &str = "eu-central-1";

/// A third Region, so the rule is read at more than one "other Region" — and the
/// one where the SAME environment name is taken by an environment of its own, so a
/// call made there resolves that Region's record and never the first Region's.
const ALSO_ELSEWHERE: &str = "ap-southeast-2";

/// An operations role a request that needs one carries; the value is never
/// reached, because the environment lookup is refused first.
const OPERATIONS_ROLE: &str = "arn:aws:iam::123456789012:role/beanstalk-ops";

/// How a row names the environment, which is also the member a refusal reports.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum By {
    /// `EnvironmentName`, the name the launch took.
    Name,
    /// `EnvironmentId`, the id the launch minted.
    Id,
}

/// One row of the table: an operation and how it names the environment.
struct Row {
    case: &'static str,
    action: &'static str,
    by: By,
    /// The members the request carries beside the identifier, for an operation
    /// that needs more than the environment to be well formed.
    members: &'static [(&'static str, &'static str)],
}

/// Every environment-scoped operation, with the member that names the
/// environment: the whole class the rule holds over, rather than the one
/// operation it was found on.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the instance health report by name",
            action: "DescribeInstancesHealth",
            by: By::Name,
            members: &[("AttributeNames.member.1", "All")],
        },
        Row {
            case: "the instance health report by id",
            action: "DescribeInstancesHealth",
            by: By::Id,
            members: &[("AttributeNames.member.1", "HealthStatus")],
        },
        Row {
            case: "the environment health report by name",
            action: "DescribeEnvironmentHealth",
            by: By::Name,
            members: &[("AttributeNames.member.1", "All")],
        },
        Row {
            case: "the environment health report by id",
            action: "DescribeEnvironmentHealth",
            by: By::Id,
            members: &[("AttributeNames.member.1", "Status")],
        },
        Row {
            case: "the resource report by name",
            action: "DescribeEnvironmentResources",
            by: By::Name,
            members: &[],
        },
        Row {
            case: "the managed actions report by id",
            action: "DescribeEnvironmentManagedActions",
            by: By::Id,
            members: &[],
        },
        Row {
            case: "the managed action history by name",
            action: "DescribeEnvironmentManagedActionHistory",
            by: By::Name,
            members: &[],
        },
        Row {
            case: "an application server restart by name",
            action: "RestartAppServer",
            by: By::Name,
            members: &[],
        },
        Row {
            case: "a rebuild by id",
            action: "RebuildEnvironment",
            by: By::Id,
            members: &[],
        },
        Row {
            case: "an update cancellation by name",
            action: "AbortEnvironmentUpdate",
            by: By::Name,
            members: &[],
        },
        Row {
            case: "an information request by name",
            action: "RequestEnvironmentInfo",
            by: By::Name,
            members: &[("InfoType", "tail")],
        },
        Row {
            case: "an information retrieval by id",
            action: "RetrieveEnvironmentInfo",
            by: By::Id,
            members: &[("InfoType", "tail")],
        },
        Row {
            case: "a managed action application by name",
            action: "ApplyEnvironmentManagedAction",
            by: By::Name,
            members: &[("ActionId", "action-1")],
        },
        Row {
            case: "an operations role association by name",
            action: "AssociateEnvironmentOperationsRole",
            by: By::Name,
            members: &[("OperationsRole", OPERATIONS_ROLE)],
        },
        Row {
            case: "an operations role disassociation by name",
            action: "DisassociateEnvironmentOperationsRole",
            by: By::Name,
            members: &[],
        },
        Row {
            case: "the deployed configuration report by name",
            action: "DescribeConfigurationSettings",
            by: By::Name,
            members: &[("ApplicationName", APPLICATION)],
        },
        Row {
            case: "a draft configuration delete by name",
            action: "DeleteEnvironmentConfiguration",
            by: By::Name,
            members: &[("ApplicationName", APPLICATION)],
        },
        Row {
            case: "an update by id",
            action: "UpdateEnvironment",
            by: By::Id,
            members: &[],
        },
        Row {
            case: "a termination by name",
            action: "TerminateEnvironment",
            by: By::Name,
            members: &[],
        },
    ]
}

/// The template every environment lookup of this service words a missing
/// environment with, written out here rather than imported from the service so a
/// change to the wording fails this suite instead of moving with it.
fn no_environment_found(member: &str, value: &str) -> String {
    format!("No Environment found for {member} = '{value}'.")
}

/// The template the calls that act on an environment's own LIFECYCLE word it with
/// instead: the account-scoped one, which names the KIND of identifier the request
/// used and the account the lookup was made in.
fn lifecycle_environment_not_found(member: &str, value: &str) -> String {
    let kind = member.strip_prefix("Environment").unwrap_or(member);
    format!(
        "Environment not found with {kind}: {value} in account '{}'",
        crate::lifecycle::account()
    )
}

/// The operations whose refusal is that account-scoped one: the two that act on an
/// environment's own lifecycle.
const LIFECYCLE_ACTIONS: [&str; 2] = ["UpdateEnvironment", "TerminateEnvironment"];

/// The request `row` makes about the environment `name`/`environment_id`.
fn params<'r>(row: &Row, name: &'r str, environment_id: &'r str) -> Vec<(&'r str, &'r str)> {
    let mut params: Vec<(&str, &str)> = match row.by {
        By::Name => vec![("EnvironmentName", name)],
        By::Id => vec![("EnvironmentId", environment_id)],
    };
    params.extend(row.members.iter().copied());
    params
}

/// The refusal `row` must answer for an environment of another Region.
fn expected_message(row: &Row, name: &str, environment_id: &str) -> String {
    let (member, value) = match row.by {
        By::Name => ("EnvironmentName", name),
        By::Id => ("EnvironmentId", environment_id),
    };
    if LIFECYCLE_ACTIONS.contains(&row.action) {
        return lifecycle_environment_not_found(member, value);
    }
    no_environment_found(member, value)
}

/// Launch `name` in `region` and wait until it is `Ready`, answering its
/// `EnvironmentId`.
async fn launched(emulator: &Emulator, case: &str, region: &str, name: &str) -> String {
    let created = emulator
        .call_in_region(
            region,
            "CreateEnvironment",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", name),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment in {region}, got {} and body {}",
        created.status, created.body
    );
    let environment_id = created.expect("EnvironmentId", case).to_string();
    wait_for_status_in_region(emulator, region, case, name, eb::state::STATUS_READY).await;
    environment_id
}

/// The application every launch below belongs to.
async fn application(emulator: &Emulator, case: &str) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
}

/// The status the environment `name` reports in `region`, or the empty string
/// when that Region reports no such environment.
async fn status_in(emulator: &Emulator, region: &str, name: &str) -> String {
    let described = emulator
        .call_in_region(
            region,
            "DescribeEnvironments",
            &[("EnvironmentNames.member.1", name)],
        )
        .await;
    described
        .values_at("Environments/member/Status")
        .first()
        .map(|status| (*status).to_string())
        .unwrap_or_default()
}

/// RULE: no call made in another Region names the environment — whichever
/// operation it is and whichever member carried the identifier.
#[tokio::test]
async fn an_environment_is_named_by_no_call_made_in_another_region() {
    let emulator = Emulator::new();
    application(&emulator, "elsewhere").await;
    let name = "scoped-env";
    let environment_id = launched(&emulator, "the launch", TEST_REGION, name).await;
    // The third Region holds an environment of the SAME name, so a call made
    // there has a record of its own to resolve and must still not reach the
    // first Region's.
    let elsewhere_id = launched(&emulator, "the same name elsewhere", ALSO_ELSEWHERE, name).await;
    assert_ne!(
        environment_id, elsewhere_id,
        "two Regions each holding an environment of the name {name:?} are two records, got one id \
         {environment_id:?}"
    );

    for row in rows() {
        // Where the identifier is the NAME, the third Region holds an
        // environment of its own under it, so a call made there resolves THAT
        // record (which `the_same_environment_name_is_held_once_per_region`
        // pins) rather than this one; the Region where the name is free is
        // where the absence is read. An id names its environment nowhere else,
        // whichever Region holds what.
        let elsewhere: &[&str] = match row.by {
            By::Name => &[ELSEWHERE],
            By::Id => &[ELSEWHERE, ALSO_ELSEWHERE],
        };
        for region in elsewhere {
            let region = *region;
            let sent = params(&row, name, &environment_id);
            let refused = emulator.call_in_region(region, row.action, &sent).await;
            assert_eq!(
                refused.status,
                400,
                "case {:?} in {region}: expected 400, got {} and body {}",
                row.case,
                refused.status,
                refused.body
            );
            assert_eq!(
                refused.error_code(),
                "InvalidParameterValue",
                "case {:?} in {region}: expected InvalidParameterValue, got {:?} in body {}",
                row.case,
                refused.error_code(),
                refused.body
            );
            assert_eq!(
                refused.error_message(),
                expected_message(&row, name, &environment_id),
                "case {:?} in {region}: unexpected refusal message, got {:?}",
                row.case,
                refused.error_message()
            );
        }
    }

    // Nothing the table asked for reached either environment: both still stand
    // where their launches left them.
    for (case, region) in [("the launch", TEST_REGION), ("the same name elsewhere", ALSO_ELSEWHERE)] {
        assert_eq!(
            status_in(&emulator, region, name).await,
            eb::state::STATUS_READY,
            "case {case:?}: the environment in {region} must be untouched by calls made elsewhere"
        );
    }
}

/// RULE: the same environment name is free in another Region, and each Region
/// reports its own record.
#[tokio::test]
async fn the_same_environment_name_is_held_once_per_region() {
    let emulator = Emulator::new();
    application(&emulator, "per region").await;
    let name = "twice-named";
    let here = launched(&emulator, "here", TEST_REGION, name).await;

    // The second launch of the same name in the SAME Region is refused: that is
    // the namespace the name belongs to.
    let again = emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", name),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
            ],
        )
        .await;
    assert_eq!(
        again.status, 400,
        "a second launch of {name:?} in its own Region must be refused, got {} and body {}",
        again.status, again.body
    );
    assert_eq!(
        again.error_message(),
        format!("Environment {name} already exists."),
        "unexpected refusal of the second launch in the same Region, got {:?}",
        again.error_message()
    );

    // In every other Region the name is free, and each launch is a record of its
    // own.
    let mut ids = vec![here.clone()];
    for region in [ELSEWHERE, ALSO_ELSEWHERE] {
        let there = launched(&emulator, region, region, name).await;
        assert!(
            !ids.contains(&there),
            "case {region:?}: each Region's environment of the name {name:?} is its own record, \
             got {there:?} again"
        );
        ids.push(there);
    }

    // Each Region reports exactly its own environment of that name, and the read
    // of each one answers for the record that Region holds.
    for (region, expected) in [
        (TEST_REGION, &ids[0]),
        (ELSEWHERE, &ids[1]),
        (ALSO_ELSEWHERE, &ids[2]),
    ] {
        let described = emulator
            .call_in_region(
                region,
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", name)],
            )
            .await;
        assert_eq!(
            described.values_at("Environments/member/EnvironmentId"),
            vec![expected.as_str()],
            "case {region:?}: that Region must report its own environment of the name {name:?}, \
             got body {}",
            described.body
        );
        let health = emulator
            .call_in_region(
                region,
                "DescribeInstancesHealth",
                &[("EnvironmentName", name), ("AttributeNames.member.1", "All")],
            )
            .await;
        assert_eq!(
            health.status, 200,
            "case {region:?}: the health of that Region's own environment must be served, got {} \
             and body {}",
            health.status, health.body
        );
    }
}

/// RULE: the same calls the table refuses elsewhere are SERVED in the Region the
/// environment belongs to — the refusals above are about the Region, not about
/// the request.
#[tokio::test]
async fn every_environment_read_is_served_in_its_own_region() {
    let emulator = Emulator::new();
    application(&emulator, "own region").await;
    let name = "own-region-env";
    let environment_id = launched(&emulator, "the launch", TEST_REGION, name).await;

    // The reads of the table, which leave the environment where it is; the rows
    // that ACT on it have their own suites for what the action does.
    let reads = [
        "DescribeInstancesHealth",
        "DescribeEnvironmentHealth",
        "DescribeEnvironmentResources",
        "DescribeEnvironmentManagedActions",
        "DescribeEnvironmentManagedActionHistory",
        "DescribeConfigurationSettings",
    ];
    for row in rows().into_iter().filter(|row| reads.contains(&row.action)) {
        let sent = params(&row, name, &environment_id);
        let answered: Answer = emulator.call_in_region(TEST_REGION, row.action, &sent).await;
        assert_eq!(
            answered.status,
            200,
            "case {:?}: the call must be served in the environment's own Region, got {} and body \
             {}",
            row.case,
            answered.status,
            answered.body
        );
    }
}
