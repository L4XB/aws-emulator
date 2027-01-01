// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the absent-domain refusal of the WHOLE upload-job surface: the
//! operations bound under `/domains/{DomainName}/upload-jobs`.
//!
//! The rule under test: an operation addressing a domain the store does not hold answers 404
//! `ResourceNotFoundException` with the sentence the service words an absent domain with ON
//! THAT PATH, whose only variable part is the `DomainName` the request's URI label carried —
//! so the LISTING of a domain's jobs and the STOP of one carry the plain "not found"
//! sentence, while the create, the reads and the start of a job carry the "could not be
//! found" one. The sentence is fixed text per path: nothing of the job, the account or the
//! Region enters it.
//!
//! The rows span the modelled `name` shape the label carries (`@length(min: 1, max: 64)`,
//! `@pattern ^[a-zA-Z0-9_-]+$`, from
//! `smithy_query(query="operation", operation="ListUploadJobs")`): both length bounds, the
//! characters the pattern admits, a name of digits alone, and a name differing from a STORED
//! one only in case — which names no domain either, names being matched exactly.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing is this crate's one test harness, in
//! `tests/all/domain_profile_lifecycle.rs`; the job helpers are shared with
//! `tests/all/upload_job_processing.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, upload_job_fields, Emulator};
use crate::upload_job_processing::{start_job, stop_job};

/// `ListUploadJobs` over the wire: `GET /domains/{DomainName}/upload-jobs`.
async fn list_jobs(emulator: &Emulator, domain: &str) -> (u16, Value) {
    emulator
        .send("GET", &format!("/domains/{domain}/upload-jobs"), None)
        .await
}

/// A `CreateUploadJob` body the service accepts, so a refusal below is about the DOMAIN and
/// not about the document.
fn a_valid_job() -> Value {
    json!({
        "DisplayName": "absent-domain.csv",
        "Fields": upload_job_fields("email", "EMAIL_ADDRESS", "_profile.EmailAddress"),
        "UniqueKey": "email",
    })
}

/// RULE: every operation of the upload-job surface reports a domain it does not hold as 404
/// `ResourceNotFoundException`, worded as the service words an absent domain on that
/// operation's own path, with the request's `DomainName` as its only variable part.
#[tokio::test]
async fn the_upload_job_surface_words_an_absent_domain_as_the_service_does() {
    let emulator = Emulator::new();
    // One stored domain, so every refusal below is about the name and not an empty store.
    emulator.create_domain("joburlsdom", 30).await;
    // A well-formed `JobId` (32 lowercase hex characters) no create minted: the job is never
    // reached, because the domain is resolved first.
    let absent_job = "0".repeat(32);

    let longest = "d".repeat(64);
    let names: [(&str, &str); 6] = [
        ("a name at the modelled minimum length", "a"),
        ("a plain name", "nosuchjobdom"),
        ("a name carrying the dash and underscore", "no-such_job-dom_2"),
        ("a name of digits only", "0123456789"),
        ("a name at the modelled maximum length", &longest),
        ("a stored name differing only in case", "JOBURLSDOM"),
    ];

    for (case, domain) in names {
        // The two sentences the service words this absence with, neither interpolating
        // anything but the name the request carried.
        let not_found = format!("Domain with name {domain} not found");
        let could_not_be_found = format!("Domain with name {domain} could not be found");

        let answers: Vec<(&str, &str, (u16, Value))> = vec![
            (
                "ListUploadJobs",
                not_found.as_str(),
                list_jobs(&emulator, domain).await,
            ),
            (
                "StopUploadJob",
                not_found.as_str(),
                stop_job(&emulator, domain, &absent_job).await,
            ),
            (
                "CreateUploadJob",
                could_not_be_found.as_str(),
                emulator.create_upload_job(domain, a_valid_job()).await,
            ),
            (
                "GetUploadJob",
                could_not_be_found.as_str(),
                emulator.get_upload_job(domain, &absent_job).await,
            ),
            (
                "GetUploadJobPath",
                could_not_be_found.as_str(),
                emulator.get_upload_job_path(domain, &absent_job).await,
            ),
            (
                "StartUploadJob",
                could_not_be_found.as_str(),
                start_job(&emulator, domain, &absent_job).await,
            ),
        ];

        for (operation, expected, (status, refused)) in answers {
            assert_eq!(
                (status, error_code(&refused), error_message(&refused)),
                (404, "ResourceNotFoundException", expected),
                "case {case:?}: expected {operation} to refuse {domain:?} with 404 \
                 ResourceNotFoundException {expected:?}, got {status} {refused:?}"
            );
        }
    }
}

/// RULE, the other side of it: the stored domain is not refused at all, so the sentences
/// above report an absence rather than standing in for some other failure — and a job the
/// STORED domain does not hold is the absence of the JOB, reported by its own sentence.
#[tokio::test]
async fn a_stored_domain_is_not_refused_and_an_absent_job_is_its_own_absence() {
    let emulator = Emulator::new();
    emulator.create_domain("heldjobdom", 30).await;
    let absent_job = "0".repeat(32);

    let (status, listed) = list_jobs(&emulator, "heldjobdom").await;
    assert_eq!(
        status, 200,
        "case \"a stored domain\": expected ListUploadJobs 200, got {status} {listed:?}"
    );

    for (operation, (status, refused)) in [
        (
            "GetUploadJob",
            emulator.get_upload_job("heldjobdom", &absent_job).await,
        ),
        (
            "StopUploadJob",
            stop_job(&emulator, "heldjobdom", &absent_job).await,
        ),
    ] {
        let expected = format!("Upload Job with Id {absent_job} not found");
        assert_eq!(
            (status, error_code(&refused), error_message(&refused)),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case \"a job the stored domain does not hold\": expected {operation} to name the \
             absent job, got {status} {refused:?}"
        );
    }
}
