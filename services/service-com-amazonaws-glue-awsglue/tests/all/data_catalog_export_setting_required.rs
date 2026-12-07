// SPDX-License-Identifier: CC0-1.0

//! The export SETTING `PutDataCatalogExportConfiguration` will not write a configuration
//! without.
//!
//! RULE: the write states an export setting — the catalog-wide `ExportSetting`, or the one an
//! export (`Assets`, `Lineage`, `DataQuality`) carries at `S3TablesExport` — and a request that
//! states none of them configures nothing, so it is refused with the operation's modelled
//! `InvalidInputException` (HTTP 400) carrying the requirement this API states for that
//! setting, and nothing is stored. A request that states at least one setting is served and
//! stores it: a catalog-wide setting sets every export of the catalog, and an export whose own
//! setting the request also states takes that one. A setting outside the value set
//! `ExportSetting` declares is refused with the constraint clause naming that set, at the
//! member path the request sent it at.
//!
//! The members are from `smithy_query(query="operation",
//! operation="PutDataCatalogExportConfiguration")` (`Assets` -> `AssetsExport`, `Lineage` ->
//! `LineageExport`, `DataQuality` -> `DataQualityExport`, each a structure whose
//! `S3TablesExport` targets the `ExportSetting` enum, plus `S3TablesConfiguration` and
//! `ClientToken`) and from this crate's overlay model for the catalog-wide `ExportSetting`
//! (`smithy-model/LOCAL-ADDITIONS.md`); the operation declares `InvalidInputException`, and
//! the sentences are recorded behaviour.
//!
//! The rows differ along what the rule generalises over: HOW a request comes to state no
//! setting — nothing at all, a client token alone, an export structure carrying no setting,
//! two of them carrying none, all three carrying none, and the S3 Tables configuration alone —
//! along WHICH member states the setting and WHICH published value it asks for, and along
//! which member a value outside the published set is sent at.
//!
//! Every Glue call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Map, Value};

use crate::data_catalog_export_configuration::emulator_with_s3_tables;
use crate::wire::{call, error_code, error_message, ok};

/// The whole `Message` the refusal carries: the requirement this API states for the setting,
/// inside the JSON object this operation carries every refusal of its input in. Written out
/// here rather than read from the crate, so this suite pins both the sentence and the document
/// it travels in.
const EXPORT_SETTING_REQUIRED: &str = "{\"Message\":\"ExportSetting is required.\"}";

/// The three exports a configuration carries, under the member each is written through.
const EXPORTS: [&str; 3] = ["Assets", "Lineage", "DataQuality"];

/// The published values of the modelled `ExportSetting` enum
/// (`smithy_query(query="shape", shape="ExportSetting")`).
const PUBLISHED_SETTINGS: [&str; 2] = ["ENABLED", "DISABLED"];

/// The requests that state no export setting at all.
fn states_no_setting() -> Vec<(&'static str, Value)> {
    vec![
        ("nothing at all", json!({})),
        ("a client token alone", json!({ "ClientToken": "a-retry-token" })),
        (
            "an export structure carrying no setting",
            json!({ "Assets": {} }),
        ),
        (
            "two export structures carrying no setting",
            json!({ "Lineage": {}, "DataQuality": {} }),
        ),
        (
            "all three export structures carrying no setting",
            json!({ "Assets": {}, "Lineage": {}, "DataQuality": {} }),
        ),
        (
            "the S3 Tables configuration alone",
            json!({
                "S3TablesConfiguration": {
                    "EncryptionConfiguration": { "SseAlgorithm": "AES256" },
                },
            }),
        ),
    ]
}

/// The setting a read reports for one export.
fn setting_of(document: &Value, export: &str) -> Value {
    document[export]["S3TablesExport"].clone()
}

/// The write request that states `setting` for `export` and names nothing else.
fn put_one(export: &str, setting: &str) -> Value {
    let mut request = Map::new();
    request.insert(
        export.to_string(),
        json!({ "S3TablesExport": setting }),
    );
    Value::Object(request)
}

/// A write that states no export setting is refused with the requirement, and configures
/// nothing: every export is still reported off afterwards.
#[tokio::test]
async fn a_write_that_states_no_export_setting_is_refused() {
    for (case, request) in states_no_setting() {
        let (router, _engine) = emulator_with_s3_tables();

        let (status, body) = call(&router, "PutDataCatalogExportConfiguration", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the write must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            EXPORT_SETTING_REQUIRED,
            "case {case:?}: expected {EXPORT_SETTING_REQUIRED:?}, got {:?}",
            error_message(&body)
        );

        // Nothing was configured: the read reports every export off, which is what a catalog
        // no write has configured reports.
        let read = ok(&router, "GetDataCatalogExportConfiguration", &json!({})).await;
        for export in EXPORTS {
            assert_eq!(
                setting_of(&read, export),
                json!("DISABLED"),
                "case {case:?}: a refused write must configure nothing, got {read}"
            );
        }
    }
}

/// A write that states one export's setting is served, whichever export states it and
/// whichever published value it asks for, and the read reports what it stored — so the refusal
/// above is about the setting being absent and not about the request shape.
#[tokio::test]
async fn a_write_that_states_one_export_setting_is_served() {
    for export in EXPORTS {
        for setting in PUBLISHED_SETTINGS {
            let (router, _engine) = emulator_with_s3_tables();
            let case = format!("{export} asked {setting}");

            let written = ok(
                &router,
                "PutDataCatalogExportConfiguration",
                &put_one(export, setting),
            )
            .await;
            assert_eq!(
                setting_of(&written, export),
                json!(setting),
                "case {case:?}: the write must report the setting it stored, got {written}"
            );

            let read = ok(&router, "GetDataCatalogExportConfiguration", &json!({})).await;
            assert_eq!(
                setting_of(&read, export),
                json!(setting),
                "case {case:?}: the read must report what the write stored, got {read}"
            );
        }
    }
}

/// A write that states a setting for one export and carries another export's structure with no
/// setting in it is served: the requirement is that the request states a setting at all, not
/// that every export it names states one.
#[tokio::test]
async fn one_setting_is_enough_beside_an_export_that_states_none() {
    let (router, _engine) = emulator_with_s3_tables();

    let written = ok(
        &router,
        "PutDataCatalogExportConfiguration",
        &json!({ "Assets": { "S3TablesExport": "DISABLED" }, "Lineage": {} }),
    )
    .await;
    assert_eq!(
        setting_of(&written, "Assets"),
        json!("DISABLED"),
        "the write must report the setting it stored, got {written}"
    );
    let read = ok(&router, "GetDataCatalogExportConfiguration", &json!({})).await;
    for export in EXPORTS {
        assert_eq!(
            setting_of(&read, export),
            json!("DISABLED"),
            "the export the write left unnamed stays where it stood, got {read}"
        );
    }
}

/// The CATALOG-WIDE setting is the setting of every export of the catalog, and an export whose
/// own setting the same write states takes that one.
#[tokio::test]
async fn the_catalog_wide_setting_sets_every_export() {
    for setting in PUBLISHED_SETTINGS {
        let (router, _engine) = emulator_with_s3_tables();
        let case = format!("the catalog asked {setting}");

        ok(
            &router,
            "PutDataCatalogExportConfiguration",
            &json!({ "ExportSetting": setting }),
        )
        .await;
        let read = ok(&router, "GetDataCatalogExportConfiguration", &json!({})).await;
        for export in EXPORTS {
            assert_eq!(
                setting_of(&read, export),
                json!(setting),
                "case {case:?}: {export} must carry the catalog's own setting, got {read}"
            );
        }
    }

    // The per-export member states that export's own setting, which the catalog-wide value
    // does not override.
    let (router, _engine) = emulator_with_s3_tables();
    ok(
        &router,
        "PutDataCatalogExportConfiguration",
        &json!({ "ExportSetting": "ENABLED", "Lineage": { "S3TablesExport": "DISABLED" } }),
    )
    .await;
    let read = ok(&router, "GetDataCatalogExportConfiguration", &json!({})).await;
    for (export, expected) in [
        ("Assets", "ENABLED"),
        ("Lineage", "DISABLED"),
        ("DataQuality", "ENABLED"),
    ] {
        assert_eq!(
            setting_of(&read, export),
            json!(expected),
            "case the export that states its own setting: {export} must report {expected}, got \
             {read}"
        );
    }
}

/// A setting outside the value set `ExportSetting` declares is refused with the constraint
/// clause naming that set, at the member path the request sent it at — the catalog-wide member
/// and each per-export member alike, and inside the JSON object this operation carries every
/// refusal of its input in.
#[tokio::test]
async fn a_setting_outside_the_published_set_is_refused_with_the_value_set() {
    let (router, _engine) = emulator_with_s3_tables();

    // (case, the request, the member path the clause names)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "the catalog-wide setting",
            json!({ "ExportSetting": "ON" }),
            "exportSetting",
        ),
        (
            "the catalog-wide setting in the wrong case",
            json!({ "ExportSetting": "enabled" }),
            "exportSetting",
        ),
        (
            "the asset metadata export's own setting",
            json!({ "Assets": { "S3TablesExport": "MAYBE" } }),
            "assets.s3TablesExport",
        ),
        (
            "the lineage export's own setting",
            json!({ "Lineage": { "S3TablesExport": "" } }),
            "lineage.s3TablesExport",
        ),
    ];

    for (case, request, member_path) in &rows {
        let (status, body) = call(&router, "PutDataCatalogExportConfiguration", request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a setting outside the set must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        // The clause states the member and the set it had to come from, and withholds the
        // value the request sent, which is how this surface's recorded clauses read.
        let expected = json!({
            "Message": format!(
                "1 validation error detected: Value at '{member_path}' failed to satisfy \
                 constraint: Member must satisfy enum value set: [ENABLED, DISABLED]"
            ),
        })
        .to_string();
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&body)
        );
    }

    // None of them configured anything.
    let read = ok(&router, "GetDataCatalogExportConfiguration", &json!({})).await;
    for export in EXPORTS {
        assert_eq!(
            setting_of(&read, export),
            json!("DISABLED"),
            "a refused write must configure nothing, got {read}"
        );
    }
}
