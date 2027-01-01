// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two parts of the upload-job response envelope that are a
//! property of the RECORD rather than of one request.
//!
//! The rules under test:
//!
//! 1. A member whose target structure the service keeps for a resource is reported for
//!    every stored instance of it, even while every one of that structure's own optional
//!    members is unpopulated: the container's presence is the contract, its contents are
//!    state. `GetUploadJobResponse$ResultsSummary` (target structure `ResultsSummary`
//!    with `UpdatedRecords`, `CreatedRecords` and `FailedRecords`, each an `optionalLong`
//!    — "The summary of results for the upload job, including the number of updated,
//!    created, and failed records") is therefore an object on every read of a stored job,
//!    carrying no counter until the job has processed records.
//!
//! How each upload-job path words an absent domain is read over the WHOLE surface, in one
//! table, by `tests/all/upload_job_absent_domain_wording.rs`; this suite drove the create
//! and the read of a job through the same rows and no longer repeats them.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test
//! harness, in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{upload_job_fields, Emulator};

/// The three `ResultsSummary` members, from `smithy_query(query="shape",
/// shape="ResultsSummary")`: `UpdatedRecords`, `CreatedRecords`, `FailedRecords`, each
/// target `optionalLong`.
const RESULTS_SUMMARY_COUNTERS: [&str; 3] = ["UpdatedRecords", "CreatedRecords", "FailedRecords"];

/// Every read of a stored job reports `ResultsSummary` as an object with none of its
/// three counters populated — over a table of creates differing in the size of the field
/// mapping, the unique key, the display name and whether `DataExpiry` is stated.
#[tokio::test]
async fn a_read_of_a_stored_job_always_reports_the_results_summary() {
    let emulator = Emulator::new();
    emulator.create_domain("summarydom", 30).await;

    let rows: Vec<(&str, Value)> = vec![
        (
            "one mapped column and no DataExpiry",
            json!({
                "DisplayName": "contacts.csv",
                "Fields": upload_job_fields("email", "EMAIL_ADDRESS", "_profile.EmailAddress"),
                "UniqueKey": "email",
            }),
        ),
        (
            "a DataExpiry at the modelled minimum",
            json!({
                "DisplayName": "d",
                "Fields": upload_job_fields("phone", "PHONE_NUMBER", "_profile.PhoneNumber"),
                "UniqueKey": "phone",
                "DataExpiry": 1,
            }),
        ),
        (
            "a DataExpiry at the modelled maximum and a display name at its maximum length",
            json!({
                "DisplayName": "n".repeat(255),
                "Fields": upload_job_fields("account", "STRING", "_profile.AccountNumber"),
                "UniqueKey": "account",
                "DataExpiry": 1098,
            }),
        ),
        (
            "several mapped columns and a unique key at the maximum length",
            json!({
                "DisplayName": "wide.csv",
                "Fields": {
                    "first_name": { "ContentType": "NAME", "Source": "_source.first_name", "Target": "_profile.FirstName" },
                    "last_name": { "ContentType": "NAME", "Source": "_source.last_name", "Target": "_profile.LastName" },
                    "e-mail": { "ContentType": "EMAIL_ADDRESS", "Source": "_source.e-mail", "Target": "_profile.EmailAddress" },
                    "loyalty_id": { "ContentType": "NUMBER", "Source": "_source.loyalty_id", "Target": "_profile.Attributes.LoyaltyId" },
                },
                "UniqueKey": "k".repeat(1000),
                "DataExpiry": 90,
            }),
        ),
    ];

    for (case, body) in rows {
        let (status, created) = emulator.create_upload_job("summarydom", body.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateUploadJob 200 for {body:?}, got {status} {created:?}"
        );
        let job_id = created
            .get("JobId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no JobId in {created:?}"))
            .to_string();

        let (status, read) = emulator.get_upload_job("summarydom", &job_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetUploadJob 200, got {status} {read:?}"
        );
        let summary = read.get("ResultsSummary");
        assert!(
            summary.is_some_and(Value::is_object),
            "case {case:?}: expected ResultsSummary to be reported as an object, got {:?} \
             in {read:?}",
            summary
        );
        let summary = summary.expect("the asserted ResultsSummary object");
        for counter in RESULTS_SUMMARY_COUNTERS {
            let value = summary.get(counter);
            assert!(
                value.is_none_or(Value::is_null),
                "case {case:?}: a job that has processed nothing must report {counter} \
                 unpopulated, got {value:?} in {summary:?}"
            );
        }

        // The read is a read: a second one reports the very same envelope.
        let (status, again) = emulator.get_upload_job("summarydom", &job_id).await;
        assert_eq!(
            (status, &again),
            (200, &read),
            "case {case:?}: two reads of an unchanged job must be identical, got {read:?} \
             then {again:?}"
        );
    }
}

