// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Glue data quality EVALUATION CONFIGURATION slice:
//! `CreateDataQualityEvaluationConfig`, the `GetDataQualityEvaluationConfig` that reads back
//! what it stored, the `UpdateDataQualityEvaluationConfig` that patches it, the
//! `ListDataQualityEvaluationConfigs` that pages over them and the
//! `DeleteDataQualityEvaluationConfig` that removes one.
//!
//! The rule under test: a configuration is a record of what the create described — its level,
//! the catalog, database or table in scope, the ruleset it evaluates with, when it evaluates
//! and the options a run uses — stored under a `Name` unique within the account, and every
//! reader answers that record, filling each member the create left out with the default its
//! documentation states. Every call goes over the wire through the shared [`crate::wire`]
//! harness, so what is asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The round-trip suite is a TABLE: its rows differ along what the rule generalises over —
//! the LEVEL the configuration applies to, whether its tables are selected by a pattern,
//! whether it evaluates with a DQDL ruleset or a built-in one, how many triggers it carries
//! and whether they come with a schedule window, and whether the create states the workers,
//! the timeout, the run options, the additional data sources and the tags or leaves each to
//! its default.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{assert_echoed, call, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// The run mode every answer about a configuration carries: "the evaluation run mode of the
/// configuration's results, which is EVALUATION_CONFIG"
/// (`smithy_query operation=CreateDataQualityEvaluationConfig`).
const EVALUATION_CONFIG: &str = "EVALUATION_CONFIG";

/// The members the service fills in for a create that states none of them, each from the
/// documentation of the member it defaults (`smithy_query
/// operation=CreateDataQualityEvaluationConfig`): "The default is ONCE" (`Triggers`), "The
/// default is SIMPLE" (`ManagedRulesetName`), "The default is 5" (`NumberOfWorkers`) and "The
/// default is 2,880 minutes" (`Timeout`).
const DEFAULT_TRIGGERS: [&str; 1] = ["ONCE"];
const DEFAULT_MANAGED_RULESET: &str = "SIMPLE";
const DEFAULT_WORKERS: i64 = 5;
const DEFAULT_TIMEOUT: i64 = 2_880;

/// The role every configuration here runs its evaluations as. No IAM is mounted beside Glue
/// in this suite, so nothing is known about the role and no create is refused for it; the
/// role's own trust is the subject of the crawler and session suites.
const ROLE: &str = "GlueDataQualityEvaluationRole";

/// The database and the table the rows put in scope. The catalog holds no such entities: a
/// configuration records the scope its evaluations apply to, which is the names themselves,
/// and the tables it covers are resolved when a run reads them.
const DATABASE: &str = "sales";
const TABLE: &str = "orders";

/// Create one configuration and return the response body.
async fn create(router: &MultiServiceRouter, body: &Value) -> Value {
    ok(router, "CreateDataQualityEvaluationConfig", body).await
}

/// The `GetDataQualityEvaluationConfig` response for `name`.
async fn get(router: &MultiServiceRouter, name: &str) -> Value {
    ok(
        router,
        "GetDataQualityEvaluationConfig",
        &json!({ "Name": name }),
    )
    .await
}

/// One page of `ListDataQualityEvaluationConfigs`.
async fn list(router: &MultiServiceRouter, body: &Value) -> Value {
    ok(router, "ListDataQualityEvaluationConfigs", body).await
}

/// The entries of a listing page, in the order the service returned them.
fn listed(page: &Value) -> Vec<Value> {
    page.get("DataQualityEvaluationConfigs")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("a listing must report its configurations, got {page}"))
        .clone()
}

/// A `DataSource` naming the Glue Data Catalog tables a configuration applies to.
fn data_source(database: Option<&str>, pattern: Option<&str>) -> Value {
    let mut tables = json!({ "CatalogId": ACCOUNT_ID });
    if let Some(database) = database {
        tables["DatabaseName"] = json!(database);
    }
    if let Some(pattern) = pattern {
        tables["TableNamePattern"] = json!(pattern);
    }
    json!({ "GlueTables": tables })
}

/// Register one DQDL ruleset, so a row that evaluates with its own ruleset names one this
/// account holds.
async fn given_ruleset(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateDataQualityRuleset",
        &json!({
            "Name": name,
            "Ruleset": "Rules = [ ColumnExists \"order_id\" ]",
        }),
    )
    .await;
}

// ---------------------------------------------------------------------------
// Create, then read back
// ---------------------------------------------------------------------------

/// RULE: what `CreateDataQualityEvaluationConfig` persists is what
/// `GetDataQualityEvaluationConfig` reports — every member the request carried comes back
/// unchanged, and every member it left out comes back as the default the service states for
/// it — and the entry `ListDataQualityEvaluationConfigs` reports for that configuration
/// agrees with the read, member for member.
#[tokio::test]
async fn created_evaluation_configurations_are_read_back_from_the_store() {
    let router = emulator();
    given_ruleset(&router, "orders-ruleset").await;

    let cases: Vec<(&str, Value)> = vec![
        (
            // The shape a lifecycle client sends: the required members alone.
            "required members only, at the table level",
            json!({
                "Name": "orders-table-config",
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
            }),
        ),
        (
            "a database level configuration selecting tables by pattern",
            json!({
                "Name": "sales-database-config",
                "Level": "DATABASE",
                "DataSource": data_source(Some(DATABASE), Some("orders_*")),
                "Role": ROLE,
                "ManagedRulesetName": "ADVANCED",
            }),
        ),
        (
            "a catalog level configuration covering every table",
            json!({
                "Name": "catalog-config",
                "Level": "CATALOG",
                "DataSource": data_source(None, None),
                "Role": ROLE,
                "NumberOfWorkers": 12,
                "Timeout": 60,
            }),
        ),
        (
            "a configuration evaluating with its own DQDL ruleset",
            json!({
                "Name": "ruleset-config",
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
                "RulesetName": "orders-ruleset",
            }),
        ),
        (
            "every trigger the model admits, with a schedule window",
            json!({
                "Name": "windowed-config",
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
                "Triggers": ["ONCE", "SCHEDULE", "METADATA_CHANGE"],
                "ScheduleExpression": "cron(0 6 * * ? *)",
                "StartAt": 1_767_225_600,
                "EndAt": 1_798_761_600,
            }),
        ),
        (
            "the run options and the additional data sources a run uses",
            json!({
                "Name": "run-options-config",
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
                "AdditionalRunOptions": {
                    "CloudWatchMetricsEnabled": true,
                    "ResultsS3Prefix": "s3://dq-results/orders/",
                    "CompositeRuleEvaluationMethod": "ROW",
                    "ObservationScope": "ALL",
                },
                "AdditionalDataSources": {
                    "reference": {
                        "GlueTable": { "DatabaseName": DATABASE, "TableName": "returns" },
                    },
                },
                "Timeout": 1,
            }),
        ),
        (
            "a client token and tags on the create",
            json!({
                "Name": "tagged-config",
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
                "Tags": { "owner": "data-governance" },
                "ClientToken": "9f1a2b3c-4d5e-6f70-8192-a3b4c5d6e7f8",
            }),
        ),
        (
            "a pre-processing query and connection on the tables in scope",
            json!({
                "Name": "preprocessed-config",
                "Level": "TABLE",
                "DataSource": {
                    "GlueTables": {
                        "CatalogId": ACCOUNT_ID,
                        "DatabaseName": DATABASE,
                        "TableNamePattern": TABLE,
                        "PreProcessingQuery": "SELECT * FROM {{DATABASE_NAME}}.{{TABLE_NAME}}",
                        "ConnectionName": "warehouse-connection",
                        "AdditionalOptions": { "pushDownPredicate": "year = 2026" },
                    },
                },
                "Role": ROLE,
            }),
        ),
    ];

    for (case, request) in &cases {
        let name = request["Name"].as_str().expect("the case carries a Name");

        // The create reports the name it stored and the run mode every configuration's
        // results carry.
        let created = create(&router, request).await;
        assert_eq!(
            created.get("Name").and_then(Value::as_str),
            Some(name),
            "case {case}: the create must report the stored name, got {created}"
        );
        assert_eq!(
            created.get("EvaluationRunMode").and_then(Value::as_str),
            Some(EVALUATION_CONFIG),
            "case {case}: the create must report the EVALUATION_CONFIG run mode, got {created}"
        );

        // Every member the request carried comes back from the store unchanged.
        let read = get(&router, name).await;
        let echoed = json!({
            "Name": name,
            "Level": request["Level"],
            "DataSource": request["DataSource"],
            "Role": ROLE,
            "RulesetName": request.get("RulesetName").cloned().unwrap_or(Value::Null),
            "ScheduleExpression": request
                .get("ScheduleExpression")
                .cloned()
                .unwrap_or(Value::Null),
            "StartAt": request.get("StartAt").cloned().unwrap_or(Value::Null),
            "EndAt": request.get("EndAt").cloned().unwrap_or(Value::Null),
            "AdditionalRunOptions": request
                .get("AdditionalRunOptions")
                .cloned()
                .unwrap_or(Value::Null),
            "AdditionalDataSources": request
                .get("AdditionalDataSources")
                .cloned()
                .unwrap_or(Value::Null),
        });
        assert_echoed(case, &echoed, &read);

        // ... and every member it left out comes back as the documented default.
        let expected_triggers: Vec<String> = request
            .get("Triggers")
            .and_then(Value::as_array)
            .map(|triggers| {
                triggers
                    .iter()
                    .map(|trigger| trigger.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_else(|| DEFAULT_TRIGGERS.iter().map(|at| at.to_string()).collect());
        let triggers: Vec<String> = read["Triggers"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: a read must report the triggers, got {read}"))
            .iter()
            .map(|trigger| trigger.as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            triggers, expected_triggers,
            "case {case}: expected the triggers {expected_triggers:?}, got {triggers:?}"
        );

        // A configuration evaluating with its own DQDL ruleset carries NO built-in one:
        // "specify either RulesetName or ManagedRulesetName, not both".
        let expected_managed = match (request.get("RulesetName"), request.get("ManagedRulesetName"))
        {
            (_, Some(managed)) => managed.as_str().map(str::to_string),
            (Some(_), None) => None,
            (None, None) => Some(DEFAULT_MANAGED_RULESET.to_string()),
        };
        assert_eq!(
            read.get("ManagedRulesetName")
                .and_then(Value::as_str)
                .map(str::to_string),
            expected_managed,
            "case {case}: expected the managed ruleset {expected_managed:?}, got {read}"
        );

        let expected_workers = request
            .get("NumberOfWorkers")
            .and_then(Value::as_i64)
            .unwrap_or(DEFAULT_WORKERS);
        assert_eq!(
            read.get("NumberOfWorkers").and_then(Value::as_i64),
            Some(expected_workers),
            "case {case}: expected {expected_workers} workers, got {read}"
        );
        let expected_timeout = request
            .get("Timeout")
            .and_then(Value::as_i64)
            .unwrap_or(DEFAULT_TIMEOUT);
        assert_eq!(
            read.get("Timeout").and_then(Value::as_i64),
            Some(expected_timeout),
            "case {case}: expected a timeout of {expected_timeout} minutes, got {read}"
        );
        // A configuration the create just registered is not paused, and its results carry the
        // configuration's own run mode.
        assert_eq!(
            read.get("PauseRuns").and_then(Value::as_bool),
            Some(false),
            "case {case}: a created configuration must report that it is not paused, got {read}"
        );
        assert_eq!(
            read.get("EvaluationRunMode").and_then(Value::as_str),
            Some(EVALUATION_CONFIG),
            "case {case}: a read must report the EVALUATION_CONFIG run mode, got {read}"
        );
        // Both instants are the store's own and the create has not been updated since, so
        // they are the same instant.
        let created_on = read.get("CreatedOn").and_then(Value::as_f64);
        assert!(
            created_on.is_some(),
            "case {case}: a read must report when the configuration was created, got {read}"
        );
        assert_eq!(
            read.get("LastModifiedOn").and_then(Value::as_f64),
            created_on,
            "case {case}: an unmodified configuration was last modified when it was created, \
             got {read}"
        );

        // The listing reports the very same record: every member the list entry carries is
        // the one the read answered.
        let page = list(&router, &json!({})).await;
        let entry = listed(&page)
            .into_iter()
            .find(|entry| entry.get("Name").and_then(Value::as_str) == Some(name))
            .unwrap_or_else(|| panic!("case {case}: the listing must carry {name}, got {page}"));
        for member in [
            "Name",
            "EvaluationRunMode",
            "CreatedOn",
            "LastModifiedOn",
            "Level",
            "RulesetName",
            "ManagedRulesetName",
            "PauseRuns",
        ] {
            assert_eq!(
                entry.get(member),
                read.get(member),
                "case {case}: the listing and the read must agree about {member}, got {entry} \
                 against {read}"
            );
        }
        assert_eq!(
            entry["DataSource"]["GlueTables"]["CatalogId"],
            read["DataSource"]["GlueTables"]["CatalogId"],
            "case {case}: the listing must name the catalog the read names, got {entry}"
        );
        assert_eq!(
            entry["DataSource"]["GlueTables"]["TableNamePattern"],
            read["DataSource"]["GlueTables"]["TableNamePattern"],
            "case {case}: the listing must name the tables the read names, got {entry}"
        );
    }
}

// ---------------------------------------------------------------------------
// Idempotency
// ---------------------------------------------------------------------------

/// RULE: a `ClientToken` is "a unique, case-sensitive identifier that you provide to ensure
/// the operation completes no more than one time" — so a create resubmitting the token its
/// configuration was created with, and the same configuration, is answered with the stored
/// record and writes nothing, while a create that reuses the token for a different
/// configuration is refused `IdempotentParameterMismatchException` and a create that asks for
/// a taken name without it is refused `AlreadyExistsException`. The refused creates leave the
/// stored configuration exactly as it was.
#[tokio::test]
async fn a_repeated_client_token_has_no_second_effect() {
    let router = emulator();
    let name = "idempotent-config";
    let token = "f2a1-0c4b-idempotency-token";
    let request = json!({
        "Name": name,
        "Level": "TABLE",
        "DataSource": data_source(Some(DATABASE), Some(TABLE)),
        "Role": ROLE,
        "Triggers": ["SCHEDULE"],
        "ScheduleExpression": "cron(0 6 * * ? *)",
        "ClientToken": token,
    });

    create(&router, &request).await;
    let first = get(&router, name).await;

    // The SAME create arriving again writes nothing: the answer names the stored
    // configuration and neither its definition nor its last-modified instant moves.
    let repeat = create(&router, &request).await;
    assert_eq!(
        repeat.get("Name").and_then(Value::as_str),
        Some(name),
        "a repeat create must answer the stored configuration, got {repeat}"
    );
    let after_repeat = get(&router, name).await;
    assert_eq!(
        after_repeat, first,
        "a repeat create must leave the stored configuration unchanged; expected {first}, got \
         {after_repeat}"
    );

    // The rows a refused create is driven with: each describes a configuration other than the
    // stored one, or asks for its name without the token at all.
    let refusals: Vec<(&str, Value, &str)> = vec![
        (
            "the token reused with another schedule",
            json!({
                "Name": name,
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
                "Triggers": ["SCHEDULE"],
                "ScheduleExpression": "cron(0 12 * * ? *)",
                "ClientToken": token,
            }),
            "IdempotentParameterMismatchException",
        ),
        (
            "the token reused with another level and data source",
            json!({
                "Name": name,
                "Level": "DATABASE",
                "DataSource": data_source(Some(DATABASE), None),
                "Role": ROLE,
                "Triggers": ["SCHEDULE"],
                "ScheduleExpression": "cron(0 6 * * ? *)",
                "ClientToken": token,
            }),
            "IdempotentParameterMismatchException",
        ),
        (
            "the token reused for a configuration of another name",
            json!({
                "Name": "second-config",
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
                "ClientToken": token,
            }),
            "IdempotentParameterMismatchException",
        ),
        (
            "the taken name with no token at all",
            json!({
                "Name": name,
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
            }),
            "AlreadyExistsException",
        ),
        (
            "the taken name with another token",
            json!({
                "Name": name,
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
                "ClientToken": "another-token",
            }),
            "AlreadyExistsException",
        ),
    ];

    for (case, request, expected) in &refusals {
        let (status, body) = call(&router, "CreateDataQualityEvaluationConfig", request).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            &error_code(&body),
            expected,
            "case {case}: expected {expected}, got {body}"
        );
        // Nothing was written: the stored configuration is the one the first create left ...
        let after = get(&router, name).await;
        assert_eq!(
            after, first,
            "case {case}: a refused create must leave the store as it was; expected {first}, \
             got {after}"
        );
        // ... and no record appeared under the name a refused create asked for.
        let asked_for = request["Name"].as_str().unwrap_or(name);
        if asked_for != name {
            let (status, body) = call(
                &router,
                "GetDataQualityEvaluationConfig",
                &json!({ "Name": asked_for }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case}: nothing may be stored under {asked_for}, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "EntityNotFoundException",
                "case {case}: nothing may be stored under {asked_for}, got {body}"
            );
        }
    }
    let page = list(&router, &json!({})).await;
    assert_eq!(
        listed(&page).len(),
        1,
        "the refused creates must have added no configuration, got {page}"
    );
}

// ---------------------------------------------------------------------------
// Refusals of a configuration the service cannot hold
// ---------------------------------------------------------------------------

/// RULE: a create whose description of a configuration cannot hold together is refused and
/// nothing is stored — a request naming both a DQDL ruleset and a built-in one ("specify
/// either RulesetName or ManagedRulesetName, not both"), one triggering on a SCHEDULE without
/// the expression that schedule is, and one naming a ruleset this account does not hold.
#[tokio::test]
async fn a_configuration_that_cannot_hold_together_is_refused() {
    let router = emulator();
    given_ruleset(&router, "held-ruleset").await;

    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "both a DQDL ruleset and a built-in one",
            json!({
                "Name": "two-rulesets",
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
                "RulesetName": "held-ruleset",
                "ManagedRulesetName": "SIMPLE",
            }),
            "InvalidInputException",
        ),
        (
            "a SCHEDULE trigger with no schedule expression",
            json!({
                "Name": "scheduleless",
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
                "Triggers": ["SCHEDULE"],
            }),
            "InvalidInputException",
        ),
        (
            "a SCHEDULE trigger beside another, still with no expression",
            json!({
                "Name": "scheduleless-pair",
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
                "Triggers": ["ONCE", "SCHEDULE"],
            }),
            "InvalidInputException",
        ),
        (
            "a ruleset this account does not hold",
            json!({
                "Name": "absent-ruleset",
                "Level": "TABLE",
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
                "RulesetName": "no-such-ruleset",
            }),
            "EntityNotFoundException",
        ),
    ];

    for (case, request, expected) in &cases {
        let (status, body) = call(&router, "CreateDataQualityEvaluationConfig", request).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            &error_code(&body),
            expected,
            "case {case}: expected {expected}, got {body}"
        );
        assert!(
            !error_message(&body).is_empty(),
            "case {case}: a refusal must say what was wrong, got {body}"
        );
        // Nothing was stored for the refused name.
        let name = request["Name"].as_str().expect("the case carries a Name");
        let (status, body) = call(
            &router,
            "GetDataQualityEvaluationConfig",
            &json!({ "Name": name }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: a refused create must store nothing under {name}, got {status} with \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            "EntityNotFoundException",
            "case {case}: a refused create must store nothing under {name}, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// Update
// ---------------------------------------------------------------------------

/// RULE: `UpdateDataQualityEvaluationConfig` is a PATCH over the stored configuration — every
/// member it carries replaces the stored one, every member it omits is preserved, and the two
/// rulesets stay exclusive — and both readers answer the patched record afterwards.
#[tokio::test]
async fn an_update_patches_the_stored_configuration() {
    let router = emulator();
    given_ruleset(&router, "patched-ruleset").await;
    let name = "patched-config";
    create(
        &router,
        &json!({
            "Name": name,
            "Level": "TABLE",
            "DataSource": data_source(Some(DATABASE), Some(TABLE)),
            "Role": ROLE,
            "NumberOfWorkers": 7,
        }),
    )
    .await;

    // Each row patches ONE part of the configuration and asserts both what it changed and
    // what it left alone.
    let updated = ok(
        &router,
        "UpdateDataQualityEvaluationConfig",
        &json!({
            "Name": name,
            "Triggers": ["SCHEDULE"],
            "ScheduleExpression": "cron(0 6 * * ? *)",
            "PauseRuns": true,
        }),
    )
    .await;
    assert_eq!(
        updated.get("PauseRuns").and_then(Value::as_bool),
        Some(true),
        "the update must report the configuration it wrote, got {updated}"
    );
    let read = get(&router, name).await;
    assert_eq!(
        read, updated,
        "a read must answer the record the update wrote; expected {updated}, got {read}"
    );
    assert_eq!(
        read.get("NumberOfWorkers").and_then(Value::as_i64),
        Some(7),
        "a member the update omitted must be preserved, got {read}"
    );
    assert_eq!(
        read.get("Level").and_then(Value::as_str),
        Some("TABLE"),
        "the level is not the update's to change, got {read}"
    );

    // Naming a DQDL ruleset clears the built-in one: a configuration never reports two
    // rulesets it would have to evaluate with.
    let updated = ok(
        &router,
        "UpdateDataQualityEvaluationConfig",
        &json!({ "Name": name, "RulesetName": "patched-ruleset" }),
    )
    .await;
    assert_eq!(
        updated.get("RulesetName").and_then(Value::as_str),
        Some("patched-ruleset"),
        "the update must report the ruleset it wrote, got {updated}"
    );
    assert!(
        updated.get("ManagedRulesetName").is_none_or(Value::is_null),
        "a configuration evaluating with its own ruleset reports no built-in one, got {updated}"
    );
    // The listing agrees with the read about the patched record.
    let page = list(&router, &json!({})).await;
    let entry = listed(&page)
        .into_iter()
        .find(|entry| entry.get("Name").and_then(Value::as_str) == Some(name))
        .unwrap_or_else(|| panic!("the listing must carry {name}, got {page}"));
    let read = get(&router, name).await;
    assert_eq!(
        entry.get("RulesetName"),
        read.get("RulesetName"),
        "the listing and the read must agree about the ruleset, got {entry} against {read}"
    );
    assert_eq!(
        entry.get("PauseRuns"),
        read.get("PauseRuns"),
        "the listing and the read must agree about PauseRuns, got {entry} against {read}"
    );

    // An update of a name this account holds no configuration under writes nothing.
    let (status, body) = call(
        &router,
        "UpdateDataQualityEvaluationConfig",
        &json!({ "Name": "no-such-config", "PauseRuns": true }),
    )
    .await;
    assert_eq!(
        status, 400,
        "an update of an absent configuration must be refused, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "EntityNotFoundException",
        "an update of an absent configuration must miss, got {body}"
    );
}

// ---------------------------------------------------------------------------
// Delete
// ---------------------------------------------------------------------------

/// RULE: a deleted configuration is gone — every later read of its name misses with
/// `EntityNotFoundException`, the listing no longer carries it, a second delete of that name
/// misses too, and the name is free for another create.
#[tokio::test]
async fn a_deleted_configuration_is_not_found_and_its_name_is_reusable() {
    let router = emulator();
    let name = "deleted-config";
    let request = json!({
        "Name": name,
        "Level": "TABLE",
        "DataSource": data_source(Some(DATABASE), Some(TABLE)),
        "Role": ROLE,
    });
    create(&router, &request).await;

    ok(
        &router,
        "DeleteDataQualityEvaluationConfig",
        &json!({ "Name": name }),
    )
    .await;

    for case in ["the read after the delete", "the second delete"] {
        let operation = if case == "the read after the delete" {
            "GetDataQualityEvaluationConfig"
        } else {
            "DeleteDataQualityEvaluationConfig"
        };
        let (status, body) = call(&router, operation, &json!({ "Name": name })).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "EntityNotFoundException",
            "case {case}: expected the configuration to be gone, got {body}"
        );
    }
    let page = list(&router, &json!({})).await;
    assert!(
        listed(&page).is_empty(),
        "a deleted configuration must leave the listing, got {page}"
    );

    // The name is free again, and the configuration created under it is a NEW record.
    create(&router, &request).await;
    let read = get(&router, name).await;
    assert_eq!(
        read.get("Name").and_then(Value::as_str),
        Some(name),
        "the name must be reusable after the delete, got {read}"
    );
}

// ---------------------------------------------------------------------------
// Listing
// ---------------------------------------------------------------------------

/// RULE: `ListDataQualityEvaluationConfigs` pages over the configurations of the account in
/// one deterministic order, so walking it one entry at a time yields exactly the unpaged
/// listing and the last page carries no token; `Level` narrows the listing to the
/// configurations registered at that level.
#[tokio::test]
async fn single_item_pages_cover_the_unpaged_listing() {
    let router = emulator();
    // Three configurations, at two levels, so the walk crosses pages and the filter has
    // something to leave out.
    let staged: [(&str, &str, Value); 3] = [
        ("alpha-config", "TABLE", data_source(Some(DATABASE), Some(TABLE))),
        ("beta-config", "DATABASE", data_source(Some(DATABASE), None)),
        ("gamma-config", "TABLE", data_source(Some(DATABASE), Some("orders_*"))),
    ];
    for (name, level, source) in &staged {
        create(
            &router,
            &json!({
                "Name": name,
                "Level": level,
                "DataSource": source,
                "Role": ROLE,
            }),
        )
        .await;
    }

    let unpaged = listed(&list(&router, &json!({})).await);
    let names: Vec<&str> = unpaged
        .iter()
        .filter_map(|entry| entry.get("Name").and_then(Value::as_str))
        .collect();
    assert_eq!(
        names,
        vec!["alpha-config", "beta-config", "gamma-config"],
        "the unpaged listing must carry every configuration in one order, got {names:?}"
    );

    // One entry per page: the walk covers the unpaged listing exactly, and the page past the
    // last entry carries no token.
    let mut walked: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..=staged.len() {
        let mut request = json!({ "MaxResults": 1 });
        if let Some(cursor) = token.as_ref() {
            request["NextToken"] = json!(cursor);
        }
        let page = list(&router, &request).await;
        let entries = listed(&page);
        assert!(
            entries.len() <= 1,
            "a page of one must carry at most one entry, got {page}"
        );
        walked.extend(entries);
        token = page
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert!(
        token.is_none(),
        "the walk must end without a token, got {token:?}"
    );
    assert_eq!(
        walked, unpaged,
        "single item pages must cover the unpaged listing; expected {unpaged:?}, got {walked:?}"
    );

    // "Lists only the configurations that apply to this level".
    for (level, expected) in [
        ("TABLE", vec!["alpha-config", "gamma-config"]),
        ("DATABASE", vec!["beta-config"]),
        ("CATALOG", Vec::new()),
    ] {
        let page = list(&router, &json!({ "Level": level })).await;
        let names: Vec<String> = listed(&page)
            .iter()
            .filter_map(|entry| entry.get("Name").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        assert_eq!(
            names, expected,
            "case {level}: expected the configurations {expected:?} at that level, got {names:?}"
        );
    }
}

/// RULE: a `NextToken` is an opaque handle this store ISSUED for one position of one
/// listing, so a value it did not issue — a configuration name, a forged handle, a handle
/// issued for a listing at another level — names no position and is refused with
/// `InvalidInputException` rather than resolved against a name that happens to sort
/// somewhere.
#[tokio::test]
async fn a_pagination_token_this_store_did_not_issue_is_refused() {
    let router = emulator();
    for (name, level) in [("alpha-config", "TABLE"), ("beta-config", "DATABASE")] {
        create(
            &router,
            &json!({
                "Name": name,
                "Level": level,
                "DataSource": data_source(Some(DATABASE), Some(TABLE)),
                "Role": ROLE,
            }),
        )
        .await;
    }

    // The handle the unfiltered listing issues for its first page, which is a position of
    // THAT enumeration and of no other.
    let issued = list(&router, &json!({ "MaxResults": 1 })).await;
    let issued_token = issued
        .get("NextToken")
        .and_then(Value::as_str)
        .expect("a listing with more results must hand back a token")
        .to_string();

    // The rows: values a client could assemble or carry over from elsewhere, each of which
    // this store never issued for THIS listing.
    let cases: Vec<(&str, Value)> = vec![
        (
            "a configuration name, the cursor a plain-name token would be",
            json!({ "NextToken": "alpha-config" }),
        ),
        ("a value that is no handle at all", json!({ "NextToken": "!!!!" })),
        (
            "an issued handle with its last character dropped",
            json!({ "NextToken": issued_token[..issued_token.len() - 1] }),
        ),
        (
            "a handle issued for the unfiltered listing, replayed under a level",
            json!({ "NextToken": issued_token, "Level": "TABLE" }),
        ),
    ];
    for (case, request) in &cases {
        let (status, body) = call(&router, "ListDataQualityEvaluationConfigs", request).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {case}: a token this store did not issue must be refused, got {body}"
        );
    }

    // The handle the store DID issue still names its position, so the refusals above are
    // about the token and not about the listing.
    let resumed = list(
        &router,
        &json!({ "MaxResults": 1, "NextToken": issued_token }),
    )
    .await;
    let names: Vec<String> = listed(&resumed)
        .iter()
        .filter_map(|entry| entry.get("Name").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    assert_eq!(
        names,
        vec!["beta-config".to_string()],
        "the issued handle must resume after the first page, got {names:?}"
    );
}
