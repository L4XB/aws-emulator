// SPDX-License-Identifier: CC0-1.0

//! The ORDER `CreateDBInstance` answers its two pre-store refusals in, and the class the
//! storage-size refusal travels under.
//!
//! RULE: the STORAGE the instance's volume would be created with — the `(Engine, StorageType,
//! AllocatedStorage)` triple — is settled before the initial database's NAME is held to the
//! rule its engine publishes, and a size that triple does not take is refused as the fault of
//! the PARAMETERS TOGETHER (HTTP 400, `InvalidParameterCombination`) in the sentence that names
//! the engine, the storage type and the size. So a request whose name breaks its engine's
//! naming rule AND whose size the triple does not take is answered for the storage, and the
//! name decides nothing.
//!
//! One half of the name's rule is answered BEFORE that triple: the CHARACTERS the value
//! carries. A `DBName` carrying a character the class its engine's line publishes excludes
//! ("Subsequent characters can be letters, underscores, or digits (0-9)") is no name of that
//! engine's whatever else the request asks for, so it is refused where the request's values are
//! read, as the value its own member does not accept (`InvalidParameterValue`). Everything the
//! rule says about the name AS A WHOLE — its length bound, the letter it must begin with, the
//! System IDs the Oracle line reserves, and the SQL Server lines' "must be null" — is answered
//! after the storage.
//!
//! Why it matters: a client remediating one refusal at a time has to converge on the same
//! defect the real service reports, and an SDK branches on the code — a combination fault
//! reported as a single-value fault is attributed to the wrong request member.
//!
//! The rows span what the rule generalises over: the engines whose `DBName` line differs (the
//! MySQL-family initial database, the PostgreSQL one, the Oracle System ID and the SQL Server
//! "must be null"), the storage types whose published ranges differ (`gp2`, `gp3`, the
//! provisioned-IOPS `io1`, and a request naming no type at all), both ends of the range (under
//! the floor and past the ceiling), and each way the name itself can be wrong (a character
//! outside the class, a leading digit, a leading underscore, an empty name, a name past the
//! published bound, a reserved-length System ID and a name on an engine that takes none).
//!
//! Sources: `smithy_query(query="doc", shape="CreateDBInstanceMessage",
//! member="AllocatedStorage")` for the per-(engine, storage type) size ranges, read back from
//! the service's own published table through `allocated_storage_range` /
//! `widest_allocated_storage_range`, and `member="DBName"` for the per-engine name rules.
//!
//! Every call goes over the wire: the service is mounted on a `MultiServiceRouter` exactly as
//! the production router mounts it, each request is a real awsQuery form POST, and every
//! assertion reads the XML the emulator answered with.

use service_com_amazonaws_rds_amazonrdsv19::ops::describe_orderable_db_instance_options::{
    allocated_storage_range, widest_allocated_storage_range,
};

use crate::db_instances::{call, emulator, expect_error, expect_ok, text};

/// The Query API codes the two refusals travel under: a value its own member does not accept,
/// and parameters that cannot hold together.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// The fault a report answers for a DB instance that does not exist, which every refused row
/// must earn afterwards: a refusal creates nothing.
const DB_INSTANCE_NOT_FOUND: &str = "DBInstanceNotFound";

/// The master user every row carries, inside every engine's published bound, and a password
/// inside every engine's published policy — so the only refusals in play are the ones under
/// test. Test credentials, and the only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const PASSWORD: &str = "Emulator-Probe-1";

/// The fixed sentence Amazon RDS refuses a `DBName` outside its engine's name rule with
/// (`smithy_query(query="doc", shape="CreateDBInstanceMessage", member="DBName")`: "Must begin
/// with a letter. Subsequent characters can be letters, underscores, or digits").
const INVALID_DB_NAME: &str =
    "DBName must begin with a letter and contain only alphanumeric characters.";

/// A `DBName` past the bound the PostgreSQL line publishes ("It must contain 1 to 63
/// alphanumeric characters"), whose characters are all inside the published class.
const SIXTY_FOUR_LETTERS: &str =
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// Which refusal a row expects, or that the create is served.
enum Owed {
    /// The storage-size refusal, naming the engine, the storage type the volume ends up on and
    /// the size asked for.
    StorageSize,
    /// The `DBName` refusal, carrying this sentence.
    DbName(String),
    /// Neither: the create is served and the instance is readable.
    Served,
}

/// One row: the request, and what it is owed.
struct Row {
    case: &'static str,
    engine: &'static str,
    class: &'static str,
    /// `StorageType`, or `None` for a request that names none and leaves the type to the
    /// service.
    storage_type: Option<&'static str>,
    /// `Iops`, which is what the documented default storage type turns on.
    iops: Option<i32>,
    allocated_storage: i32,
    /// Whether that size sits inside the range that applies to the row, cross-checked against
    /// the service's own published table.
    size_is_inside_the_range: bool,
    /// The storage type the volume ends up on, which the storage refusal names.
    effective_storage_type: &'static str,
    db_name: &'static str,
    owed: Owed,
}

/// The sentence the storage-size refusal carries, built from the request's own values.
fn invalid_storage_size(engine: &str, storage_type: &str, allocated_storage: i32) -> String {
    format!(
        "Invalid storage size for engine name {engine} and storage type \
         {storage_type}: {allocated_storage}"
    )
}

/// Every row of the table.
fn rows() -> Vec<Row> {
    vec![
        // The name is wrong AS A WHOLE and the size is outside the range the triple publishes:
        // the storage decides, whichever way the name is wrong and whichever end of which
        // engine's range the size misses.
        Row {
            case: "a MariaDB create under the gp2 floor with a name led by a digit",
            engine: "mariadb",
            class: "db.t3.medium",
            storage_type: Some("gp2"),
            iops: None,
            allocated_storage: 1,
            size_is_inside_the_range: false,
            effective_storage_type: "gp2",
            db_name: "1db",
            owed: Owed::StorageSize,
        },
        Row {
            case: "a MySQL create one under the gp2 floor with a name led by an underscore",
            engine: "mysql",
            class: "db.m5.large",
            storage_type: Some("gp2"),
            iops: None,
            allocated_storage: 19,
            size_is_inside_the_range: false,
            effective_storage_type: "gp2",
            db_name: "_db",
            owed: Owed::StorageSize,
        },
        Row {
            case: "a PostgreSQL create under the io1 floor with a name past the published bound",
            engine: "postgres",
            class: "db.m5.large",
            storage_type: Some("io1"),
            iops: Some(1_000),
            allocated_storage: 50,
            size_is_inside_the_range: false,
            effective_storage_type: "io1",
            db_name: SIXTY_FOUR_LETTERS,
            owed: Owed::StorageSize,
        },
        Row {
            case: "a SQL Server create past the engine's gp3 ceiling, naming a database at all",
            engine: "sqlserver-ex",
            class: "db.t3.small",
            storage_type: Some("gp3"),
            iops: None,
            allocated_storage: 16_385,
            size_is_inside_the_range: false,
            effective_storage_type: "gp3",
            db_name: "appdb",
            owed: Owed::StorageSize,
        },
        Row {
            case: "a create naming no storage type, below every range the engine publishes, \
                   with an empty name",
            engine: "mariadb",
            class: "db.t3.medium",
            storage_type: None,
            iops: None,
            allocated_storage: 4,
            size_is_inside_the_range: false,
            effective_storage_type: "gp2",
            db_name: "",
            owed: Owed::StorageSize,
        },
        Row {
            case: "an Oracle create below every range its engine publishes, with a System ID \
                   past the published bound",
            engine: "oracle-se2",
            class: "db.m5.xlarge",
            storage_type: None,
            iops: None,
            allocated_storage: 5,
            size_is_inside_the_range: false,
            effective_storage_type: "gp2",
            db_name: "ORCLTOOLONG",
            owed: Owed::StorageSize,
        },
        // The name carries a character its engine's class excludes: that half is answered
        // first, so it decides even though the size is outside the range as well.
        Row {
            case: "a MariaDB create under the gp2 floor with a hyphenated name",
            engine: "mariadb",
            class: "db.t3.medium",
            storage_type: Some("gp2"),
            iops: None,
            allocated_storage: 1,
            size_is_inside_the_range: false,
            effective_storage_type: "gp2",
            db_name: "my-db",
            owed: Owed::DbName(INVALID_DB_NAME.to_string()),
        },
        Row {
            case: "a PostgreSQL create under the gp3 floor with a dotted name",
            engine: "postgres",
            class: "db.m5.large",
            storage_type: Some("gp3"),
            iops: None,
            allocated_storage: 5,
            size_is_inside_the_range: false,
            effective_storage_type: "gp3",
            db_name: "my.db",
            owed: Owed::DbName(INVALID_DB_NAME.to_string()),
        },
        // The storage is acceptable: the name is then what the request is refused for,
        // whichever half of its rule it breaks.
        Row {
            case: "a MariaDB create at the gp2 floor with a name led by a digit",
            engine: "mariadb",
            class: "db.t3.medium",
            storage_type: Some("gp2"),
            iops: None,
            allocated_storage: 20,
            size_is_inside_the_range: true,
            effective_storage_type: "gp2",
            db_name: "1db",
            owed: Owed::DbName(INVALID_DB_NAME.to_string()),
        },
        Row {
            case: "a PostgreSQL create inside the gp3 range with a name past the published bound",
            engine: "postgres",
            class: "db.m5.large",
            storage_type: Some("gp3"),
            iops: None,
            allocated_storage: 40,
            size_is_inside_the_range: true,
            effective_storage_type: "gp3",
            db_name: SIXTY_FOUR_LETTERS,
            owed: Owed::DbName("DBName must be less than 63 characters long.".to_string()),
        },
        Row {
            case: "a SQL Server create inside its gp3 range, naming a database at all",
            engine: "sqlserver-ex",
            class: "db.t3.small",
            storage_type: Some("gp3"),
            iops: None,
            allocated_storage: 40,
            size_is_inside_the_range: true,
            effective_storage_type: "gp3",
            db_name: "appdb",
            owed: Owed::DbName("DBName must be null for engine: sqlserver-ex".to_string()),
        },
        // The control: a size inside the range and a name inside the rule, which is served.
        Row {
            case: "a MariaDB create inside the gp2 range with a name inside the rule",
            engine: "mariadb",
            class: "db.t3.medium",
            storage_type: Some("gp2"),
            iops: None,
            allocated_storage: 20,
            size_is_inside_the_range: true,
            effective_storage_type: "gp2",
            db_name: "App_db9",
            owed: Owed::Served,
        },
    ]
}

/// The create one row makes.
fn create_params(row: &Row, identifier: &str) -> Vec<(&'static str, String)> {
    let mut params: Vec<(&'static str, String)> = vec![
        ("DBInstanceIdentifier", identifier.to_string()),
        ("Engine", row.engine.to_string()),
        ("DBInstanceClass", row.class.to_string()),
        ("AllocatedStorage", row.allocated_storage.to_string()),
        ("DBName", row.db_name.to_string()),
        ("MasterUsername", MASTER_USER.to_string()),
        ("MasterUserPassword", PASSWORD.to_string()),
    ];
    if let Some(storage_type) = row.storage_type {
        params.push(("StorageType", storage_type.to_string()));
    }
    if let Some(iops) = row.iops {
        params.push(("Iops", iops.to_string()));
    }
    params
}

/// Whether the size a row asks for sits inside the range that applies to it: the named storage
/// type's, or the widest the engine's types reach between them when the request names none.
///
/// Read back from the service's own published table, so a drift in it fails here rather than
/// leaving a row asserting nothing.
fn size_is_inside_the_published_range(row: &Row) -> bool {
    let range = match row.storage_type {
        Some(named) => allocated_storage_range(row.engine, named),
        None => widest_allocated_storage_range(row.engine),
    };
    let (min, max) = range.unwrap_or_else(|| {
        panic!(
            "case {:?}: the engine and storage type must publish a size range",
            row.case
        )
    });
    (min..=max).contains(&row.allocated_storage)
}

/// RULE: the storage the volume would be created with is settled before the initial database's
/// name, except for the characters that name carries; a size the (engine, storage type) pair
/// does not take is refused as a combination fault naming the engine, the type and the size.
#[tokio::test]
async fn the_storage_size_is_answered_before_the_db_name_rule() {
    let router = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        // What the published table says about the size this row asks for, and what the row
        // claims about it, must agree.
        let inside = size_is_inside_the_published_range(&row);
        assert_eq!(
            inside, row.size_is_inside_the_range,
            "case {case:?}: expected {} to sit {} the range its engine and storage type \
             publish",
            row.allocated_storage,
            if row.size_is_inside_the_range {
                "inside"
            } else {
                "outside"
            }
        );

        let identifier = format!("emu-order-storage-{index}");
        let response = call(&router, "CreateDBInstance", &create_params(&row, &identifier)).await;

        match &row.owed {
            Owed::StorageSize => {
                let body = expect_error(case, response, 400, INVALID_PARAMETER_COMBINATION);
                let message = text(&body, "Message");
                let expected = invalid_storage_size(
                    row.engine,
                    row.effective_storage_type,
                    row.allocated_storage,
                );
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected the storage-size refusal {expected:?}, got \
                     {message:?}"
                );
            }
            Owed::DbName(sentence) => {
                let body = expect_error(case, response, 400, INVALID_PARAMETER_VALUE);
                let message = text(&body, "Message");
                assert_eq!(
                    &message, sentence,
                    "case {case:?}: expected the name refusal {sentence:?}, got {message:?}"
                );
            }
            Owed::Served => {
                let created = expect_ok(case, response);
                let reported = text(&created, "DBName");
                assert_eq!(
                    reported, row.db_name,
                    "case {case:?}: expected the created instance to report the database name \
                     asked for, got {reported:?}"
                );
                // ...and the STORE agrees: both values are read back through the report.
                let described = expect_ok(
                    case,
                    call(
                        &router,
                        "DescribeDBInstances",
                        &[("DBInstanceIdentifier", identifier.clone())],
                    )
                    .await,
                );
                assert_eq!(
                    (
                        text(&described, "DBName"),
                        text(&described, "AllocatedStorage")
                    ),
                    (row.db_name.to_string(), row.allocated_storage.to_string()),
                    "case {case:?}: expected the stored name and size to be the ones asked \
                     for, got {described}"
                );
                continue;
            }
        }

        // Nothing was created: the report answers the identifier's not-found fault.
        let not_found = expect_error(
            case,
            call(
                &router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", identifier.clone())],
            )
            .await,
            404,
            DB_INSTANCE_NOT_FOUND,
        );
        let message = text(&not_found, "Message");
        let expected = format!("DBInstance {identifier} not found.");
        assert_eq!(
            message, expected,
            "case {case:?}: expected the report to answer {expected:?}, got {message:?}"
        );
    }
}
