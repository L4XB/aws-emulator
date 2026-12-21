// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Lake Formation governance of the data quality EVALUATION
//! CONFIGURATION a client registers over Data Catalog resources.
//!
//! The rule under test: a configuration applies to a catalog, a database or a table, and a
//! Data Catalog resource is governed by Lake Formation — so `CreateDataQualityEvaluationConfig`
//! registers one over a TABLE only for a principal that holds a Lake Formation permission on
//! that table, and over a DATABASE only for one that holds a permission on that database or on
//! a resource inside it. A create by a principal none of those cover is refused with HTTP 400
//! `AccessDeniedException` and stores nothing; a `CATALOG`-level configuration names no one
//! database or table of its own, so there is no such resource to decide it on and it is
//! registered.
//!
//! Lake Formation OWNS those grants, so it is mounted beside Glue on the SAME engine and every
//! grant and revoke here goes through its own wire API: what the create consults is the state
//! those calls wrote. IAM and STS are mounted too, because the client of these rows is an
//! assumed-role session — a principal that created neither the database nor the table, which is
//! what makes a refusal observable at all. The harness that stands that catalog and that
//! session up is the one the catalog-read suite uses
//! ([`crate::lake_formation_database_reads`]), so both suites judge one Lake Formation state.
//!
//! The rows differ along what the rule generalises over: the LEVEL the configuration applies
//! to, which resource the grant names (the table itself, its database, nothing at all) and
//! which permission it carries.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::lake_formation_database_reads::{
    glue_as, governed_catalog, grant, on_database, on_table, query, reader_arn,
    revoke_default_grant, DATABASE, TABLE,
};
use crate::wire::{error_code, ACCOUNT_ID, REGION};

/// The role the configuration's evaluations assume. It is created in IAM trusting the Glue
/// service principal, because a create is refused for a role this service cannot assume
/// whatever Lake Formation says about the tables in scope.
const EVALUATION_ROLE: &str = "dq-evaluation-role";

/// The service principal that role has to admit, as the create's own documentation names it:
/// "the role must allow the glue.amazonaws.com service principal to assume it"
/// (`smithy_query operation=CreateDataQualityEvaluationConfig`).
const GLUE_SERVICE_PRINCIPAL: &str = "glue.amazonaws.com";

/// The permission a METADATA read of a governed resource needs, spelled as Lake Formation's
/// `Permission` enum spells it.
const DESCRIBE: &str = "DESCRIBE";

/// What one row grants the client before it registers its configuration.
enum Held {
    /// Nothing: the database's creation-time grant is revoked and nothing is granted.
    Nothing,
    /// The database's creation-time grant is revoked and `permissions` are granted on
    /// `resource`.
    Granted {
        resource: fn() -> Value,
        permissions: &'static [&'static str],
    },
}

impl Held {
    /// Put this row's permission state in place, through Lake Formation's own API.
    async fn apply(&self, router: &MultiServiceRouter, case: &str) {
        revoke_default_grant(router, case, DATABASE).await;
        if let Self::Granted {
            resource,
            permissions,
        } = self
        {
            grant(router, case, &reader_arn(), resource(), permissions).await;
        }
    }
}

/// Create the role the configurations below run their evaluations as, trusting the Glue
/// service principal so the create is not refused for the role.
async fn given_evaluation_role(router: &MultiServiceRouter) {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": GLUE_SERVICE_PRINCIPAL },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", EVALUATION_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
}

/// The `CreateDataQualityEvaluationConfig` body for a configuration at `level` over the
/// tables `pattern` selects in `database`.
fn configuration(name: &str, level: &str, database: Option<&str>, pattern: Option<&str>) -> Value {
    let mut tables = json!({ "CatalogId": ACCOUNT_ID });
    if let Some(database) = database {
        tables["DatabaseName"] = json!(database);
    }
    if let Some(pattern) = pattern {
        tables["TableNamePattern"] = json!(pattern);
    }
    json!({
        "Name": name,
        "Level": level,
        "DataSource": { "GlueTables": tables },
        "Role": format!("arn:aws:iam::{ACCOUNT_ID}:role/{EVALUATION_ROLE}"),
    })
}

/// RULE: the create registers a configuration over a governed Data Catalog resource only for a
/// principal Lake Formation lets describe that resource, and refuses every other caller
/// `AccessDeniedException` without storing anything.
#[tokio::test]
async fn an_evaluation_configuration_needs_lake_formation_describe_on_its_scope() {
    // The rows: the level the configuration applies to, what the client holds when it
    // registers it, and the status that earns.
    let cases: Vec<(&str, &str, Held, u16)> = vec![
        (
            "a table level configuration by a principal holding nothing",
            "TABLE",
            Held::Nothing,
            400,
        ),
        (
            "a table level configuration by a principal granted DESCRIBE on that table",
            "TABLE",
            Held::Granted {
                resource: on_table,
                permissions: &[DESCRIBE],
            },
            200,
        ),
        (
            "a table level configuration by a principal granted only its DATABASE",
            "TABLE",
            Held::Granted {
                resource: on_database,
                permissions: &[DESCRIBE],
            },
            400,
        ),
        (
            "a database level configuration by a principal holding nothing",
            "DATABASE",
            Held::Nothing,
            400,
        ),
        (
            "a database level configuration by a principal granted that database",
            "DATABASE",
            Held::Granted {
                resource: on_database,
                permissions: &[DESCRIBE],
            },
            200,
        ),
        (
            "a database level configuration by a principal granted a table INSIDE it",
            "DATABASE",
            Held::Granted {
                resource: on_table,
                permissions: &[DESCRIBE],
            },
            200,
        ),
    ];

    for (case, level, held, expected) in &cases {
        // A fresh emulator per row: the governed catalog, the session that registers the
        // configuration, and the role its evaluations would assume.
        let governed = governed_catalog().await;
        given_evaluation_role(&governed.router).await;
        held.apply(&governed.router, case).await;

        let name = "governed-config";
        let request = configuration(
            name,
            level,
            Some(DATABASE),
            (*level == "TABLE").then_some(TABLE),
        );
        let (status, body) = glue_as(
            &governed.router,
            &governed.session_key,
            "CreateDataQualityEvaluationConfig",
            &request,
        )
        .await;
        assert_eq!(
            status, *expected,
            "case {case}: expected HTTP {expected}, got {status} with {body}"
        );
        if *expected == 400 {
            assert_eq!(
                error_code(&body),
                "AccessDeniedException",
                "case {case}: a create Lake Formation does not cover must be refused as \
                 unauthorized, got {body}"
            );
        }

        // What the store holds afterwards: the configuration only where the create was
        // served, and nothing at all where it was refused.
        let (read_status, read) = glue_as(
            &governed.router,
            &governed.session_key,
            "GetDataQualityEvaluationConfig",
            &json!({ "Name": name }),
        )
        .await;
        if *expected == 200 {
            assert_eq!(
                read_status, 200,
                "case {case}: the registered configuration must read back, got {read_status} \
                 with {read}"
            );
            assert_eq!(
                read.get("Level").and_then(Value::as_str),
                Some(*level),
                "case {case}: the stored configuration must carry the level it was registered \
                 at, got {read}"
            );
        } else {
            assert_eq!(
                read_status, 400,
                "case {case}: a refused create must store nothing, got {read_status} with {read}"
            );
            assert_eq!(
                error_code(&read),
                "EntityNotFoundException",
                "case {case}: a refused create must store nothing, got {read}"
            );
        }
    }
}

/// RULE: a `CATALOG`-level configuration names no one database or table of its own, so Lake
/// Formation has no such resource to decide it on and the create is served even for a
/// principal that holds nothing in the catalog.
#[tokio::test]
async fn a_catalog_level_configuration_names_no_governed_resource() {
    let case = "a catalog level configuration by a principal holding nothing";
    let governed = governed_catalog().await;
    given_evaluation_role(&governed.router).await;
    Held::Nothing.apply(&governed.router, case).await;

    let (status, body) = glue_as(
        &governed.router,
        &governed.session_key,
        "CreateDataQualityEvaluationConfig",
        &configuration("catalog-wide-config", "CATALOG", None, None),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: expected HTTP 200, got {status} with {body}"
    );
    assert_eq!(
        body.get("EvaluationRunMode").and_then(Value::as_str),
        Some("EVALUATION_CONFIG"),
        "case {case}: the create must report the EVALUATION_CONFIG run mode, got {body}"
    );
    // The Region the session signed for is the one the catalog was read in: the configuration
    // the create stored reads back through that same endpoint.
    let (status, read) = glue_as(
        &governed.router,
        &governed.session_key,
        "GetDataQualityEvaluationConfig",
        &json!({ "Name": "catalog-wide-config" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: the registered configuration must read back in {REGION}, got {status} \
         with {read}"
    );
}
