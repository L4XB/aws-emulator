// SPDX-License-Identifier: CC0-1.0

//! The two members of a journal table's `RecordExpiration`, and the pairs S3 can carry out.
//!
//! The rule under test: **`RecordExpiration` pairs a required STATE with an optional day
//! count, and the day count is the retention of an expiration that is ENABLED.** "Specifies
//! whether journal table record expiration is enabled or disabled"
//! (`RecordExpiration$Expiration`, whose `ExpirationState` publishes `ENABLED` and
//! `DISABLED`), and "IF YOU ENABLE journal table record expiration, you can set the number of
//! days to retain your journal table records. Journal table records must be retained for a
//! minimum of 7 days. To set this value, specify any whole number from `7` to `2147483647`"
//! (`RecordExpiration$Days`). So the two members have to agree:
//!
//! * `ENABLED` states a retention, so a day count is required and has to be inside the
//!   published range;
//! * `DISABLED` expires no record at all, so there is no retention to state and a day count
//!   beside it asks for a state the configuration cannot be in.
//!
//! Either way the refusal is 400 `InvalidRequest` under that member's own published sentence —
//! the document validates as a document, so what is refused is the state it asks for — and
//! nothing is recorded: the configuration the bucket carries is left exactly as it was, which a
//! read of it reports.
//!
//! The rule is the JOURNAL TABLE's, so the two requests that carry a `RecordExpiration` are
//! judged by it alike: the create that settles a configuration
//! (`CreateBucketMetadataConfiguration`) and the update that changes the setting
//! (`UpdateBucketMetadataJournalTableConfiguration`). The rows span the pairs: each state, a
//! day count inside the range, each published bound of it, one past the lower bound, and no
//! day count at all.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour and the configuration a later read reports.

use std::time::{Duration, Instant};

use service_com_amazonaws_s3_amazons3::state::{
    DISABLED_RECORD_EXPIRATION_DAYS_MESSAGE, INVALID_RECORD_EXPIRATION_MESSAGE,
    INVALID_REQUEST_CODE, MAX_METADATA_RECORD_EXPIRATION_DAYS,
    MIN_METADATA_RECORD_EXPIRATION_DAYS,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::object_and_tagging_roundtrip::text;

/// How long a row is prepared to wait for the journal table of the configuration it just
/// settled to reach `ACTIVE`: generously more than the span the store records for that
/// transition, so a loaded machine cannot fail a row. What a row waits for is the CONDITION —
/// the status a read of the configuration reports — and never a span of time.
const ACTIVE_DEADLINE: Duration = Duration::from_secs(120);

/// How long the loop below pauses between two reads of the configuration.
const BETWEEN_READS: Duration = Duration::from_millis(50);

/// What a read reports for a journal table that is in service
/// (`JournalTableConfigurationResult$TableStatus`), which is the state an update of its
/// settings is served in.
const ACTIVE_JOURNAL_TABLE: &str = "<TableStatus>ACTIVE</TableStatus>";

/// The `RecordExpiration` a row states: the `Expiration` and the `Days` where it names one.
fn record_expiration(expiration: &str, days: Option<i64>) -> String {
    let days = days
        .map(|days| format!("<Days>{days}</Days>"))
        .unwrap_or_default();
    format!("<RecordExpiration><Expiration>{expiration}</Expiration>{days}</RecordExpiration>")
}

/// `POST /<bucket>?metadataConfiguration` — `CreateBucketMetadataConfiguration`, whose journal
/// table carries the `RecordExpiration` under test.
async fn create_metadata_configuration(
    router: &MultiServiceRouter,
    bucket: &str,
    expiration: &str,
    days: Option<i64>,
) -> Answer {
    let body = format!(
        "<MetadataConfiguration><JournalTableConfiguration>{}\
         </JournalTableConfiguration></MetadataConfiguration>",
        record_expiration(expiration, days)
    );
    send(
        router,
        "POST",
        &format!("/{bucket}?metadataConfiguration"),
        &[],
        &body,
    )
    .await
}

/// `PUT /<bucket>?metadataJournalTable` — `UpdateBucketMetadataJournalTableConfiguration`.
async fn update_journal_table(
    router: &MultiServiceRouter,
    bucket: &str,
    expiration: &str,
    days: Option<i64>,
) -> Answer {
    let body = format!(
        "<JournalTableConfiguration>{}</JournalTableConfiguration>",
        record_expiration(expiration, days)
    );
    send(
        router,
        "PUT",
        &format!("/{bucket}?metadataJournalTable"),
        &[],
        &body,
    )
    .await
}

/// `GET /<bucket>?metadataConfiguration` — what the bucket carries, as the body text.
async fn read_metadata_configuration(router: &MultiServiceRouter, bucket: &str) -> String {
    let read = send(
        router,
        "GET",
        &format!("/{bucket}?metadataConfiguration"),
        &[],
        "",
    )
    .await;
    text(&read)
}

/// What a row expects of the pair, and the sentence a refusal carries: each state's own
/// published sentence about the `Days` that does or does not belong beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pair {
    Accepted,
    RefusedForTheRetention,
    RefusedForTheState,
}

/// Every pair under test.
fn pairs() -> Vec<(&'static str, &'static str, Option<i64>, Pair)> {
    vec![
        (
            "expiration enabled for a day count inside the range",
            "ENABLED",
            Some(30),
            Pair::Accepted,
        ),
        (
            "expiration enabled at the published minimum",
            "ENABLED",
            Some(MIN_METADATA_RECORD_EXPIRATION_DAYS as i64),
            Pair::Accepted,
        ),
        (
            "expiration enabled at the published maximum",
            "ENABLED",
            Some(MAX_METADATA_RECORD_EXPIRATION_DAYS as i64),
            Pair::Accepted,
        ),
        (
            "expiration disabled, naming no day count",
            "DISABLED",
            None,
            Pair::Accepted,
        ),
        (
            "expiration enabled, naming no day count",
            "ENABLED",
            None,
            Pair::RefusedForTheRetention,
        ),
        (
            "expiration enabled one day below the published minimum",
            "ENABLED",
            Some(MIN_METADATA_RECORD_EXPIRATION_DAYS as i64 - 1),
            Pair::RefusedForTheRetention,
        ),
        (
            "expiration disabled beside a day count",
            "DISABLED",
            Some(30),
            Pair::RefusedForTheState,
        ),
        (
            "expiration disabled beside a day count outside the range",
            "DISABLED",
            Some(1),
            Pair::RefusedForTheState,
        ),
    ]
}

/// The refusal a row expects, as the `(status, code, message)` triple — `None` for a pair the
/// service carries out.
fn expected_refusal(pair: Pair) -> Option<(u16, String, String)> {
    let message = match pair {
        Pair::Accepted => return None,
        Pair::RefusedForTheRetention => INVALID_RECORD_EXPIRATION_MESSAGE,
        Pair::RefusedForTheState => DISABLED_RECORD_EXPIRATION_DAYS_MESSAGE,
    };
    Some((400, INVALID_REQUEST_CODE.to_string(), message.to_string()))
}

/// RULE: the create is judged by the pair its journal table states, and a refused create
/// settles no configuration.
#[tokio::test]
async fn a_create_is_judged_by_the_record_expiration_pair_it_states() {
    let router = router();
    for (index, (case, expiration, days, pair)) in pairs().into_iter().enumerate() {
        let bucket = format!("journal-expiration-create-{index}");
        let created = create_bucket(&router, &bucket, None, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the bucket must exist, got {} with body {:?}",
            created.status,
            text(&created)
        );

        let answer = create_metadata_configuration(&router, &bucket, expiration, days).await;
        match expected_refusal(pair) {
            None => assert_eq!(
                answer.status,
                200,
                "case {case:?}: the create must be served, got {} with body {:?}",
                answer.status,
                text(&answer)
            ),
            Some(refusal) => {
                assert_eq!(
                    (answer.status, answer.error_code(), answer.error_message()),
                    refusal,
                    "case {case:?}: expected the refusal of that class, got {:?} with body {:?}",
                    (answer.status, answer.error_code(), answer.error_message()),
                    text(&answer)
                );
                // A refused create settles nothing, so the read reports no configuration.
                let read = read_metadata_configuration(&router, &bucket).await;
                assert!(
                    read.contains("MetadataConfigurationNotFound"),
                    "case {case:?}: a refused create must settle no configuration, got {read:?}"
                );
            }
        }
    }
}

/// Look at the configuration again until its journal table reports `ACTIVE`, or until
/// [`ACTIVE_DEADLINE`] has passed — the table reaches that status a span after the create that
/// asked for it, and an update of its settings is served only then.
async fn journal_table_in_service(router: &MultiServiceRouter, bucket: &str, case: &str) {
    let deadline = Instant::now() + ACTIVE_DEADLINE;
    loop {
        let reported = read_metadata_configuration(router, bucket).await;
        if reported.contains(ACTIVE_JOURNAL_TABLE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the journal table must reach ACTIVE for its settings to be \
             updatable, and it still reports {reported:?}"
        );
        // A blocking pause rather than `tokio::time::sleep(..).await`, for the reason the
        // other suites of this crate give: the workspace's tokio carries only the
        // `macros`/`rt` features, so its timer driver is not built. Nothing else is in flight
        // here, so blocking this thread holds nothing up.
        std::thread::sleep(BETWEEN_READS);
    }
}

/// RULE: the update is judged by the same pair, and a refused update leaves the configuration
/// it would have changed exactly as it was.
#[tokio::test]
async fn an_update_is_judged_by_the_same_record_expiration_pair() {
    let router = router();
    for (index, (case, expiration, days, pair)) in pairs().into_iter().enumerate() {
        let bucket = format!("journal-expiration-update-{index}");
        let created = create_bucket(&router, &bucket, None, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the bucket must exist, got {} with body {:?}",
            created.status,
            text(&created)
        );
        // The configuration every row starts from: one whose records expire after the
        // published minimum, so an accepted update is a CHANGE and a refused one is visible as
        // the setting staying put.
        let settled = create_metadata_configuration(
            &router,
            &bucket,
            "ENABLED",
            Some(MIN_METADATA_RECORD_EXPIRATION_DAYS as i64),
        )
        .await;
        assert_eq!(
            settled.status, 200,
            "case {case:?}: the configuration the update changes must be settled first, got {} \
             with body {:?}",
            settled.status,
            text(&settled)
        );
        // A row the pair ADMITS is served only once the journal table is in service, which is
        // a rule of its own ([`super::bucket_metadata_journal_table_update`] pins it): the row
        // waits for that condition so what it asserts is the pair.
        if expected_refusal(pair).is_none() {
            journal_table_in_service(&router, &bucket, case).await;
        }
        let before = read_metadata_configuration(&router, &bucket).await;

        let answer = update_journal_table(&router, &bucket, expiration, days).await;
        match expected_refusal(pair) {
            None => assert_eq!(
                answer.status,
                200,
                "case {case:?}: the update must be served, got {} with body {:?}",
                answer.status,
                text(&answer)
            ),
            Some(refusal) => {
                assert_eq!(
                    (answer.status, answer.error_code(), answer.error_message()),
                    refusal,
                    "case {case:?}: expected the refusal of that class, got {:?} with body {:?}",
                    (answer.status, answer.error_code(), answer.error_message()),
                    text(&answer)
                );
                assert_eq!(
                    read_metadata_configuration(&router, &bucket).await,
                    before,
                    "case {case:?}: a refused update must leave the configuration exactly as it \
                     was"
                );
            }
        }
    }
}
