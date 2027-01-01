// SPDX-License-Identifier: CC0-1.0

//! The WORDING of the refusals the crawler-RUN surface answers with: the miss `StartCrawler`
//! states for a crawler this account does not hold, the conflict it states for a crawler whose
//! crawl is already under way, the refusal `StopCrawler` states for a crawler with no crawl to
//! stop, and the conflict `DeleteCrawler` states for a crawler whose crawl is in progress.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! RULE under test: a refusal's message is the sentence the service words for THAT
//! operation's own refusal, never a sibling operation's sentence borrowed for it — so the
//! start of a crawl states its own miss for an absent crawler while the read of the crawler's
//! definition states a different one for the very same name, and the delete of a crawler with
//! a run in progress states the delete it refuses rather than the sentence a write to the
//! crawler's definition earns. Which parts of a sentence are variable is the service's too: the
//! MISS of a crawler carries exactly one variable part, the `Name` the request sent, echoed as
//! sent, while a refusal that states a RUN STATE — the conflict `StartCrawler` words for a
//! crawl already under way and the refusal `StopCrawler` words for a crawler with no crawl to
//! stop — is a fixed sentence, carrying no part of the request at all.
//!
//! The rows below span what the rule generalises over — the requested name's length (one
//! character, and the longest the model admits), the characters in it (a space, a tab, a
//! non-ASCII letter, all admitted by `NameString`'s pattern) and how close it is to a name the
//! store does hold (differing only in case) — so a sentence built from the request's name
//! reads differently in every row, and one that is fixed text reads the same in all of them.
//! The recorded workflows' own calls are one row each.
//!
//! The due instant a crawl's finish falls at is moved THROUGH THE STORE
//! ([`crate::crawler_runs::set_due_instant`]) rather than slept for, so the window in which a
//! crawl is in progress is held open deterministically.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{CRAWLER_STATE_READY, CRAWLER_STATE_RUNNING};
use smithy_server_runtime::MultiServiceRouter;

use crate::crawler_runs::{
    already_past, emulator_with_s3, far_future, given_crawler_over, given_database,
    set_due_instant, stage, DATABASE, ROLE,
};
// The ONE helper every suite in this crate asserts a refusal's status and error class with,
// so the rows below only have to state the sentence each refusal is expected to word.
use crate::error_classification::{carries_nothing_of, refused};
use crate::wire::{emulator, error_message, ok};

/// The crawler the store holds in the miss tables below, so every refusal there is a miss
/// inside a populated store rather than the answer of an empty one.
const PRESENT: &str = "present-crawler";

/// The sentence the START words for a crawl already under way, written out here rather than
/// read from the crate, so the suite holds the service to the text itself. It is the whole
/// message and carries no variable part.
const ALREADY_RUNNING: &str = "Crawler is already running.";

/// The sentence the STOP words for a crawler with no crawl to stop, written out here for the
/// same reason: the run state the stop found, as fixed text carrying no part of the request.
const NOT_RUNNING: &str = "Crawler is not running.";

/// Bounds of `NameString`, the shape `StartCrawlerRequest$Name` and
/// `DeleteCrawlerRequest$Name` both target: `len 1..255` with the pattern
/// `^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$` (source: `smithy_query
/// shape=NameString`), which admits a space, a tab and non-ASCII letters. The rows below sit
/// on both published bounds of the length and inside it.
const NAME_MIN: usize = 1;
const NAME_MAX: usize = 255;

/// The bucket and prefix every crawl here reads, so the crawler whose run is held in flight
/// has real data behind its target.
const BUCKET: &str = "crawler-run-wording";
const PREFIX: &str = "data/";

/// Create the crawler the miss tables hold, so the store is populated.
async fn given_present_crawler(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateCrawler",
        &json!({
            "Name": PRESENT,
            "Role": ROLE,
            "DatabaseName": DATABASE,
            "Targets": { "S3Targets": [{ "Path": format!("s3://{BUCKET}/{PREFIX}") }] },
        }),
    )
    .await;
}

/// The names the miss rows address: absent, and spanning the length bounds and the characters
/// the name shape admits.
fn absent_names() -> Vec<(String, String)> {
    vec![
        ("never created".to_string(), "absent-crawler".to_string()),
        (
            "the shortest name the model admits".to_string(),
            "x".repeat(NAME_MIN),
        ),
        (
            "the longest name the model admits".to_string(),
            "l".repeat(NAME_MAX),
        ),
        (
            "a name with a space".to_string(),
            "absent crawler".to_string(),
        ),
        (
            "a name with a tab".to_string(),
            "absent\tcrawler".to_string(),
        ),
        (
            "a non-ASCII name".to_string(),
            "crawler-ausgeführt-日本".to_string(),
        ),
        (
            "differs from a stored crawler only in case".to_string(),
            PRESENT.to_uppercase(),
        ),
        (
            "differs from a stored crawler in one letter's case".to_string(),
            "present-Crawler".to_string(),
        ),
    ]
}

/// The names the delete-while-running rows create their crawler under: the same axes, minus
/// the rows about a name nothing holds (this table's crawler is held, and crawling).
fn held_names() -> Vec<(String, String)> {
    vec![
        ("a plain name".to_string(), "crawling-crawler".to_string()),
        (
            "the shortest name the model admits".to_string(),
            "s".repeat(NAME_MIN),
        ),
        (
            "the longest name the model admits".to_string(),
            "n".repeat(NAME_MAX),
        ),
        (
            "a name with a space".to_string(),
            "crawling crawler".to_string(),
        ),
        (
            "a name with a tab".to_string(),
            "crawling\tcrawler".to_string(),
        ),
        (
            "a non-ASCII name".to_string(),
            "crawler-ausgeführt-日本".to_string(),
        ),
    ]
}

// ---------------------------------------------------------------------------
// Starting a crawl of a crawler this account does not hold
// ---------------------------------------------------------------------------

/// `StartCrawler` for an absent crawler states the RUN surface's own miss: the fixed text
/// followed by the requested name and the fixed tail.
#[tokio::test]
async fn starting_an_absent_crawler_states_the_run_surfaces_own_sentence() {
    let router = emulator();
    given_present_crawler(&router).await;

    for (case, name) in absent_names() {
        let answer = refused(
            &router,
            &case,
            "StartCrawler",
            &json!({ "Name": &name }),
            "EntityNotFoundException",
        )
        .await;
        let actual = error_message(&answer);
        let expected = format!("Crawler with name {name} does not exist");
        assert_eq!(
            actual, expected,
            "case {case}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// The very same name read through the crawler's DEFINITION answers that read's own,
/// different sentence — which is what makes each refusal the operation's own wording rather
/// than one template reused across the service.
#[tokio::test]
async fn the_definition_read_states_its_own_sentence_for_the_same_absent_name() {
    let router = emulator();
    given_present_crawler(&router).await;

    for (case, name) in absent_names() {
        let start = error_message(
            &refused(
                &router,
                &case,
                "StartCrawler",
                &json!({ "Name": &name }),
                "EntityNotFoundException",
            )
            .await,
        );
        let read = error_message(
            &refused(
                &router,
                &case,
                "GetCrawler",
                &json!({ "Name": &name }),
                "EntityNotFoundException",
            )
            .await,
        );

        let expected_read = format!("Crawler entry with name {name} does not exist");
        assert_eq!(
            read, expected_read,
            "case {case}: expected the definition read's own sentence {expected_read:?}, got \
             {read:?}"
        );
        assert_ne!(
            start, read,
            "case {case}: the run surface and the definition read word the miss differently, \
             got {start:?} for both"
        );
    }
}

/// A refused start writes nothing a later caller sees: the addressed name still resolves to no
/// crawler, and the crawler the store does hold is still at rest with no run on it.
#[tokio::test]
async fn a_refused_start_leaves_the_store_as_it_was() {
    let router = emulator();
    given_present_crawler(&router).await;

    for (case, name) in absent_names() {
        refused(
            &router,
            &case,
            "StartCrawler",
            &json!({ "Name": &name }),
            "EntityNotFoundException",
        )
        .await;

        // Nothing was created under the requested name.
        refused(
            &router,
            &case,
            "GetCrawler",
            &json!({ "Name": &name }),
            "EntityNotFoundException",
        )
        .await;

        let held = ok(&router, "GetCrawler", &json!({ "Name": PRESENT })).await;
        assert_eq!(
            held.pointer("/Crawler/State").and_then(Value::as_str),
            Some(CRAWLER_STATE_READY),
            "case {case}: the stored crawler is still at rest, got {held}"
        );
        assert!(
            held.pointer("/Crawler/LastCrawl").is_none(),
            "case {case}: no crawl ran, so the stored crawler reports none, got {held}"
        );
    }
}

// ---------------------------------------------------------------------------
// Deleting a crawler whose crawl is in progress
// ---------------------------------------------------------------------------

/// `DeleteCrawler` for a crawler with a run in progress states the DELETE it refuses: the
/// fixed text runs straight into the requested name, with no separating space, before the
/// fixed tail. The crawler survives the refusal, and the delete is served once the clock has
/// brought the crawl to rest.
#[tokio::test]
async fn deleting_a_crawling_crawler_states_the_delete_it_refuses() {
    for (case, name) in held_names() {
        let (router, engine) = emulator_with_s3();
        stage(&router, BUCKET, &[("data/rows.csv", "id\n1\n")]).await;
        given_database(&router, DATABASE).await;
        given_crawler_over(
            &router,
            &name,
            json!([{ "Path": format!("s3://{BUCKET}/{PREFIX}") }]),
            json!({}),
        )
        .await;

        ok(&router, "StartCrawler", &json!({ "Name": &name })).await;
        // Held open, so the window in which the crawl is in progress is observable without
        // sleeping for it.
        set_due_instant(&engine, far_future());
        let running = ok(&router, "GetCrawler", &json!({ "Name": &name })).await;
        assert_eq!(
            running.pointer("/Crawler/State").and_then(Value::as_str),
            Some(CRAWLER_STATE_RUNNING),
            "case {case}: the crawl is in progress, got {running}"
        );

        let answer = refused(
            &router,
            &case,
            "DeleteCrawler",
            &json!({ "Name": &name }),
            "CrawlerRunningException",
        )
        .await;
        let actual = error_message(&answer);
        let expected = format!("Cannot delete crawler{name} while it's running");
        assert_eq!(
            actual, expected,
            "case {case}: expected {expected:?}, got {actual:?}"
        );

        // The refusal removed nothing: the crawler is still there, still crawling.
        let survived = ok(&router, "GetCrawler", &json!({ "Name": &name })).await;
        assert_eq!(
            survived.pointer("/Crawler/State").and_then(Value::as_str),
            Some(CRAWLER_STATE_RUNNING),
            "case {case}: the refused delete leaves the crawler where it was, got {survived}"
        );

        // Once the finish the clock owed is due, the very same delete is served.
        set_due_instant(&engine, already_past());
        let deleted = ok(&router, "DeleteCrawler", &json!({ "Name": &name })).await;
        assert_eq!(
            deleted,
            json!({}),
            "case {case}: DeleteCrawler reports no member of its own, got {deleted}"
        );
        refused(
            &router,
            &case,
            "GetCrawler",
            &json!({ "Name": &name }),
            "EntityNotFoundException",
        )
        .await;
    }
}

// ---------------------------------------------------------------------------
// Starting a crawl of a crawler whose crawl is already in progress
// ---------------------------------------------------------------------------

/// `StartCrawler` for a crawler whose crawl is already under way states the START's own
/// conflict: fixed text stating the run state it found, carrying no part of the request.
/// Every row below addresses a different name, so a sentence interpolating one would read
/// differently in each and fail them.
#[tokio::test]
async fn starting_a_crawling_crawler_states_the_run_state_it_found() {
    for (case, name) in held_names() {
        let (router, engine) = emulator_with_s3();
        stage(&router, BUCKET, &[("data/rows.csv", "id\n1\n")]).await;
        given_database(&router, DATABASE).await;
        given_crawler_over(
            &router,
            &name,
            json!([{ "Path": format!("s3://{BUCKET}/{PREFIX}") }]),
            json!({}),
        )
        .await;

        ok(&router, "StartCrawler", &json!({ "Name": &name })).await;
        // Held open, so the window in which the crawl is in progress is observable without
        // sleeping for it.
        set_due_instant(&engine, far_future());

        let answer = refused(
            &router,
            &case,
            "StartCrawler",
            &json!({ "Name": &name }),
            "CrawlerRunningException",
        )
        .await;
        let actual = error_message(&answer);
        assert_eq!(
            actual, ALREADY_RUNNING,
            "case {case}: expected {ALREADY_RUNNING:?}, got {actual:?}"
        );
        assert!(
            carries_nothing_of(&actual, &name),
            "case {case}: the sentence carries no part of the request, got {actual:?}"
        );

        // The sentence is the START's own: the delete of that very crawler is refused with the
        // same error class and a different sentence.
        let delete = error_message(
            &refused(
                &router,
                &case,
                "DeleteCrawler",
                &json!({ "Name": &name }),
                "CrawlerRunningException",
            )
            .await,
        );
        assert_ne!(
            actual, delete,
            "case {case}: the start and the delete word the conflict differently, got \
             {actual:?} for both"
        );

        // The refused start began nothing: once the finish the clock owed the FIRST crawl is
        // due, the crawler is back at rest.
        set_due_instant(&engine, already_past());
        let settled = ok(&router, "GetCrawler", &json!({ "Name": &name })).await;
        assert_eq!(
            settled.pointer("/Crawler/State").and_then(Value::as_str),
            Some(CRAWLER_STATE_READY),
            "case {case}: the owed finish brings the crawler back to rest, got {settled}"
        );
    }
}

/// Several crawlers crawling at once each earn the very SAME refusal: the sentence states the
/// run state the start found and nothing of the crawler it found it on, so a caller fanning
/// the start out over many crawlers reads one constant sentence back from all of them.
#[tokio::test]
async fn concurrent_starts_each_state_the_one_fixed_sentence() {
    let (router, engine) = emulator_with_s3();
    stage(&router, BUCKET, &[("data/rows.csv", "id\n1\n")]).await;
    given_database(&router, DATABASE).await;

    // The crawlers started together differ along the axes the name shape admits, so the
    // sentence is read off the request's name whatever that name is.
    let crawling: Vec<(String, String)> = held_names();
    for (_, name) in &crawling {
        given_crawler_over(
            &router,
            name,
            json!([{ "Path": format!("s3://{BUCKET}/{PREFIX}") }]),
            json!({}),
        )
        .await;
        ok(&router, "StartCrawler", &json!({ "Name": name })).await;
    }
    // Every crawl in flight is held open together, so all of them are in progress at once.
    set_due_instant(&engine, far_future());

    let mut sentences: Vec<String> = Vec::new();
    for (case, name) in &crawling {
        let answer = refused(
            &router,
            case,
            "StartCrawler",
            &json!({ "Name": name }),
            "CrawlerRunningException",
        )
        .await;
        let actual = error_message(&answer);
        assert_eq!(
            actual, ALREADY_RUNNING,
            "case {case}: expected {ALREADY_RUNNING:?}, got {actual:?}"
        );
        sentences.push(actual);
    }

    let mut distinct = sentences.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct,
        vec![ALREADY_RUNNING.to_string()],
        "case \"concurrent starts\": every refusal states the one fixed sentence, got \
         {sentences:?}"
    );
}

// ---------------------------------------------------------------------------
// Stopping a crawler with no crawl under way
// ---------------------------------------------------------------------------

/// `StopCrawler` for a crawler with no crawl to stop states the STOP's own refusal: the run
/// state it found, in fixed text that carries no part of the request. The rows address
/// crawlers whose names differ along every axis the name shape admits, so a sentence built
/// from the request's name would read differently in each while the one under test reads the
/// same; the crawler-MISS the same call answers for a name nothing holds reports a RESOURCE
/// and so names it, keeping the two refusals of this one operation distinguishable.
#[tokio::test]
async fn stopping_a_crawler_with_no_crawl_states_the_run_state_it_found() {
    let router = emulator();
    given_database(&router, DATABASE).await;
    for (_, name) in held_names() {
        given_crawler_over(
            &router,
            &name,
            json!([{ "Path": format!("s3://{BUCKET}/{PREFIX}") }]),
            json!({}),
        )
        .await;
    }

    for (case, name) in held_names() {
        let answer = refused(
            &router,
            &case,
            "StopCrawler",
            &json!({ "Name": &name }),
            "CrawlerNotRunningException",
        )
        .await;
        let actual = error_message(&answer);
        assert_eq!(
            actual, NOT_RUNNING,
            "case {case}: expected {NOT_RUNNING:?}, got {actual:?}"
        );
        assert!(
            carries_nothing_of(&actual, &name),
            "case {case}: the run-state refusal carries no part of the request, got {actual:?}"
        );
    }

    // The crawler this call cannot find at all is a DIFFERENT refusal of the same operation:
    // both name the crawler the request addressed, and each states its own thing about it —
    // the one above the run state it found, this one that there is no such crawler.
    for (case, name) in absent_names() {
        // One row of the miss table spells a name this suite's crawling table holds too, and
        // this store created it above: it is no miss here, so the row belongs to the table
        // that owns it.
        if held_names().iter().any(|(_, held)| held == &name) {
            continue;
        }
        let miss = error_message(
            &refused(
                &router,
                &case,
                "StopCrawler",
                &json!({ "Name": &name }),
                "EntityNotFoundException",
            )
            .await,
        );
        let expected_miss = format!("Crawler with name {name} does not exist");
        assert_eq!(
            miss, expected_miss,
            "case {case}: expected the crawl surface's own miss {expected_miss:?}, got {miss:?}"
        );
        assert_ne!(
            miss, NOT_RUNNING,
            "case {case}: the miss and the run-state refusal word the same name differently, \
             got {miss:?} for both"
        );
    }
}

/// The conflict a WRITE to the crawler's definition earns for the very same crawler is a
/// different sentence: neither operation borrows the other's wording.
#[tokio::test]
async fn the_definition_write_states_its_own_conflict_for_the_same_crawler() {
    let (router, engine) = emulator_with_s3();
    stage(&router, BUCKET, &[("data/rows.csv", "id\n1\n")]).await;
    given_database(&router, DATABASE).await;
    let name = "both-refusals";
    given_crawler_over(
        &router,
        name,
        json!([{ "Path": format!("s3://{BUCKET}/{PREFIX}") }]),
        json!({}),
    )
    .await;

    ok(&router, "StartCrawler", &json!({ "Name": name })).await;
    set_due_instant(&engine, far_future());

    let delete = error_message(
        &refused(
            &router,
            "a crawl in progress",
            "DeleteCrawler",
            &json!({ "Name": name }),
            "CrawlerRunningException",
        )
        .await,
    );
    let update = error_message(
        &refused(
            &router,
            "a crawl in progress",
            "UpdateCrawler",
            &json!({ "Name": name }),
            "CrawlerRunningException",
        )
        .await,
    );

    let expected_delete = format!("Cannot delete crawler{name} while it's running");
    assert_eq!(
        delete, expected_delete,
        "case \"a crawl in progress\": expected the delete's own sentence {expected_delete:?}, \
         got {delete:?}"
    );
    assert_ne!(
        delete, update,
        "case \"a crawl in progress\": the delete and the definition write word the conflict \
         differently, got {delete:?} for both"
    );
}
