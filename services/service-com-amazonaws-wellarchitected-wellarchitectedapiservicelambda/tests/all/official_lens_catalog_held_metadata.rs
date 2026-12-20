// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for ONE rule about the catalog metadata of a lens Amazon Web
//! Services publishes: every member of its summary that carries PUBLISHED data about the
//! lens — its `Description` and the `CreatedAt`/`UpdatedAt` pair — is reported exactly where
//! this emulator holds that lens's published datum, and reported not at all where it holds
//! none.
//!
//! None of the three can be computed from anything else the summary states: the text AWS
//! describes a lens with is not the lens's `LensName` in a sentence, and the instants AWS
//! published and last revised it at are not the day its `LensVersion` names. Every member of
//! `LensSummary` is optional (`smithy_query(query="shape", shape="LensSummary")`), so a lens
//! whose published datum this emulator does not hold carries no such member — rather than
//! text spelled over its name or an instant read off its version day, which a client cannot
//! tell apart from AWS's own data.
//!
//! The rules pinned here:
//!
//! 1. `ListLenses` reports each lens's `Description`, `CreatedAt` and `UpdatedAt` exactly
//!    where its catalog row holds them, with the published value; where the row holds none,
//!    the member is absent.
//! 2. `GetLens` describes the same lens the same way: the surfaces agree both about the
//!    published text and about its absence.
//! 3. Over the WHOLE AWS-official library: no summary reports an instant that is the start
//!    of a day — in particular not the start of the day its own `LensVersion` names, which is
//!    what an instant derived from that string would be.
//!
//! The rows differ along what rule 1 generalises over: the form of the published text (a
//! sentence of the lens's own, the catalog's short form over the lens's subject, a short
//! wording that is neither, and no published text at all), whether the lens has been revised
//! since it was created, whether its publication instants are held, and whether the version
//! it carries is one AWS publishes or this catalog's own content revision. They include
//! lenses this issue did not cite.
//!
//! SOURCE of every published value stated below: the data AWS's lens catalog publishes for
//! those lenses (<https://docs.aws.amazon.com/wellarchitected/latest/userguide/lenses.html>),
//! the same source `state::OFFICIAL_LENS_CATALOG` carries per row — published data about the
//! lens, the same for every account, Region and run, with no part taken from a request or
//! from state. It is stated here rather than read back out of the catalog under test, so a
//! row that drifts fails here.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client is the shared `super::workload_harness`.

use serde_json::Value;

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::workload_harness::{encode_path_segment, official_lens_arn, Client, SIGNED_REGION};

/// The page `ListLenses` is asked for: `MaxResults`'s modelled ceiling
/// (`@range(min: 1, max: 50)`), which holds the whole AWS-official library at once.
const FULL_PAGE: usize = 50;

/// Seconds in a day — what the start of a day is a multiple of, which is what rule 3 checks
/// a reported instant is not.
const SECONDS_PER_DAY: f64 = 86_400.0;

/// One lens of the AWS-official library, with the published data this emulator holds for it.
struct PublishedRow {
    /// The case name, and the `LensAlias` AWS names the lens by.
    case: &'static str,
    alias: &'static str,
    /// `LensSummary$Description`: the text AWS's lens catalog publishes for the lens, and
    /// `None` for a lens whose published text this emulator does not hold.
    description: Option<&'static str>,
    /// `LensSummary$CreatedAt` / `$UpdatedAt`: the instants AWS published and last revised
    /// the lens at, and `None` for a lens whose instants this emulator does not hold.
    created_at: Option<&'static str>,
    updated_at: Option<&'static str>,
}

/// Rule 1 and 2's rows.
const PUBLISHED_ROWS: &[PublishedRow] = &[
    // The framework lens: described with a sentence of its own, created years before the
    // version it carries now was published and revised since.
    PublishedRow {
        case: "revised-lens-described-with-its-own-sentence",
        alias: "wellarchitected",
        description: Some(
            "The AWS Well-Architected Framework Lens provides a set of foundational \
             questions for you to consider for all of your cloud architectures.",
        ),
        created_at: Some("2019-09-13T20:13:30Z"),
        updated_at: Some("2026-10-01T11:23:33Z"),
    },
    // A lens AWS describes in the catalog's SHORT FORM over the subject its name names, so
    // that form is published data of this lens rather than a form the catalog imposes.
    PublishedRow {
        case: "short-form-is-this-lenss-published-text",
        alias: "connectedmobility",
        description: Some("Best practices for Connected Mobility workload"),
        created_at: Some("2024-03-21T19:50:10Z"),
        updated_at: Some("2024-03-21T19:50:10Z"),
    },
    // A lens AWS describes in a short wording of its own: neither the short form nor a
    // paragraph.
    PublishedRow {
        case: "short-wording-of-its-own",
        alias: "genai",
        description: Some("Best practices for developing generative AI workloads on AWS"),
        created_at: Some("2025-04-16T17:47:48Z"),
        updated_at: Some("2025-04-16T17:47:48Z"),
    },
    // Two lenses whose publication instants this emulator holds and whose published text it
    // does not: they report the instants and no description at all.
    PublishedRow {
        case: "instants-held-text-not-held",
        alias: "government",
        description: None,
        created_at: Some("2024-03-21T18:30:54Z"),
        updated_at: Some("2024-03-21T18:30:54Z"),
    },
    PublishedRow {
        case: "another-lens-with-instants-but-no-text",
        alias: "healthcare",
        description: None,
        created_at: Some("2024-06-27T16:11:09Z"),
        updated_at: Some("2024-06-27T16:11:09Z"),
    },
    // A lens carried at this catalog's own content revision, whose published text and
    // instants it holds neither of: all three members are absent.
    PublishedRow {
        case: "nothing-published-held",
        alias: "iot",
        description: None,
        created_at: None,
        updated_at: None,
    },
    // ...and one carried at a version AWS publishes, to show the absence follows from the
    // data the row holds rather than from where its version came from.
    PublishedRow {
        case: "own-version-but-nothing-else-held",
        alias: "serverless",
        description: None,
        created_at: None,
        updated_at: None,
    },
];

/// One string member of a JSON object, `None` when the object carries none.
fn text(value: &Value, name: &str) -> Option<String> {
    value
        .get(name)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The instant `stamp` names, in epoch seconds — how restJson1 carries a `Timestamp`.
fn epoch_seconds(stamp: &str) -> f64 {
    ::aws_smithy_types::DateTime::from_str(stamp, ::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| panic!("a published instant must parse: {stamp:?} ({error})"))
        .as_secs_f64()
}

/// The catalog's short form over the subject `name` names: `Best practices for <subject>
/// workload`, the text a row that spelled its description from the lens's name would carry.
fn short_form(name: &str) -> String {
    format!(
        "{}{}{}",
        state::CATALOG_DESCRIPTION_PREFIX,
        name.strip_suffix(state::LENS_NAME_SUFFIX).unwrap_or(name),
        state::CATALOG_DESCRIPTION_SUFFIX
    )
}

/// `ListLenses` over the AWS-official half of the library, in one page.
async fn official_summaries(client: &Client, case: &str) -> Vec<Value> {
    let answer = client
        .send(
            "GET",
            &format!("/lenses?LensType=AWS_OFFICIAL&MaxResults={FULL_PAGE}"),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListLenses 200, got {answer:?}"
    );
    let summaries = answer
        .body
        .get("LensSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        summaries.len(),
        state::OFFICIAL_LENS_CATALOG.len(),
        "case {case:?}: expected one summary per catalog row, got {summaries:?}"
    );
    summaries
}

/// The summary of one lens among `summaries`, found by the ARN that identifies it.
fn summary_of(summaries: &[Value], alias: &str, case: &str) -> Value {
    let arn = official_lens_arn(SIGNED_REGION, alias);
    summaries
        .iter()
        .find(|summary| text(summary, "LensArn").as_deref() == Some(arn.as_str()))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: {alias:?} must be listed, got {summaries:?}"))
}

/// `GetLens`: `GET /lenses/{LensAlias}`.
async fn get_lens(client: &Client, alias: &str, case: &str) -> Value {
    let answer = client
        .send(
            "GET",
            &format!("/lenses/{}", encode_path_segment(alias)),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected GetLens 200, got {answer:?}"
    );
    answer.body.get("Lens").cloned().unwrap_or(Value::Null)
}

/// Rules 1 and 2, over [`PUBLISHED_ROWS`].
#[tokio::test]
async fn a_summary_reports_the_published_metadata_the_catalog_holds_and_no_other() {
    let client = Client::new();
    let summaries = official_summaries(&client, "library").await;

    for row in PUBLISHED_ROWS {
        let case = row.case;
        let summary = summary_of(&summaries, row.alias, case);

        // The published text, where this emulator holds it — and NO `Description` member
        // where it does not, rather than the short form over the lens's own name.
        assert_eq!(
            text(&summary, "Description").as_deref(),
            row.description,
            "case {case:?}: expected the text AWS publishes for this lens, got {summary:?}"
        );
        let name = text(&summary, "LensName").unwrap_or_default();
        if row.description != Some(short_form(&name).as_str()) {
            assert_ne!(
                text(&summary, "Description"),
                Some(short_form(&name)),
                "case {case:?}: a description is the lens's published text, never the short \
                 form over its name, got {summary:?}"
            );
        }

        // The publication instants, where this emulator holds them — and no instant at all
        // where it does not.
        for (member, published) in [("CreatedAt", row.created_at), ("UpdatedAt", row.updated_at)] {
            assert_eq!(
                summary.get(member).and_then(Value::as_f64),
                published.map(epoch_seconds),
                "case {case:?}: expected {member} {published:?}, got {summary:?}"
            );
        }
        assert!(
            row.created_at
                .zip(row.updated_at)
                .is_none_or(|(at, then)| epoch_seconds(at) <= epoch_seconds(then)),
            "case {case:?}: a lens is created no later than it is revised, got {summary:?}"
        );

        // Rule 2: the other surface that describes the lens describes it the same way,
        // absence included.
        let lens = get_lens(&client, row.alias, case).await;
        assert_eq!(
            text(&lens, "Description").as_deref(),
            row.description,
            "case {case:?}: GetLens must describe the lens as its catalog row does, got \
             {lens:?}"
        );
    }
}

/// Rule 3, over every lens of the AWS-official library.
#[tokio::test]
async fn no_official_summary_reports_an_instant_read_off_its_version_day() {
    let client = Client::new();
    let summaries = official_summaries(&client, "library").await;

    let mut with_instants = 0usize;
    for summary in &summaries {
        let case = text(summary, "LensArn").unwrap_or_default();
        let version = text(summary, "LensVersion").unwrap_or_default();
        let version_day = epoch_seconds(&format!("{version}T00:00:00Z"));
        for member in ["CreatedAt", "UpdatedAt"] {
            let Some(at) = summary.get(member).and_then(Value::as_f64) else {
                continue;
            };
            with_instants += 1;
            assert!(
                at % SECONDS_PER_DAY != 0.0,
                "case {case:?}: {member} is a published instant, not the start of a day, got \
                 {at} in {summary:?}"
            );
            assert_ne!(
                at, version_day,
                "case {case:?}: {member} must not be read off the day {version:?} names, got \
                 {summary:?}"
            );
        }
    }
    assert!(
        with_instants > 0,
        "case \"library\": the library must report the instants it holds, got {summaries:?}"
    );
}
