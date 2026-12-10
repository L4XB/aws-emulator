// SPDX-License-Identifier: CC0-1.0

//! What a refused `PutDataCatalogExportConfiguration` leaves behind: NOTHING — not in Glue's
//! own record, and not in the service that owns the bucket the export writes into.
//!
//! RULE: the export table bucket's encryption is the BUCKET's own ("its encryption
//! configuration applies only when Glue creates the table bucket",
//! `S3TablesConfiguration`), so a write naming an encryption that differs from the one in
//! force is refused with the modelled `ConflictException` (HTTP 400) and re-encrypts nothing:
//! the bucket keeps the encryption S3 Tables holds it under, Glue's configuration keeps the
//! encryption and the setting the accepted write left, and a later write naming the encryption
//! already in force is still served.
//!
//! What this suite adds to its siblings `data_catalog_export_configuration.rs` and
//! `data_catalog_export_directive_members.rs`, which pin the refusal and its wording: the
//! refused switch is checked against the OWNING service's own read of the bucket, and the
//! switch is driven off and on again AFTER a refusal, so the refusal is shown to have left the
//! configuration usable rather than wedged.
//!
//! The rows differ along what the rule generalises over: which published `SseAlgorithm` is in
//! force, and how the encryption the refused write names differs from it — another algorithm,
//! the same algorithm under another key, and a key where none is in force.
//!
//! Every Glue call goes over the wire through the shared [`crate::wire`] harness and every S3
//! Tables call over that service's own restJson1 route, so what is asserted is HTTP behaviour
//! and not a direct call into a handler.

use serde_json::{json, Map, Value};
use service_com_amazonaws_glue_awsglue::state::EXPORT_TABLE_BUCKET_NAME;

// The two services on one engine, the bucket's ARN, that bucket's own encryption read, the
// encryption body and the configuration read come from the suite that already owns them, so no
// suite can drift from another's idea of what this write is driven with.
use crate::data_catalog_export_configuration::{
    bucket_arn, emulator_with_s3_tables, encryption, get_configuration,
    get_table_bucket_encryption, KMS_KEY_ARN, OTHER_KMS_KEY_ARN,
};
use crate::wire::{call, error_code, error_message, ok};

/// The sentence a write disagreeing with the bucket already there is refused with, whose one
/// variable part is that bucket's own name. The JSON document it travels in is pinned by
/// `tests/all/data_catalog_export_configuration.rs`, so this suite asserts the sentence alone.
fn conflict_sentence(bucket: &str) -> String {
    format!(
        "The existing table bucket {bucket} uses a different encryption configuration than \
         the request."
    )
}

/// The `PutDataCatalogExportConfiguration` body a client sends: the flat switch and, where the
/// row names one, the flat encryption directive beside it.
fn put_body(setting: &str, encryption: Option<&Value>) -> Value {
    let mut request = Map::new();
    request.insert("ExportSetting".to_string(), json!(setting));
    if let Some(configuration) = encryption {
        request.insert(
            "EncryptionConfiguration".to_string(),
            configuration.clone(),
        );
    }
    Value::Object(request)
}

/// RULE: the refused switch re-encrypts nothing — the bucket S3 Tables holds keeps its own
/// encryption, Glue's record keeps the encryption and the setting in force, and the export can
/// still be taken off and put back on under that same encryption.
#[tokio::test]
async fn a_refused_encryption_switch_leaves_the_bucket_and_the_configuration() {
    // (case, the encryption the accepted write put in force, the one the refused write names)
    let rows: [(&str, Value, Value); 4] = [
        (
            "service-managed in force, a customer key asked for",
            encryption("AES256", None),
            encryption("aws:kms", Some(KMS_KEY_ARN)),
        ),
        (
            "a customer key in force, service-managed asked for",
            encryption("aws:kms", Some(KMS_KEY_ARN)),
            encryption("AES256", None),
        ),
        (
            "a customer key in force, another key asked for",
            encryption("aws:kms", Some(KMS_KEY_ARN)),
            encryption("aws:kms", Some(OTHER_KMS_KEY_ARN)),
        ),
        (
            "service-managed in force, a key named beside it",
            encryption("AES256", None),
            encryption("AES256", Some(KMS_KEY_ARN)),
        ),
    ];

    for (case, in_force, requested) in rows {
        let (router, _engine) = emulator_with_s3_tables();
        let arn = bucket_arn(EXPORT_TABLE_BUCKET_NAME);

        // The accepted write turns the export on and brings the bucket into existence under
        // the encryption it asked for.
        ok(
            &router,
            "PutDataCatalogExportConfiguration",
            &put_body("ENABLED", Some(&in_force)),
        )
        .await;
        let settled = get_configuration(&router).await;
        let (status, protected) = get_table_bucket_encryption(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: S3 Tables must hold the export's bucket, got HTTP {status} with \
             {protected}"
        );

        let (status, refused) = call(
            &router,
            "PutDataCatalogExportConfiguration",
            &put_body("ENABLED", Some(&requested)),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a write disagreeing with the bucket must be refused with HTTP 400, \
             got {status} with {refused}"
        );
        assert!(
            error_code(&refused).ends_with("ConflictException"),
            "case {case:?}: expected ConflictException, got {} in {refused}",
            error_code(&refused)
        );
        assert!(
            error_message(&refused).contains(&conflict_sentence(EXPORT_TABLE_BUCKET_NAME)),
            "case {case:?}: expected the bucket's own conflict wording, got {:?}",
            error_message(&refused)
        );

        // The bucket is the service that owns it, so what the refusal did to the encryption is
        // asked THERE: it is still the encryption the bucket was created under.
        let (status, still) = get_table_bucket_encryption(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: S3 Tables must still hold the bucket, got HTTP {status} with {still}"
        );
        assert_eq!(
            still["encryptionConfiguration"], protected["encryptionConfiguration"],
            "case {case:?}: a refused write must re-encrypt nothing, got {still}"
        );

        // And Glue's own record is what the accepted write left, under both member names the
        // read reports the encryption at.
        let read = get_configuration(&router).await;
        assert_eq!(
            read["EncryptionConfiguration"], settled["EncryptionConfiguration"],
            "case {case:?}: a refused write must leave the stored encryption, got {read}"
        );
        assert_eq!(
            read["S3TablesConfiguration"]["EncryptionConfiguration"],
            settled["S3TablesConfiguration"]["EncryptionConfiguration"],
            "case {case:?}: a refused write must leave the nested encryption, got {read}"
        );
        assert_eq!(
            read["ExportSetting"],
            json!("ENABLED"),
            "case {case:?}: a refused write must leave the export on, got {read}"
        );

        // The configuration is still writable: taken off, and put back on naming the encryption
        // already in force, which the refusal was never about.
        ok(
            &router,
            "PutDataCatalogExportConfiguration",
            &put_body("DISABLED", None),
        )
        .await;
        let off = get_configuration(&router).await;
        assert_eq!(
            off["ExportSetting"],
            json!("DISABLED"),
            "case {case:?}: the export must read back off after it was taken off, got {off}"
        );
        ok(
            &router,
            "PutDataCatalogExportConfiguration",
            &put_body("ENABLED", Some(&in_force)),
        )
        .await;
        let back = get_configuration(&router).await;
        assert_eq!(
            back["ExportSetting"],
            json!("ENABLED"),
            "case {case:?}: a re-enable naming the encryption in force must be served, got {back}"
        );
        assert_eq!(
            back["EncryptionConfiguration"], settled["EncryptionConfiguration"],
            "case {case:?}: the re-enable must keep the encryption in force, got {back}"
        );
    }
}
