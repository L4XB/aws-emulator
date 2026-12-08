// SPDX-License-Identifier: CC0-1.0

//! `CreateDataMigration`, and `DescribeDataMigrations` — the reader a created data migration
//! is read back through.
//!
//! The rules under test:
//!
//! 1. A create persists ONE data migration built from the request and answers with it: the
//!    minted `data-migration` ARN, the instant it was created, the migration project the
//!    request named — resolved to the project the account HOLDS, whichever of its two
//!    handles ("the name or ARN") the request used — the migration type and the service
//!    access role it carries, the settings document the request filled, and every other
//!    member only where the request carried one, since the `DataMigration` shape publishes a
//!    default for none of them. The create runs nothing, so the migration carries no
//!    statistics, no start or end instant, and the status a migration nothing is running
//!    reports.
//! 2. Every later reading reports that same record: a describe answers exactly what the
//!    create answered, narrowed by filter name, paged by `MaxRecords` and `Marker`, and with
//!    the settings left out when the reading asks for that.
//! 3. A request DMS cannot accept persists nothing: a `MigrationProjectIdentifier` that
//!    names no project the account holds, a name outside the identifier grammar, and a name
//!    another migration already holds are each refused, and the migrations the account holds
//!    are unchanged afterwards. A create past the store's own ceiling is refused with the
//!    quota the operation models.
//!
//! The rows span what the rules generalise over: which handle the request names the project
//! by (name, ARN), every migration type the model publishes, which optional members the
//! request carries (none of them, one at a time, all at once), how many source and target
//! data settings it carries (none, one, two), whether the migration is named at all, and how
//! many migrations the account holds (fewer and more than one page).

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::{
    DATA_MIGRATION_NAME_MAX_LEN, DATA_MIGRATION_STOPPED, MAX_DATA_MIGRATIONS, MAX_RECORDS_MAX,
    MAX_RECORDS_MIN,
};

use crate::migration_task_slice::{error_code, text, Emulator, ACCOUNT, REGION};

/// Every member the model declares on the `DataMigration` shape.
///
/// The catalog's source is the shape itself:
/// `smithy_query(query="shape",shape="DataMigration",model_path="services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json")`.
/// It declares no tag list, so a migration reports none.
const MIGRATION_MEMBERS: &[&str] = &[
    "DataMigrationName",
    "DataMigrationArn",
    "DataMigrationCreateTime",
    "DataMigrationStartTime",
    "DataMigrationEndTime",
    "ServiceAccessRoleArn",
    "MigrationProjectArn",
    "DataMigrationType",
    "DataMigrationSettings",
    "SourceDataSettings",
    "TargetDataSettings",
    "DataMigrationStatistics",
    "DataMigrationStatus",
    "PublicIpAddresses",
    "DataMigrationCidrBlocks",
    "LastFailureMessage",
    "StopReason",
];

/// The members every created migration reports, whatever else the request carried: its ARN,
/// the instant it was created, the project it migrates, the role it acts as, the type it
/// runs as, the settings document and the status it is in.
const ALWAYS_REPORTED: &[&str] = &[
    "DataMigrationArn",
    "DataMigrationCreateTime",
    "ServiceAccessRoleArn",
    "MigrationProjectArn",
    "DataMigrationType",
    "DataMigrationSettings",
    "DataMigrationStatus",
];

/// The members a migration nothing has run reports NONE of: the accounting and the instants
/// of a run, the addresses a running migration occupies, and the two sentences a failed or
/// stopped one carries.
const ONLY_AFTER_A_RUN: &[&str] = &[
    "DataMigrationStartTime",
    "DataMigrationEndTime",
    "DataMigrationStatistics",
    "PublicIpAddresses",
    "DataMigrationCidrBlocks",
    "LastFailureMessage",
    "StopReason",
];

/// Every value the `MigrationTypeValue` enum publishes, which is the catalog
/// `DataMigrationType` is one of.
///
/// The catalog's source is the model:
/// `smithy_query(query="shape",shape="MigrationTypeValue",model_path="services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json")`.
const MIGRATION_TYPES: &[&str] = &["full-load", "cdc", "full-load-and-cdc"];

/// The error code the framework answers a request that breaks a rule the model does not
/// express with.
const VALIDATION: &str = "ValidationException";

/// The error code DMS answers a parameter whose value it does not accept with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error this operation models for a resource the request names that the account does
/// not hold.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundFault";

/// The member names of the JSON object `value`, or an empty set when it is not one.
fn member_names(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .map(|object| object.keys().cloned().collect())
        .unwrap_or_default()
}

/// The migrations a describe reported, in the order it reported them.
fn migrations(response: &Value) -> Vec<Value> {
    response
        .pointer("/DataMigrations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// How many migrations the account holds, read through the describe.
async fn held(emulator: &Emulator, case: &str) -> usize {
    migrations(&emulator.ok(case, "DescribeDataMigrations", &json!({})).await).len()
}

/// Create a data migration, asserting a 200, and answer the migration the create reports.
async fn create(emulator: &Emulator, case: &str, body: &Value) -> Value {
    emulator
        .ok(case, "CreateDataMigration", body)
        .await
        .pointer("/DataMigration")
        .cloned()
        .unwrap_or(Value::Null)
}

/// The service access role every row names, which DMS acts as while the migration runs.
fn role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/dms-data-migration")
}

/// A migration project of the account, built out of its own resources — an instance profile
/// and the two data providers it migrates between — so a data migration only ever resolves a
/// project the account really holds. Answers the project's name and its ARN.
async fn migration_project(emulator: &Emulator, name: &str) -> (String, String) {
    let profile = format!("{name}-profile");
    emulator
        .ok(
            name,
            "CreateInstanceProfile",
            &json!({ "InstanceProfileName": profile }),
        )
        .await;
    let provider = |side: &str| {
        let provider = format!("{name}-{side}");
        json!({
            "DataProviderName": provider,
            "Engine": "postgres",
            "Settings": {
                "PostgreSqlSettings": {
                    "ServerName": format!("{provider}.data.example.com"),
                    "Port": 5432,
                    "DatabaseName": "sales",
                },
            },
        })
    };
    for side in ["source", "target"] {
        emulator
            .ok(name, "CreateDataProvider", &provider(side))
            .await;
    }
    let created = emulator
        .ok(
            name,
            "CreateMigrationProject",
            &json!({
                "MigrationProjectName": name,
                "InstanceProfileIdentifier": profile,
                "SourceDataProviderDescriptors": [{
                    "DataProviderIdentifier": format!("{name}-source"),
                }],
                "TargetDataProviderDescriptors": [{
                    "DataProviderIdentifier": format!("{name}-target"),
                }],
            }),
        )
        .await;
    (
        name.to_string(),
        text(&created, "/MigrationProject/MigrationProjectArn"),
    )
}

/// One create under test: the request, and what the migration it answers with must carry.
struct Row {
    /// What the row is, named in every assertion it makes.
    case: String,
    /// The `CreateDataMigration` request.
    body: Value,
    /// The members this row's request carried, each of which the answer must echo.
    echoed: Vec<(&'static str, Value)>,
    /// The settings document the answer must report, which is the three settings members the
    /// request filled and nothing else.
    settings: Value,
}

impl Row {
    /// The name the row's request carries, when it carries one.
    fn name(&self) -> Option<String> {
        self.body
            .pointer("/DataMigrationName")
            .and_then(Value::as_str)
            .map(ToString::to_string)
    }
}

/// Every row, over one account's migration project.
struct Fixture {
    /// The project's name, one of the two handles a row names it by.
    project: String,
    /// The project's ARN, the other handle.
    project_arn: String,
}

impl Fixture {
    async fn seed(emulator: &Emulator) -> Self {
        let (project, project_arn) = migration_project(emulator, "dm-project").await;
        Self {
            project,
            project_arn,
        }
    }

    /// The rows: one create per combination the rules generalise over.
    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();

        // Every migration type the model publishes, named by the project's NAME.
        for migration_type in MIGRATION_TYPES {
            rows.push(Row {
                case: format!("a {migration_type} migration, by the project's name"),
                body: json!({
                    "DataMigrationName": format!("dm-{migration_type}"),
                    "MigrationProjectIdentifier": self.project,
                    "DataMigrationType": migration_type,
                    "ServiceAccessRoleArn": role(),
                }),
                echoed: vec![
                    (
                        "DataMigrationName",
                        json!(format!("dm-{migration_type}")),
                    ),
                    ("DataMigrationType", json!(migration_type)),
                    ("ServiceAccessRoleArn", json!(role())),
                ],
                settings: json!({}),
            });
        }

        // The project named by its ARN: the other handle resolves the same project.
        rows.push(Row {
            case: "by the project's ARN".to_string(),
            body: json!({
                "DataMigrationName": "dm-by-arn",
                "MigrationProjectIdentifier": self.project_arn,
                "DataMigrationType": "full-load",
                "ServiceAccessRoleArn": role(),
            }),
            echoed: vec![("DataMigrationName", json!("dm-by-arn"))],
            settings: json!({}),
        });

        // No name at all, which only the migration's ARN can name.
        rows.push(Row {
            case: "a migration with no name of its own".to_string(),
            body: json!({
                "MigrationProjectIdentifier": self.project,
                "DataMigrationType": "cdc",
                "ServiceAccessRoleArn": role(),
            }),
            echoed: vec![("DataMigrationType", json!("cdc"))],
            settings: json!({}),
        });

        // One settings member at a time, so each is reported on its own.
        rows.push(Row {
            case: "only the job count".to_string(),
            body: json!({
                "DataMigrationName": "dm-jobs",
                "MigrationProjectIdentifier": self.project,
                "DataMigrationType": "full-load",
                "ServiceAccessRoleArn": role(),
                "NumberOfJobs": 4,
            }),
            echoed: vec![("DataMigrationName", json!("dm-jobs"))],
            settings: json!({ "NumberOfJobs": 4 }),
        });
        rows.push(Row {
            case: "only the CloudWatch logs option".to_string(),
            body: json!({
                "DataMigrationName": "dm-logs",
                "MigrationProjectIdentifier": self.project,
                "DataMigrationType": "full-load",
                "ServiceAccessRoleArn": role(),
                "EnableCloudwatchLogs": false,
            }),
            echoed: vec![("DataMigrationName", json!("dm-logs"))],
            settings: json!({ "CloudwatchLogsEnabled": false }),
        });

        // One source and one target data setting.
        rows.push(Row {
            case: "one source and one target data setting".to_string(),
            body: json!({
                "DataMigrationName": "dm-one-each",
                "MigrationProjectIdentifier": self.project,
                "DataMigrationType": "cdc",
                "ServiceAccessRoleArn": role(),
                "SourceDataSettings": [{ "SlotName": "dms_slot" }],
                "TargetDataSettings": [{ "TablePreparationMode": "truncate" }],
            }),
            echoed: vec![
                ("DataMigrationName", json!("dm-one-each")),
                ("SourceDataSettings", json!([{ "SlotName": "dms_slot" }])),
                (
                    "TargetDataSettings",
                    json!([{ "TablePreparationMode": "truncate" }]),
                ),
            ],
            settings: json!({}),
        });

        // Two of each, so the lists are reported in the order the request listed them.
        rows.push(Row {
            case: "two source and two target data settings".to_string(),
            body: json!({
                "DataMigrationName": "dm-two-each",
                "MigrationProjectIdentifier": self.project,
                "DataMigrationType": "full-load-and-cdc",
                "ServiceAccessRoleArn": role(),
                "SourceDataSettings": [
                    { "SlotName": "dms_slot_a", "CDCStartPosition": "0/1000000" },
                    { "SlotName": "dms_slot_b" },
                ],
                "TargetDataSettings": [
                    { "TablePreparationMode": "do-nothing" },
                    { "TablePreparationMode": "drop-tables-on-target" },
                ],
            }),
            echoed: vec![
                (
                    "SourceDataSettings",
                    json!([
                        { "SlotName": "dms_slot_a", "CDCStartPosition": "0/1000000" },
                        { "SlotName": "dms_slot_b" },
                    ]),
                ),
                (
                    "TargetDataSettings",
                    json!([
                        { "TablePreparationMode": "do-nothing" },
                        { "TablePreparationMode": "drop-tables-on-target" },
                    ]),
                ),
            ],
            settings: json!({}),
        });

        // Every optional member at once, including the longest name DMS accepts.
        let longest = format!(
            "d{}",
            "m".repeat(DATA_MIGRATION_NAME_MAX_LEN.saturating_sub(1))
        );
        rows.push(Row {
            case: "every optional member at once".to_string(),
            body: json!({
                "DataMigrationName": longest,
                "MigrationProjectIdentifier": self.project,
                "DataMigrationType": "full-load-and-cdc",
                "ServiceAccessRoleArn": role(),
                "EnableCloudwatchLogs": true,
                "NumberOfJobs": 8,
                "SelectionRules": "{\"rules\":[]}",
                "SourceDataSettings": [{ "SlotName": "dms_slot_everything" }],
                "TargetDataSettings": [{ "TablePreparationMode": "truncate" }],
                "Tags": [{ "Key": "owner", "Value": "migration" }],
            }),
            echoed: vec![
                ("DataMigrationName", json!(longest)),
                ("DataMigrationType", json!("full-load-and-cdc")),
                (
                    "SourceDataSettings",
                    json!([{ "SlotName": "dms_slot_everything" }]),
                ),
                (
                    "TargetDataSettings",
                    json!([{ "TablePreparationMode": "truncate" }]),
                ),
            ],
            settings: json!({
                "NumberOfJobs": 8,
                "CloudwatchLogsEnabled": true,
                "SelectionRules": "{\"rules\":[]}",
            }),
        });

        rows
    }
}

/// Every assertion rule 1 makes about one row's answer.
fn assert_row(row: &Row, fixture: &Fixture, migration: &Value) {
    let case = &row.case;

    let arn = text(migration, "/DataMigrationArn");
    assert!(
        arn.starts_with(&format!("arn:aws:dms:{REGION}:{ACCOUNT}:data-migration:")),
        "case {case:?}: expected a minted data-migration ARN, got {arn:?}"
    );

    assert_eq!(
        text(migration, "/MigrationProjectArn"),
        fixture.project_arn,
        "case {case:?}: expected the project the request named, resolved to the one the \
         account holds, got {migration}"
    );

    assert_eq!(
        text(migration, "/DataMigrationStatus"),
        DATA_MIGRATION_STOPPED,
        "case {case:?}: expected a migration nothing has started to report the status of one \
         that is not running, got {migration}"
    );

    assert_eq!(
        migration.pointer("/DataMigrationSettings"),
        Some(&row.settings),
        "case {case:?}: expected the settings the request filled and nothing else, got \
         {migration}"
    );

    for (member, expected) in &row.echoed {
        assert_eq!(
            migration.pointer(&format!("/{member}")),
            Some(expected),
            "case {case:?}: expected {member} to be reported as the request carried it, got \
             {migration}"
        );
    }

    for member in ONLY_AFTER_A_RUN {
        assert!(
            migration.pointer(&format!("/{member}")).is_none(),
            "case {case:?}: expected no {member} on a migration nothing has run, got \
             {migration}"
        );
    }

    for member in ALWAYS_REPORTED {
        assert!(
            migration.pointer(&format!("/{member}")).is_some(),
            "case {case:?}: expected every migration to report {member}, got {migration}"
        );
    }

    let reported = member_names(migration);
    let declared: BTreeSet<String> = MIGRATION_MEMBERS.iter().map(|it| (*it).to_string()).collect();
    assert!(
        reported.is_subset(&declared),
        "case {case:?}: expected only members the DataMigration shape declares, got \
         {reported:?}"
    );
}

#[tokio::test]
async fn a_created_data_migration_reports_the_record_and_reads_back_identically() {
    let emulator = Emulator::new();
    let fixture = Fixture::seed(&emulator).await;

    let mut created: Vec<Value> = Vec::new();
    let mut arns: BTreeSet<String> = BTreeSet::new();
    for row in fixture.rows() {
        let migration = create(&emulator, &row.case, &row.body).await;
        assert_row(&row, &fixture, &migration);

        let arn = text(&migration, "/DataMigrationArn");
        assert!(
            arns.insert(arn.clone()),
            "case {:?}: expected an ARN no other migration holds, got {arn:?} twice",
            row.case
        );

        // The ROUND TRIP, over both handles a `DataMigrationIdentifier` resolves: "the
        // identifier (name or ARN) of the data migration".
        let mut handles = vec![arn];
        handles.extend(row.name());
        for handle in handles {
            let described = emulator
                .ok(
                    &row.case,
                    "DescribeDataMigrations",
                    &json!({
                        "Filters": [{
                            "Name": "data-migration-identifier",
                            "Values": [handle],
                        }],
                    }),
                )
                .await;
            assert_eq!(
                migrations(&described),
                vec![migration.clone()],
                "case {:?}: expected the migration {handle:?} names to read back exactly as \
                 its create answered, got {described}",
                row.case
            );
        }

        created.push(migration);
    }

    // Every migration the account holds, in creation order, and the same answer twice.
    let described = emulator
        .ok("every migration", "DescribeDataMigrations", &json!({}))
        .await;
    assert_eq!(
        migrations(&described),
        created,
        "case \"every migration\": expected an unfiltered describe to report every migration \
         the account holds as its create answered, got {described}"
    );
    assert!(
        described.get("Marker").is_none(),
        "case \"every migration\": expected no Marker when one page covers the account, got \
         {described}"
    );
    let again = emulator
        .ok("read twice", "DescribeDataMigrations", &json!({}))
        .await;
    assert_eq!(
        again, described,
        "case \"read twice\": expected an unchanged account to read back identically, got \
         {again}"
    );
}

#[tokio::test]
async fn a_describe_leaves_the_settings_out_when_the_reading_asks_for_that() {
    let emulator = Emulator::new();
    let fixture = Fixture::seed(&emulator).await;

    let migration = create(
        &emulator,
        "a migration with settings",
        &json!({
            "DataMigrationName": "dm-settings",
            "MigrationProjectIdentifier": fixture.project,
            "DataMigrationType": "full-load",
            "ServiceAccessRoleArn": role(),
            "NumberOfJobs": 2,
            "EnableCloudwatchLogs": true,
            "SelectionRules": "{\"rules\":[]}",
        }),
    )
    .await;

    // "To use this option, choose true; otherwise, choose false (the default)"
    // (`WithoutSettings` doc), so only the reading that asks for it loses the settings — and
    // nothing else about the migration changes with it.
    for (case, body, settings) in [
        ("the option left out", json!({}), true),
        ("WithoutSettings false", json!({ "WithoutSettings": false }), true),
        ("WithoutSettings true", json!({ "WithoutSettings": true }), false),
        (
            "WithoutStatistics true, which a migration nothing has run has none of",
            json!({ "WithoutStatistics": true }),
            true,
        ),
    ] {
        let described = emulator.ok(case, "DescribeDataMigrations", &body).await;
        let reported = migrations(&described);
        let mut expected = migration.clone();
        if !settings {
            expected
                .as_object_mut()
                .expect("the migration is an object")
                .remove("DataMigrationSettings");
        }
        assert_eq!(
            reported,
            vec![expected],
            "case {case:?}: expected the settings to be reported {}, got {described}",
            if settings { "in full" } else { "not at all" }
        );
    }
}

#[tokio::test]
async fn filters_narrow_a_describe_to_the_migrations_their_names_select() {
    let emulator = Emulator::new();
    let fixture = Fixture::seed(&emulator).await;
    // A second project, so every filter name has a migration it must NOT select.
    let (other_project, other_project_arn) = migration_project(&emulator, "dm-other-project").await;

    let request = |name: &str, project: &str| {
        json!({
            "DataMigrationName": name,
            "MigrationProjectIdentifier": project,
            "DataMigrationType": "full-load",
            "ServiceAccessRoleArn": role(),
        })
    };
    let first = create(
        &emulator,
        "the first migration",
        &request("dm-first", &fixture.project),
    )
    .await;
    let second = create(
        &emulator,
        "the second migration",
        &request("dm-second", &fixture.project),
    )
    .await;
    let other = create(
        &emulator,
        "the other project's migration",
        &request("dm-other", &other_project),
    )
    .await;
    let first_arn = text(&first, "/DataMigrationArn");

    // Each filter name selects on a "name or ARN", so both handles select the same
    // migrations; several values select the union of what each selects.
    for (case, filters, expected) in [
        (
            "one migration by its name",
            json!([{ "Name": "data-migration-identifier", "Values": ["dm-second"] }]),
            vec![second.clone()],
        ),
        (
            "one migration by its ARN",
            json!([{ "Name": "data-migration-identifier", "Values": [first_arn] }]),
            vec![first.clone()],
        ),
        (
            "two migrations by name",
            json!([{
                "Name": "data-migration-identifier",
                "Values": ["dm-second", "dm-first"],
            }]),
            vec![first.clone(), second.clone()],
        ),
        (
            "every migration of a project, by the project's name",
            json!([{
                "Name": "migration-project-identifier",
                "Values": [fixture.project],
            }]),
            vec![first.clone(), second.clone()],
        ),
        (
            "every migration of a project, by the project's ARN",
            json!([{
                "Name": "migration-project-identifier",
                "Values": [fixture.project_arn],
            }]),
            vec![first.clone(), second.clone()],
        ),
        (
            "the other project's migration",
            json!([{
                "Name": "migration-project-identifier",
                "Values": [other_project_arn],
            }]),
            vec![other.clone()],
        ),
        (
            "both names at once, which narrow together",
            json!([
                { "Name": "migration-project-identifier", "Values": [fixture.project] },
                { "Name": "data-migration-identifier", "Values": ["dm-first"] },
            ]),
            vec![first.clone()],
        ),
    ] {
        let described = emulator
            .ok(case, "DescribeDataMigrations", &json!({ "Filters": filters }))
            .await;
        assert_eq!(
            migrations(&described),
            expected,
            "case {case:?}: expected the filters to select {} migration(s), got {described}",
            expected.len()
        );
    }

    // Filters that select NO migration are a resource DMS could not find, not an empty
    // listing.
    for (case, filters) in [
        (
            "a name no migration carries",
            json!([{ "Name": "data-migration-identifier", "Values": ["dm-absent"] }]),
        ),
        (
            "a project no migration belongs to",
            json!([{ "Name": "migration-project-identifier", "Values": ["dm-absent"] }]),
        ),
        (
            "two names that narrow to nothing together",
            json!([
                { "Name": "migration-project-identifier", "Values": [other_project] },
                { "Name": "data-migration-identifier", "Values": ["dm-first"] },
            ]),
        ),
    ] {
        let (status, response) = emulator
            .call("DescribeDataMigrations", &json!({ "Filters": filters }))
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, RESOURCE_NOT_FOUND),
            "case {case:?}: expected a filtered describe that selects nothing to be refused, \
             got {status} {response}"
        );
    }

    // A filter name this report does not narrow by is refused rather than ignored.
    for (case, name) in [
        ("another report's filter name", "instance-profile-identifier"),
        ("a name of no filter at all", "data-migration-name"),
        ("the empty name", ""),
    ] {
        let (status, response) = emulator
            .call(
                "DescribeDataMigrations",
                &json!({ "Filters": [{ "Name": name, "Values": ["dm-first"] }] }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                format!("Unrecognized filter name: {name}")
            ),
            "case {case:?}: expected the describe to be refused, got {status} {response}"
        );
    }
}

#[tokio::test]
async fn a_request_dms_cannot_accept_persists_no_data_migration() {
    let emulator = Emulator::new();
    let fixture = Fixture::seed(&emulator).await;

    let taken = create(
        &emulator,
        "the name another migration holds",
        &json!({
            "DataMigrationName": "dm-taken",
            "MigrationProjectIdentifier": fixture.project,
            "DataMigrationType": "full-load",
            "ServiceAccessRoleArn": role(),
        }),
    )
    .await;
    let taken_arn = text(&taken, "/DataMigrationArn");
    let before = held(&emulator, "before the refusals").await;

    // A request that resolves, with only the member under test changed.
    let request = |name: &str, project: &str| {
        json!({
            "DataMigrationName": name,
            "MigrationProjectIdentifier": project,
            "DataMigrationType": "full-load",
            "ServiceAccessRoleArn": role(),
        })
    };
    let absent_project = format!("arn:aws:dms:{REGION}:{ACCOUNT}:migration-project:ABSENT");
    let too_long = "d".repeat(DATA_MIGRATION_NAME_MAX_LEN + 1);

    let rows: Vec<(String, Value, &str, String)> = vec![
        (
            "a project name the account does not hold".to_string(),
            request("dm-refused", "dm-no-such-project"),
            RESOURCE_NOT_FOUND,
            "Migration Project 'dm-no-such-project' does not exist.".to_string(),
        ),
        (
            "a project ARN the account does not hold".to_string(),
            request("dm-refused", &absent_project),
            RESOURCE_NOT_FOUND,
            format!("Migration Project '{absent_project}' does not exist."),
        ),
        // The grammar the `DataMigrationName` doc publishes: "Must begin with a letter, and
        // can only contain ASCII letters, digits, and hyphens. Can't end with a hyphen or
        // contain two consecutive hyphens. Length must be from 1 to 255 characters."
        (
            "a name that begins with a digit".to_string(),
            request("1dm", &fixture.project),
            VALIDATION,
            "DataMigrationName must begin with a letter: 1dm".to_string(),
        ),
        (
            "a name that ends with a hyphen".to_string(),
            request("dm-", &fixture.project),
            VALIDATION,
            "DataMigrationName must not end with a hyphen: dm-".to_string(),
        ),
        (
            "a name with two consecutive hyphens".to_string(),
            request("dm--one", &fixture.project),
            VALIDATION,
            "DataMigrationName must not contain two consecutive hyphens: dm--one".to_string(),
        ),
        (
            "a name outside the published alphabet".to_string(),
            request("dm_one", &fixture.project),
            VALIDATION,
            "DataMigrationName must contain only ASCII letters, digits and hyphens: dm_one"
                .to_string(),
        ),
        (
            "the empty name".to_string(),
            request("", &fixture.project),
            VALIDATION,
            "DataMigrationName must not be empty".to_string(),
        ),
        (
            "one character past the published maximum".to_string(),
            request(&too_long, &fixture.project),
            VALIDATION,
            format!(
                "DataMigrationName must contain at most {DATA_MIGRATION_NAME_MAX_LEN} \
                 characters, and {too_long} has {}",
                too_long.chars().count()
            ),
        ),
        (
            "a name another migration already holds".to_string(),
            request("dm-taken", &fixture.project),
            "ResourceAlreadyExistsFault",
            format!("data migration dm-taken already exists as {taken_arn}"),
        ),
    ];

    for (case, body, code, message) in rows {
        let (status, response) = emulator.call("CreateDataMigration", &body).await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (400, code.to_string(), message.clone()),
            "case {case:?}: expected the create to be refused as DMS words it, got {status} \
             {response}"
        );
    }

    // The duplicate-name refusal reports the migration that holds the name.
    let (_, duplicate) = emulator
        .call("CreateDataMigration", &request("dm-taken", &fixture.project))
        .await;
    assert_eq!(
        text(&duplicate, "/resourceArn"),
        taken_arn,
        "expected the refusal to name the migration that holds the name, got {duplicate}"
    );

    let after = held(&emulator, "after the refusals").await;
    assert_eq!(
        after, before,
        "expected a refused create to persist nothing, so the account still holds {before} \
         migration(s), got {after}"
    );
}

#[tokio::test]
async fn the_account_holds_no_more_data_migrations_than_the_store_ceiling() {
    let emulator = Emulator::new();
    let fixture = Fixture::seed(&emulator).await;

    let body = |name: Option<String>| {
        let mut body = json!({
            "MigrationProjectIdentifier": fixture.project,
            "DataMigrationType": "full-load",
            "ServiceAccessRoleArn": role(),
        });
        if let Some(name) = name {
            body["DataMigrationName"] = json!(name);
        }
        body
    };

    // The emulator keeps every migration in memory for the life of the process and the
    // create is the only operation that adds one, so the store ceilings itself and reports
    // reaching it as the quota this operation models.
    for index in 0..MAX_DATA_MIGRATIONS {
        create(
            &emulator,
            "filling the store to its ceiling",
            &body(Some(format!("dm-filled-{index:03}"))),
        )
        .await;
    }

    // One past the ceiling, with and without a name, so the refusal is the ceiling's and not
    // the duplicate-name rule's.
    for (case, body) in [
        (
            "one migration past the ceiling",
            body(Some("dm-one-too-many".to_string())),
        ),
        (
            "one migration past the ceiling, with no name of its own",
            body(None),
        ),
    ] {
        let (status, response) = emulator.call("CreateDataMigration", &body).await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                "ResourceQuotaExceededFault".to_string(),
                format!(
                    "this emulator already holds the maximum of {MAX_DATA_MIGRATIONS} data \
                     migrations"
                )
            ),
            "case {case:?}: expected the create to be refused with the modelled quota fault, \
             got {status} {response}"
        );
    }

    let described = emulator
        .ok(
            "at the ceiling",
            "DescribeDataMigrations",
            &json!({ "MaxRecords": MAX_RECORDS_MAX }),
        )
        .await;
    // The store's ceiling is within one largest page, so the whole account reads in one.
    let after = migrations(&described).len();
    assert_eq!(
        (after, described.get("Marker")),
        (MAX_DATA_MIGRATIONS, None),
        "expected the account to still hold exactly {MAX_DATA_MIGRATIONS} data migrations, \
         got {described}"
    );
}

#[tokio::test]
async fn max_records_is_bounded_and_a_marker_pages_the_migrations() {
    let emulator = Emulator::new();
    let fixture = Fixture::seed(&emulator).await;

    // Each published bound of `MaxRecords` ("Default: 100", "Constraints: Minimum 20,
    // maximum 100"), and one value past each.
    for (case, max_records, expected) in [
        ("no MaxRecords", None, 200),
        ("one below the minimum", Some(MAX_RECORDS_MIN - 1), 400),
        ("the published minimum", Some(MAX_RECORDS_MIN), 200),
        ("the published maximum", Some(MAX_RECORDS_MAX), 200),
        ("one above the maximum", Some(MAX_RECORDS_MAX + 1), 400),
        ("zero", Some(0), 400),
        ("negative", Some(-1), 400),
    ] {
        let body = match max_records {
            Some(max_records) => json!({ "MaxRecords": max_records }),
            None => json!({}),
        };
        let (status, response) = emulator.call("DescribeDataMigrations", &body).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected {expected}, got {status} {response}"
        );
        if expected == 400 {
            assert_eq!(
                error_code(&response),
                VALIDATION,
                "case {case:?}: expected a ValidationException, got {response}"
            );
        }
    }

    // More migrations than a minimum-sized page holds, so the scan has to resume.
    let page = usize::try_from(MAX_RECORDS_MIN).expect("a positive page size");
    let total = page + 3;
    for index in 0..total {
        create(
            &emulator,
            "paged scan",
            &json!({
                "DataMigrationName": format!("dm-paged-{index:03}"),
                "MigrationProjectIdentifier": fixture.project_arn,
                "DataMigrationType": "full-load",
                "ServiceAccessRoleArn": role(),
            }),
        )
        .await;
    }

    let whole = emulator
        .ok(
            "one page for the whole scan",
            "DescribeDataMigrations",
            &json!({ "MaxRecords": MAX_RECORDS_MAX }),
        )
        .await;
    let whole = migrations(&whole);
    assert_eq!(
        whole.len(),
        total,
        "case \"one page for the whole scan\": expected every migration, got {}",
        whole.len()
    );

    let first = emulator
        .ok(
            "first page",
            "DescribeDataMigrations",
            &json!({ "MaxRecords": MAX_RECORDS_MIN }),
        )
        .await;
    let first_page = migrations(&first);
    assert_eq!(
        first_page.len(),
        page,
        "case \"first page\": expected {page} migrations, got {first}"
    );
    let marker = first
        .get("Marker")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !marker.is_empty(),
        "case \"first page\": expected a Marker when migrations remain, got {first}"
    );
    assert!(
        !marker.contains(':'),
        "case \"first page\": expected an opaque Marker, got {marker:?}"
    );

    let second = emulator
        .ok(
            "second page",
            "DescribeDataMigrations",
            &json!({ "MaxRecords": MAX_RECORDS_MIN, "Marker": marker }),
        )
        .await;
    let second_page = migrations(&second);
    assert_eq!(
        second_page.len(),
        total - page,
        "case \"second page\": expected the remaining {} migrations, got {second}",
        total - page
    );
    assert!(
        second.get("Marker").is_none(),
        "case \"second page\": expected no Marker on the final page, got {second}"
    );

    let paged: Vec<Value> = first_page.into_iter().chain(second_page).collect();
    assert_eq!(
        paged, whole,
        "case \"paged scan\": expected the pages to cover every migration exactly once, in \
         the order the describe reports them"
    );

    // A marker this emulator did not mint is refused rather than silently ignored.
    for (case, marker) in [
        ("not hex", "dm-paged-000"),
        ("hex that names nothing", "6e6f742d616e2d61726e"),
    ] {
        let (status, response) = emulator
            .call(
                "DescribeDataMigrations",
                &json!({ "MaxRecords": MAX_RECORDS_MIN, "Marker": marker }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, VALIDATION),
            "case {case:?}: expected the marker to be refused, got {status} {response}"
        );
    }
}
