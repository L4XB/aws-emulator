// SPDX-License-Identifier: CC0-1.0

//! Which members of a `RestoreRequest` a REGULAR restore may carry, and what a second restore
//! may change about the retrieval already running.
//!
//! The rules under test:
//!
//! * **`RestoreRequest` is one container for two jobs, and a member belongs to one of them.**
//!   "The `Days` element is required for regular restores, and must not be provided for select
//!   requests" (`RestoreRequest$Days`) states that division for the lifetime, and
//!   `GlacierJobParameters` — "S3 Glacier related parameters pertaining to this job" — is
//!   where a regular restore of an archived object states the retrieval tier. The container's
//!   own `Tier` therefore belongs to the select job beside `Type`, `SelectParameters` and
//!   `OutputLocation`, so a regular restore that names it is a document the published schema
//!   does not admit — refused 400 `MalformedXML` under that code's own fixed published
//!   sentence, starting nothing, whatever value it names, every one of them being a published
//!   retrieval option of some storage class. Recorded behaviour: the recorded archive restore
//!   that names this member is answered that schema refusal, not the request-content one.
//! * **A retrieval that is running may be moved to a faster tier and to nothing else.** "You
//!   can upgrade the speed of your restore while it is in progress" by issuing a second
//!   restore request naming a faster tier (Amazon S3 User Guide, *Upgrading the speed of an
//!   in-progress restore*): an upgrade changes HOW FAST the copy arrives, so a second request
//!   that also states a different lifetime asks for the running retrieval to be something
//!   other than it is and is refused `RestoreAlreadyInProgress` — as is one for the same tier
//!   or a slower one. A faster tier that restates the running lifetime, or states none, is
//!   served.
//!
//! The rows span what each rule generalises over: both archive storage classes, every tier
//! each of them offers, and — for the second rule — a second request that keeps the lifetime,
//! that states none, and that lengthens or shortens it.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour and the retrieval a later `HeadObject` reports.

use service_com_amazonaws_s3_amazons3::state::{
    ARCHIVED_STORAGE_CLASSES, MALFORMED_XML_CODE, MALFORMED_XML_MESSAGE,
    RESTORE_ALREADY_IN_PROGRESS_CODE, RESTORE_ALREADY_IN_PROGRESS_MESSAGE,
    RESTORE_ALREADY_IN_PROGRESS_STATUS,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};
use super::object_versioning::head_object;

/// The XML namespace a client's S3 payload carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The status a restore this call INITIATED answers: "if the object is not previously
/// restored, then Amazon S3 returns 202 Accepted in the response" (`RestoreObject`'s own
/// documentation of its responses).
const RESTORE_INITIATED: u16 = 202;

/// The tiers each archive storage class offers (Amazon S3 User Guide, *Archive retrieval
/// options*): S3 Glacier Flexible Retrieval offers all three, S3 Glacier Deep Archive the two
/// slower ones.
const OFFERED: [(&str, &[&str]); 2] = [
    ("GLACIER", &["Expedited", "Standard", "Bulk"]),
    ("DEEP_ARCHIVE", &["Standard", "Bulk"]),
];

/// `POST /<bucket>/<key>?restore` — `RestoreObject`, with `request` as its whole payload.
async fn restore_object(
    router: &MultiServiceRouter,
    bucket_name: &str,
    key: &str,
    request: &str,
) -> Answer {
    send(
        router,
        "POST",
        &format!("/{bucket_name}/{key}?restore"),
        &[],
        request,
    )
    .await
}

/// A `RestoreRequest` naming `days` and, where `tier` is given, the tier in the container
/// MEMBER the select job owns — the shape under test in the first rule.
fn tier_in_the_container(days: Option<i32>, tier: &str) -> String {
    let days = days
        .map(|days| format!("<Days>{days}</Days>"))
        .unwrap_or_default();
    format!("<RestoreRequest xmlns=\"{XMLNS}\">{days}<Tier>{tier}</Tier></RestoreRequest>")
}

/// A `RestoreRequest` naming `days` and, where `tier` is given, the tier a REGULAR restore
/// states it in.
fn tier_in_the_job_parameters(days: Option<i32>, tier: Option<&str>) -> String {
    let days = days
        .map(|days| format!("<Days>{days}</Days>"))
        .unwrap_or_default();
    let tier = tier
        .map(|tier| format!("<GlacierJobParameters><Tier>{tier}</Tier></GlacierJobParameters>"))
        .unwrap_or_default();
    format!("<RestoreRequest xmlns=\"{XMLNS}\">{days}{tier}</RestoreRequest>")
}

/// An object archived at `key` in `storage_class`, so a restore has a version to act on.
async fn archived(router: &MultiServiceRouter, bucket_name: &str, key: &str, storage_class: &str) {
    let written = put_object(
        router,
        bucket_name,
        key,
        b"archived payload",
        &[("x-amz-storage-class", storage_class)],
    )
    .await;
    assert_eq!(
        written.status, 200,
        "the archived object {bucket_name}/{key} must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );
}

/// What a reader says about the retrieval of `key`: the `x-amz-restore` header, or `None`
/// where no retrieval was ever recorded.
async fn reported_restore(router: &MultiServiceRouter, bucket_name: &str, key: &str) -> Option<String> {
    head_object(router, bucket_name, key, "").await.header("x-amz-restore")
}

/// RULE: a regular restore that names the container's own `Tier` is refused and starts
/// nothing — for every tier, in both archive storage classes.
#[tokio::test]
async fn a_regular_restore_may_not_name_the_containers_own_tier() {
    let router = router();
    let bucket_name = "restore-tier-member";
    bucket(&router, bucket_name).await;

    let mut covered: Vec<&str> = OFFERED.iter().map(|(class, _)| *class).collect();
    covered.sort_unstable();
    let mut archived_classes: Vec<&str> = ARCHIVED_STORAGE_CLASSES.to_vec();
    archived_classes.sort_unstable();
    assert_eq!(
        covered, archived_classes,
        "the table must cover every archive storage class, got {covered:?}"
    );

    for (storage_class, tiers) in OFFERED {
        for tier in tiers {
            let case = format!("{tier} on a {storage_class} object, named in the container");
            let key = format!(
                "{}/{}.bin",
                storage_class.to_ascii_lowercase(),
                tier.to_ascii_lowercase()
            );
            archived(&router, bucket_name, &key, storage_class).await;

            // The tier is one the class OFFERS, so what refuses this request is the member it
            // named rather than the retrieval option.
            let refused = restore_object(
                &router,
                bucket_name,
                &key,
                &tier_in_the_container(Some(1), tier),
            )
            .await;
            assert_eq!(
                (refused.status, refused.error_code(), refused.error_message()),
                (
                    400,
                    MALFORMED_XML_CODE.to_string(),
                    MALFORMED_XML_MESSAGE.to_string()
                ),
                "case {case:?}: expected the document the published schema does not admit to \
                 be refused, got {:?} with body {:?}",
                (refused.status, refused.error_code(), refused.error_message()),
                text(&refused)
            );
            assert_eq!(
                reported_restore(&router, bucket_name, &key).await,
                None,
                "case {case:?}: the refused request must start no retrieval"
            );

            // ...and the same tier in the Glacier job parameters IS served, which is what
            // makes the refusal about the member and not about the value.
            let served = restore_object(
                &router,
                bucket_name,
                &key,
                &tier_in_the_job_parameters(Some(1), Some(tier)),
            )
            .await;
            assert_eq!(
                served.status,
                RESTORE_INITIATED,
                "case {case:?}: the same tier in GlacierJobParameters must initiate the \
                 retrieval, got {} with body {:?}",
                served.status,
                text(&served)
            );
            assert!(
                reported_restore(&router, bucket_name, &key)
                    .await
                    .is_some_and(|reported| reported.contains("ongoing-request=\"true\"")),
                "case {case:?}: the served restore must be reported as ongoing"
            );
        }
    }
}

/// RULE: a second restore over a running retrieval is served only when it upgrades the tier
/// and leaves the lifetime alone.
#[tokio::test]
async fn a_second_restore_may_change_the_tier_and_not_the_lifetime() {
    let router = router();
    let bucket_name = "restore-upgrade-lifetime";
    bucket(&router, bucket_name).await;

    // (case, the days the second request states, the tier it asks for, served?). The first
    // retrieval is always a Standard one for a seven-day copy, so the rows differ along what
    // the second request says about the lifetime and along the speed it asks for.
    let rows: [(&str, Option<i32>, &str, bool); 6] = [
        ("an upgrade stating no lifetime", None, "Expedited", true),
        (
            "an upgrade restating the running lifetime",
            Some(7),
            "Expedited",
            true,
        ),
        (
            "an upgrade lengthening the lifetime",
            Some(14),
            "Expedited",
            false,
        ),
        (
            "an upgrade shortening the lifetime",
            Some(1),
            "Expedited",
            false,
        ),
        ("the running tier asked for again", None, "Standard", false),
        ("a slower tier asked for", None, "Bulk", false),
    ];

    for (index, (case, days, tier, served)) in rows.into_iter().enumerate() {
        // One key per row, so each row starts from a version with no retrieval of its own.
        let key = format!("upgrade-{index}.bin");
        archived(&router, bucket_name, &key, "GLACIER").await;
        let initiated = restore_object(
            &router,
            bucket_name,
            &key,
            &tier_in_the_job_parameters(Some(7), Some("Standard")),
        )
        .await;
        assert_eq!(
            initiated.status, RESTORE_INITIATED,
            "case {case:?}: the first restore must initiate the retrieval, got {} with body {:?}",
            initiated.status,
            text(&initiated)
        );

        let second = restore_object(
            &router,
            bucket_name,
            &key,
            &tier_in_the_job_parameters(days, Some(tier)),
        )
        .await;
        match served {
            true => assert_eq!(
                second.status, RESTORE_INITIATED,
                "case {case:?}: an upgrade that leaves the lifetime alone must be served, got \
                 {} with body {:?}",
                second.status,
                text(&second)
            ),
            false => assert_eq!(
                (
                    second.status,
                    second.error_code(),
                    second.error_message()
                ),
                (
                    RESTORE_ALREADY_IN_PROGRESS_STATUS,
                    RESTORE_ALREADY_IN_PROGRESS_CODE.to_string(),
                    RESTORE_ALREADY_IN_PROGRESS_MESSAGE.to_string()
                ),
                "case {case:?}: a second request that asks for anything else must report the \
                 retrieval already running, got {:?} with body {:?}",
                (
                    second.status,
                    second.error_code(),
                    second.error_message()
                ),
                text(&second)
            ),
        }

        // Either way the retrieval the first request started is still running: a refused
        // second request takes nothing away.
        assert!(
            reported_restore(&router, bucket_name, &key)
                .await
                .is_some_and(|reported| reported.contains("ongoing-request=\"true\"")),
            "case {case:?}: the retrieval must still be reported as ongoing"
        );
    }
}
