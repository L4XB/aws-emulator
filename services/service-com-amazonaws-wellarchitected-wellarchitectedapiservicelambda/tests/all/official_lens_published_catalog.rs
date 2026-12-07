// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for ONE rule about the AWS-OFFICIAL lens library `ListLenses`
//! publishes: every member of a `LensSummary` that describes the lens — its `LensVersion`,
//! its `Description` and the `CreatedAt`/`UpdatedAt` pair — and the POSITION of the lens in
//! the library are that lens's own published catalog data, never a value shared by the
//! catalog, a timestamp read off another member or a text spelled from the lens's name.
//!
//! The model carries none of this: `LensSummary$LensVersion` is only `@length(1, 32)`,
//! `$Description` only `@length(1, 1024)`, `$CreatedAt`/`$UpdatedAt` only timestamps, and
//! `ListLensesOutput$LensSummaries` publishes no order
//! (`smithy_query(query="shape", shape="LensSummary")`), so the rules pinned here are about
//! WHERE each value comes from:
//!
//! 1. Each lens AWS publishes is listed with the version, the two instants and the
//!    description AWS's lens catalog publishes for THAT lens: the versions differ from one
//!    another, the instants are instants of the lens's own rather than the start of the day
//!    its version names, and the description is the lens's own wording in whichever form
//!    AWS publishes it.
//! 2. The library is served in the order AWS's lens catalog publishes it, whatever page
//!    size the caller asks for, and following `NextToken` walks that one order exactly once.
//! 3. The enumeration key the `NextToken` carries orders the official lenses by their
//!    position in that published library, so paging cannot reorder it.
//!
//! The rows differ along what each rule generalises over: rule 1's rows are the lenses whose
//! published metadata AWS's catalog discloses, which differ in version, in description form
//! (the catalog's short form, a paragraph, and a short wording of AWS's own) and in whether
//! the lens has been revised since it was created; rule 2 runs over page sizes from one lens
//! per page to the whole library in one; rule 3 over every consecutive pair of catalog rows
//! plus the two lenses that sit outside the carried rows.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client is the shared `super::workload_harness`.

use serde_json::Value;
use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::workload_harness::{official_lens_arn, Client, SIGNED_REGION};

/// How many seconds a day holds — what the start of a day is a multiple of, which is what
/// rule 1 checks a published instant is NOT.
const SECONDS_PER_DAY: f64 = 86_400.0;

/// One lens of the AWS-official library, as AWS's lens catalog publishes it.
struct PublishedLens {
    /// The `LensAlias` AWS names the lens by, which is also this row's case name.
    alias: &'static str,
    /// `LensSummary$LensName`.
    name: &'static str,
    /// `LensSummary$LensVersion`.
    version: &'static str,
    /// `LensSummary$CreatedAt`, in epoch seconds.
    created_at: f64,
    /// `LensSummary$UpdatedAt`, in epoch seconds.
    updated_at: f64,
    /// `LensSummary$Description`, whole.
    description: &'static str,
    /// Whether that description is the catalog's short form over the subject the
    /// `LensName` names (`state::CATALOG_DESCRIPTION_PREFIX` …
    /// `state::CATALOG_DESCRIPTION_SUFFIX`) — a property of the LENS, which is why it is a
    /// column here rather than a rule over the catalog.
    short_form: bool,
}

/// The lenses whose published catalog metadata AWS's library discloses: each lens's own
/// version, its creation and last-revision instants and its description.
///
/// SOURCE: the AWS-official lens library as AWS's `ListLenses` serves it. The model
/// enumerates no catalog, so these are published data about the lenses, the same for every
/// account, Region and run — not values of one run. They are spelled out here rather than
/// read back out of the catalog under test, so a row that drifts fails here.
const PUBLISHED_LENSES: &[PublishedLens] = &[
    // The framework lens: published at a version of its own, and REVISED since it was
    // created, so its two instants differ.
    PublishedLens {
        alias: "wellarchitected",
        name: "AWS Well-Architected Framework",
        version: "2025-02-25",
        created_at: 1_568_405_610.0,
        updated_at: 1_790_853_813.0,
        description: "The AWS Well-Architected Framework Lens provides a set of foundational \
                      questions for you to consider for all of your cloud architectures.",
        short_form: false,
    },
    // A lens AWS describes in the catalog's short form, published at an instant of its own
    // inside a day the version string does not name.
    PublishedLens {
        alias: "connectedmobility",
        name: "Connected Mobility Lens",
        version: "2024-03-26",
        created_at: 1_711_050_610.0,
        updated_at: 1_711_050_610.0,
        description: "Best practices for Connected Mobility workload",
        short_form: true,
    },
    // Three lenses AWS describes with the paragraph that lens's own documentation opens
    // with, each published at its own instant.
    PublishedLens {
        alias: "containerbuild",
        name: "Container Build Lens",
        version: "2024-03-26",
        created_at: 1_711_463_669.0,
        updated_at: 1_711_463_669.0,
        description: "The Container Build Lens will focus specifically on the container \
                      design and build process. Topics such as best practices for container \
                      orchestration architecture design principals and general best \
                      practices in software development are considered out of scope for this \
                      lens. These topics are addressed in other AWS publications. See the \
                      Resources sections under Pillars of the Well-Architected Framework for \
                      more information.",
        short_form: false,
    },
    PublishedLens {
        alias: "dataanalytics",
        name: "Data Analytics Lens",
        version: "2024-03-26",
        created_at: 1_711_460_006.0,
        updated_at: 1_711_460_006.0,
        description: "The Data Analytics Lens contains insights that AWS has gathered from \
                      real-world case studies, and helps you learn the key design elements \
                      of well-architected analytics workloads along with recommendations for \
                      improvement. The document is intended for IT architects, developers, \
                      and team members who build and operate analytics systems.",
        short_form: false,
    },
    PublishedLens {
        alias: "devops",
        name: "DevOps Lens",
        version: "2024-03-26",
        created_at: 1_711_049_123.0,
        updated_at: 1_711_049_123.0,
        description: "The DevOps Lens for the AWS Well-Architected Framework follows the AWS \
                      DevOps Sagas as featured in the Well-Architected DevOps Guidance \
                      whitepaper. This lens provides a focused approach to integrating \
                      DevOps principles and practices into your organization and AWS \
                      workloads.",
        short_form: false,
    },
    // A lens published at a version of its own later than the ones above, described with
    // the sentence AWS's catalog publishes for it.
    PublishedLens {
        alias: "financialservices",
        name: "Financial Services Industry Lens",
        version: "2024-06-27",
        created_at: 1_719_497_854.0,
        updated_at: 1_719_497_854.0,
        description: "The Financial Services Industry Lens identifies best practices for \
                      security, data privacy, and resiliency that are intended to address \
                      the requirements of financial institutions and their regulators.",
        short_form: false,
    },
    // A lens whose published instant falls BEFORE the day its version names, and whose
    // description is a short wording of AWS's own: neither the catalog's short form nor a
    // paragraph.
    PublishedLens {
        alias: "genai",
        name: "Generative AI Lens",
        version: "2025-04-17",
        created_at: 1_744_825_668.0,
        updated_at: 1_744_825_668.0,
        description: "Best practices for developing generative AI workloads on AWS",
        short_form: false,
    },
];

/// The order AWS's lens catalog publishes the library in — the order `ListLenses` serves
/// its AWS-official summaries in.
///
/// SOURCE: the AWS-official library as AWS serves it, which leads with the framework lens
/// and places the Generative AI lens ahead of the Games Industry lens (so the order is not
/// the aliases' own). The rows AWS's position for is not disclosed follow the last one it
/// is, in alias order; a lens this emulator carries no content for is not published at all,
/// so it is absent here as it is from the library.
pub(crate) const PUBLISHED_CATALOG_ORDER: &[&str] = &[
    "wellarchitected",
    "connectedmobility",
    "containerbuild",
    "dataanalytics",
    "devops",
    "financialservices",
    "genai",
    "games",
    "healthcareindustry",
    "iot",
    "machinelearning",
    "migration",
    "sap",
    "serverless",
    "softwareasaservice",
];

/// The page sizes rule 2 walks the library at: one lens per page, two, a page shorter than
/// the library, exactly as long as it, and `MaxResults`'s modelled ceiling
/// (`@range(min: 1, max: 50)`).
const PAGE_SIZES: [usize; 5] = [1, 2, 7, 15, 50];

/// One member of a JSON object as a string, empty when the object carries none.
fn text(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The instant `stamp` names (`YYYY-MM-DDTHH:MM:SSZ`), in epoch seconds.
fn instant_epoch_seconds(stamp: &str) -> f64 {
    ::aws_smithy_types::DateTime::from_str(stamp, ::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| panic!("a published instant must be a date and time: {stamp:?} ({error})"))
        .as_secs_f64()
}

/// The start of the day `day` names (`YYYY-MM-DD`), in epoch seconds — the value a published
/// instant must NOT be read off.
fn day_start_epoch_seconds(day: &str) -> f64 {
    instant_epoch_seconds(&format!("{day}T00:00:00Z"))
}

/// The catalog's short form over the subject `name` names: `Best practices for <subject>
/// workload`.
fn short_form(name: &str) -> String {
    format!(
        "{}{}{}",
        state::CATALOG_DESCRIPTION_PREFIX,
        name.strip_suffix(state::LENS_NAME_SUFFIX).unwrap_or(name),
        state::CATALOG_DESCRIPTION_SUFFIX
    )
}

/// Every AWS-official `LensSummary`, walked at `page_size` lenses per page by following
/// `NextToken` to the end, in the order the pages served them.
async fn official_library(client: &Client, page_size: usize, case: &str) -> Vec<Value> {
    let mut collected: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut uri = format!("/lenses?LensType=AWS_OFFICIAL&MaxResults={page_size}");
        if let Some(cursor) = &token {
            uri.push_str("&NextToken=");
            uri.push_str(cursor);
        }
        let answer = client.send("GET", &uri, None).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected ListLenses 200, got {answer:?}"
        );
        let page = answer
            .body
            .get("LensSummaries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            !page.is_empty() && page.len() <= page_size,
            "case {case:?}: a page holds between one and {page_size} summaries, got {}",
            page.len()
        );
        collected.extend(page);
        token = answer
            .body
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            return collected;
        }
        assert!(
            collected.len() <= PUBLISHED_CATALOG_ORDER.len(),
            "case {case:?}: paging must terminate, got {} summaries",
            collected.len()
        );
    }
}

/// Rule 1, over every lens whose published metadata AWS's catalog discloses.
#[tokio::test]
async fn every_published_lens_is_listed_with_its_own_version_instants_and_description() {
    let client = Client::new();
    let library = official_library(&client, 50, "catalog").await;

    let mut versions: Vec<String> = Vec::new();
    for lens in PUBLISHED_LENSES {
        let case = lens.alias;
        let summary = library
            .iter()
            .find(|summary| text(summary, "LensAlias") == lens.alias)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the lens must be listed, got {library:?}"));

        assert_eq!(
            text(&summary, "LensName"),
            lens.name,
            "case {case:?}: expected this lens's published name, got {summary:?}"
        );
        assert_eq!(
            text(&summary, "LensArn"),
            official_lens_arn(SIGNED_REGION, lens.alias),
            "case {case:?}: expected the partition-global official ARN, got {summary:?}"
        );
        assert_eq!(
            text(&summary, "LensVersion"),
            lens.version,
            "case {case:?}: expected the version AWS publishes this lens at, got {summary:?}"
        );
        assert_eq!(
            text(&summary, "Description"),
            lens.description,
            "case {case:?}: expected the description AWS's catalog publishes for this lens, \
             got {summary:?}"
        );
        // The description's FORM is the lens's, so a lens AWS words itself is not reported
        // in the catalog's short form, and one AWS publishes in that form is.
        assert_eq!(
            text(&summary, "Description") == short_form(lens.name),
            lens.short_form,
            "case {case:?}: expected short form: {}, got {summary:?}",
            lens.short_form
        );

        let created = summary.get("CreatedAt").and_then(Value::as_f64);
        let updated = summary.get("UpdatedAt").and_then(Value::as_f64);
        assert_eq!(
            created,
            Some(lens.created_at),
            "case {case:?}: expected the instant AWS created this lens, got {summary:?}"
        );
        assert_eq!(
            updated,
            Some(lens.updated_at),
            "case {case:?}: expected the instant AWS last revised this lens, got {summary:?}"
        );
        // Each instant the RESPONSE carried is the lens's own: an instant inside a day
        // rather than the start of the day its version string names, which is what a
        // derived pair would report.
        let reported_version = text(&summary, "LensVersion");
        for (member, at) in [("CreatedAt", created), ("UpdatedAt", updated)] {
            let at = at.unwrap_or_default();
            assert!(
                (at % SECONDS_PER_DAY) > 0.0,
                "case {case:?}: {member} is a published instant, not the start of a day, got \
                 {at}"
            );
            assert!(
                (at - day_start_epoch_seconds(&reported_version)).abs() > 0.0,
                "case {case:?}: {member} must not be read off the day {reported_version:?} \
                 names, got {at}"
            );
        }
        assert!(
            created.zip(updated).is_some_and(|(at, then)| at <= then),
            "case {case:?}: a lens is created no later than it is revised, got {summary:?}"
        );

        // A version AWS publishes for a lens is that lens's own, so it is not the revision
        // this catalog reports for a lens it holds no published version of.
        assert_ne!(
            reported_version,
            state::AUTHORED_CONTENT_REVISION,
            "case {case:?}: a published version is the lens's own, got {summary:?}"
        );
        versions.push(reported_version);
    }

    // … and those versions are not one value shared by the library: the rows above report
    // several, which is what tells a client a review pinned at one lens's version apart
    // from another's.
    versions.sort_unstable();
    versions.dedup();
    assert!(
        versions.len() >= 3,
        "case \"catalog\": the published lenses report their own versions, got {versions:?}"
    );

    // A listing is a REPORT: a second read answers exactly the same library.
    let again = official_library(&client, 50, "re-read").await;
    assert_eq!(
        again, library,
        "case \"re-read\": listing the library again must answer the same summaries"
    );
}

/// Rule 2, over the page sizes of [`PAGE_SIZES`].
#[tokio::test]
async fn the_library_is_served_in_the_published_catalog_order_at_every_page_size() {
    let client = Client::new();

    for page_size in PAGE_SIZES {
        let case = format!("MaxResults={page_size}");
        let served: Vec<String> = official_library(&client, page_size, &case)
            .await
            .iter()
            .map(|summary| text(summary, "LensAlias"))
            .collect();
        let expected: Vec<String> = PUBLISHED_CATALOG_ORDER
            .iter()
            .map(|alias| (*alias).to_string())
            .collect();
        assert_eq!(
            served, expected,
            "case {case:?}: the library must be served in the published catalog order, got \
             {served:?}"
        );
    }

    // The ordering is AWS's published one rather than the aliases' own, which is what the
    // two lenses whose alias order and published order disagree show.
    let position = |alias: &str| PUBLISHED_CATALOG_ORDER.iter().position(|row| *row == alias);
    let (genai, games) = (position("genai"), position("games"));
    assert!(
        genai.zip(games).is_some_and(|(before, after)| before < after),
        "case \"published-order\": the Generative AI lens precedes the Games Industry lens, \
         got {genai:?} and {games:?}"
    );
}

/// Rule 3, at the enumeration key the `NextToken` carries: over every consecutive pair of
/// catalog rows, plus a published alias the catalog carries no row for and a custom lens.
#[test]
fn the_catalog_key_orders_the_official_lenses_by_their_published_position() {
    let key = |alias: &str| state::lens_catalog_key(state::LENS_TYPE_AWS_OFFICIAL, alias);

    assert_eq!(
        state::OFFICIAL_LENS_CATALOG.len(),
        PUBLISHED_CATALOG_ORDER.len(),
        "the catalog must carry every lens the published library holds, got {} rows",
        state::OFFICIAL_LENS_CATALOG.len()
    );
    for (index, official) in state::OFFICIAL_LENS_CATALOG.iter().enumerate() {
        assert_eq!(
            PUBLISHED_CATALOG_ORDER.get(index).copied(),
            Some(official.alias),
            "case {:?}: the row must sit where AWS publishes the lens, got position {index}",
            official.alias
        );
        assert_eq!(
            state::official_lens_position(official.alias),
            Some(index),
            "case {:?}: the catalog must report the row's own position",
            official.alias
        );
    }

    for pair in state::OFFICIAL_LENS_CATALOG.windows(2) {
        let (before, after) = (pair[0].alias, pair[1].alias);
        assert!(
            key(before) < key(after),
            "case {before:?}/{after:?}: the key must order the rows as the catalog does, got \
             {:?} and {:?}",
            key(before),
            key(after)
        );
    }

    // A published alias this catalog carries no content for sorts after every row it does
    // carry, and a custom lens after every official one: the key stays a total order, so a
    // cursor cannot skip or repeat a lens.
    let uncarried = "mergersandacquisitions";
    assert_eq!(
        state::official_lens_position(uncarried),
        None,
        "case {uncarried:?}: the catalog carries no row for this alias"
    );
    let last = state::OFFICIAL_LENS_CATALOG
        .last()
        .map(|official| key(official.alias))
        .unwrap_or_default();
    assert!(
        key(uncarried) > last,
        "case {uncarried:?}: an uncarried alias sorts after every carried row, got {:?}",
        key(uncarried)
    );
    let custom = state::lens_catalog_key(
        "CUSTOM_SELF",
        "arn:aws:wellarchitected:us-west-2:123456789012:lens/0123",
    );
    assert!(
        custom > key(uncarried),
        "case \"custom\": a custom lens sorts after every official one, got {custom:?}"
    );
}
