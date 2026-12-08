// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the member names `PutDataCatalogExportConfiguration` carries its
//! export directive under.
//!
//! The rule under test: the export switch and the encryption directive a write asks for are
//! read from the member names the service BINDS for them — the flat `ExportSetting` and
//! `EncryptionConfiguration` beside the nested `Assets$S3TablesExport` and
//! `S3TablesConfiguration$EncryptionConfiguration` the on-disk model declares — so a write
//! carrying either spelling turns the export on, brings the export's table bucket into
//! existence in S3 Tables under the encryption it asked for, and is compared with that
//! bucket's own encryption: a later write naming an encryption the bucket does not use is
//! refused with the modelled `ConflictException` (HTTP 400) and stores nothing, while one
//! naming the encryption already in force is served.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: WHICH member
//! name the directive is carried under (flat, modelled-nested, both), which published
//! `SseAlgorithm` it names and whether a key comes with it, and which published
//! `ExportSetting` the switch asks for. The REQUIREMENT the setting itself is held to, and the
//! refusal of a value outside its published set, are pinned by
//! `tests/all/data_catalog_export_setting_required.rs`.
//!
//! Every Glue call goes over the wire through the shared [`crate::wire`] harness and every S3
//! Tables call over that service's own restJson1 route, so what is asserted is HTTP behaviour
//! and not a direct call into a handler.

use serde_json::{json, Map, Value};
use service_com_amazonaws_glue_awsglue::state::EXPORT_TABLE_BUCKET_NAME;

// The two services on one engine, the export bucket's ARN, that bucket's own encryption read,
// the published algorithms, the two keys, the encryption body and the configuration read all
// come from the sibling suite that already owns them, so neither suite can drift from the
// other's idea of what the surface is driven with.
use crate::data_catalog_export_configuration::{
    bucket_arn, emulator_with_s3_tables, encryption, get_configuration,
    get_table_bucket_encryption, KMS_KEY_ARN, OTHER_KMS_KEY_ARN, PUBLISHED_SSE_ALGORITHMS,
};
use crate::wire::{call, error_code, error_message, ok};

/// The published values of the modelled `ExportSetting` enum, which are the values the flat
/// switch admits as well — it is the same directive under another member name.
///
/// Source: `smithy_query(query="shape", shape="ExportSetting")`.
const PUBLISHED_EXPORT_SETTINGS: [&str; 2] = ["ENABLED", "DISABLED"];

/// How a write SPELLS the one directive it carries.
#[derive(Clone, Copy)]
enum Spelling {
    /// The flat `ExportSetting` and `EncryptionConfiguration` members the service binds.
    Flat,
    /// The nested `Assets$S3TablesExport` and `S3TablesConfiguration$EncryptionConfiguration`
    /// the on-disk model declares.
    Modelled,
    /// Both at once, which is one directive stated twice and not two directives.
    Both,
}

/// The `PutDataCatalogExportConfiguration` body carrying `setting` and `encryption` under the
/// member names `spelling` names.
fn put_body(spelling: Spelling, setting: &str, encryption: Option<&Value>) -> Value {
    let mut request = Map::new();
    match spelling {
        Spelling::Flat => {
            request.insert("ExportSetting".to_string(), json!(setting));
        }
        Spelling::Modelled => {
            request.insert("Assets".to_string(), json!({ "S3TablesExport": setting }));
        }
        Spelling::Both => {
            request.insert("ExportSetting".to_string(), json!(setting));
            request.insert("Assets".to_string(), json!({ "S3TablesExport": setting }));
        }
    }
    if let Some(configuration) = encryption {
        match spelling {
            Spelling::Flat => {
                request.insert(
                    "EncryptionConfiguration".to_string(),
                    configuration.clone(),
                );
            }
            Spelling::Modelled => {
                request.insert(
                    "S3TablesConfiguration".to_string(),
                    json!({ "EncryptionConfiguration": configuration.clone() }),
                );
            }
            Spelling::Both => {
                request.insert(
                    "EncryptionConfiguration".to_string(),
                    configuration.clone(),
                );
                request.insert(
                    "S3TablesConfiguration".to_string(),
                    json!({ "EncryptionConfiguration": configuration.clone() }),
                );
            }
        }
    }
    Value::Object(request)
}

/// The rows every suite below spans: the three spellings, named.
fn spellings() -> [(&'static str, Spelling); 3] {
    [
        ("the flat members the service binds", Spelling::Flat),
        ("the members the model declares", Spelling::Modelled),
        ("both member names at once", Spelling::Both),
    ]
}

/// RULE: a write carrying its switch and its encryption under EITHER member name turns the
/// asset metadata export on, stores the encryption it asked for, and creates the export's
/// table bucket in the service that owns it under that encryption.
#[tokio::test]
async fn a_write_under_either_member_name_enables_the_export_and_its_bucket() {
    for (case, spelling) in spellings() {
        for algorithm in PUBLISHED_SSE_ALGORITHMS {
            let key = (algorithm == "aws:kms").then_some(KMS_KEY_ARN);
            let case = format!("{case}, with {algorithm}");
            let (router, _engine) = emulator_with_s3_tables();

            let written = ok(
                &router,
                "PutDataCatalogExportConfiguration",
                &put_body(spelling, "ENABLED", Some(&encryption(algorithm, key))),
            )
            .await;
            assert_eq!(
                written["Assets"]["S3TablesExport"],
                json!("ENABLED"),
                "case {case}: the write must report the export it turned on, got {written}"
            );
            assert_eq!(
                written["S3TablesConfiguration"]["EncryptionConfiguration"]["SseAlgorithm"],
                json!(algorithm),
                "case {case}: the write must report the encryption it stored, got {written}"
            );

            let read = get_configuration(&router).await;
            assert_eq!(
                read["ExportSetting"],
                json!("ENABLED"),
                "case {case}: the read must report the export as on, got {read}"
            );
            assert_eq!(
                read["S3TablesConfiguration"]["EncryptionConfiguration"]["SseAlgorithm"],
                json!(algorithm),
                "case {case}: the read must report the stored encryption, got {read}"
            );
            // The read reports the encryption flat beside the structure the model nests it
            // in, from the one stored value, exactly as it reports each family's setting
            // twice.
            assert_eq!(
                read["EncryptionConfiguration"],
                read["S3TablesConfiguration"]["EncryptionConfiguration"],
                "case {case}: both spellings of the encryption must report one value, got \
                 {read}"
            );

            // The bucket is an S3 Tables resource, so whether it exists and what protects it
            // is answered by the service that owns it.
            let arn = bucket_arn(EXPORT_TABLE_BUCKET_NAME);
            let (status, reported) = get_table_bucket_encryption(&router, &arn).await;
            assert_eq!(
                status, 200,
                "case {case}: S3 Tables must hold the export's bucket, got HTTP {status} \
                 with {reported}"
            );
            assert_eq!(
                reported["encryptionConfiguration"]["sseAlgorithm"],
                json!(algorithm),
                "case {case}: the bucket must carry the algorithm the write asked for, got \
                 {reported}"
            );
        }
    }
}

/// RULE: the export table bucket's encryption is the BUCKET's own, so a second write naming
/// an encryption that bucket does not use is refused with `ConflictException` whatever member
/// name it carries the directive under — and the stored configuration is left as the first
/// write left it.
#[tokio::test]
async fn a_second_write_naming_another_encryption_is_refused_under_either_member_name() {
    // (case, the encryption the first write asked for, the one the second names)
    let encryptions: [(&str, Value, Value); 3] = [
        (
            "a different algorithm than the bucket's",
            encryption("AES256", None),
            encryption("aws:kms", Some(KMS_KEY_ARN)),
        ),
        (
            "the bucket's algorithm but another key",
            encryption("aws:kms", Some(KMS_KEY_ARN)),
            encryption("aws:kms", Some(OTHER_KMS_KEY_ARN)),
        ),
        (
            "the bucket's key where the bucket holds none",
            encryption("AES256", None),
            encryption("AES256", Some(KMS_KEY_ARN)),
        ),
    ];

    for (case, spelling) in spellings() {
        for (encryption_case, in_force, requested) in &encryptions {
            let case = format!("{case}, {encryption_case}");
            let (router, _engine) = emulator_with_s3_tables();

            ok(
                &router,
                "PutDataCatalogExportConfiguration",
                &put_body(spelling, "ENABLED", Some(in_force)),
            )
            .await;
            let settled = get_configuration(&router).await;

            let (status, refused) = call(
                &router,
                "PutDataCatalogExportConfiguration",
                &put_body(spelling, "ENABLED", Some(requested)),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case}: a write disagreeing with the bucket must be refused with 400, \
                 got {status} with {refused}"
            );
            assert!(
                error_code(&refused).ends_with("ConflictException"),
                "case {case}: expected ConflictException, got {} in {refused}",
                error_code(&refused)
            );
            // The bucket the export writes into is the account's own singleton for it, and
            // its name is the only variable part of the refusal.
            assert_eq!(
                error_message(&refused),
                json!({
                    "Message": format!(
                        "The existing table bucket {EXPORT_TABLE_BUCKET_NAME} uses a \
                         different encryption configuration than the request."
                    ),
                })
                .to_string(),
                "case {case}: unexpected refusal wording, got {}",
                error_message(&refused)
            );

            // Refused, so the configuration is exactly what the first write left: the
            // encryption in force, not the one the refused write named — under both member
            // names the read reports it at.
            let read = get_configuration(&router).await;
            assert_eq!(
                read["S3TablesConfiguration"]["EncryptionConfiguration"],
                settled["S3TablesConfiguration"]["EncryptionConfiguration"],
                "case {case}: a refused write must leave the stored encryption, got {read}"
            );
            assert_eq!(
                read["EncryptionConfiguration"],
                settled["EncryptionConfiguration"],
                "case {case}: a refused write must leave the encryption the read reports \
                 flat, got {read}"
            );
            assert_eq!(
                read["ExportSetting"], settled["ExportSetting"],
                "case {case}: a refused write must leave the stored setting, got {read}"
            );

            // And the encryption already in force is still accepted: the refusal is about the
            // disagreement and not about writing twice.
            let served = ok(
                &router,
                "PutDataCatalogExportConfiguration",
                &put_body(spelling, "ENABLED", Some(in_force)),
            )
            .await;
            assert_eq!(
                served["S3TablesConfiguration"]["EncryptionConfiguration"],
                settled["S3TablesConfiguration"]["EncryptionConfiguration"],
                "case {case}: a write naming the encryption in force must be served, got \
                 {served}"
            );
        }
    }
}

/// RULE: the switch itself round-trips under either member name — the export is taken off and
/// put back on, and a re-enable naming the encryption already in force is served.
#[tokio::test]
async fn the_switch_round_trips_under_either_member_name() {
    for (case, spelling) in spellings() {
        for setting in PUBLISHED_EXPORT_SETTINGS {
            let case = format!("{case}, asked for {setting}");
            let (router, _engine) = emulator_with_s3_tables();
            let in_force = encryption("AES256", None);

            ok(
                &router,
                "PutDataCatalogExportConfiguration",
                &put_body(spelling, "ENABLED", Some(&in_force)),
            )
            .await;
            ok(
                &router,
                "PutDataCatalogExportConfiguration",
                &put_body(spelling, "DISABLED", None),
            )
            .await;
            let off = get_configuration(&router).await;
            assert_eq!(
                off["ExportSetting"],
                json!("DISABLED"),
                "case {case}: the export must read back off after it was taken off, got {off}"
            );

            let written = ok(
                &router,
                "PutDataCatalogExportConfiguration",
                &put_body(spelling, setting, Some(&in_force)),
            )
            .await;
            assert_eq!(
                written["Assets"]["S3TablesExport"],
                json!(setting),
                "case {case}: the write must report the setting it applied, got {written}"
            );
            let read = get_configuration(&router).await;
            assert_eq!(
                read["ExportSetting"],
                json!(setting),
                "case {case}: the read must report the setting the write applied, got {read}"
            );
        }
    }
}
