// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows the catalog serves for the appliance, private-CA-enrolment, computing,
//! personalization, speech, infrastructure-template, recycle-bin and private-re:Post service
//! codes, over the wire.
//!
//! THE RULE: the catalog `ListAWSDefaultServiceQuotas` serves for a `ServiceCode` is the catalog
//! AWS publishes for that code — row for row and member for member. A code AWS publishes a quota
//! under answers a row, and the row answered under a code carries the `QuotaName`, `Value`,
//! `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and `Description` AWS publishes
//! UNDER THAT CODE: never a neighbour's figure, never a member dropped. A code that resolves to
//! nothing makes a quota that exists in AWS look nonexistent, an empty `Quotas` list for a
//! registered code reads as "this service publishes no quotas", and a limit restated here makes a
//! client plan around a rate AWS never published — which is the fault this suite exists to catch.
//!
//! The rows below span what the rule generalises over rather than one recorded response: eight
//! service codes; limits from 1 to 500000000; rows published both ways round on `Adjustable`; a
//! measured row carrying a unit other than `None` beside the unitless counts; per-API rates over a
//! one-second window, a metered count over the five-minute resource-count window, and rows
//! publishing no window at all; series counting one API's calls, a series counting the work those
//! calls start under no usage class at all, and a series counting a resource; and planes counted
//! per account, per Region, per device, per package, per service, per template and per connector.
//!
//! SOURCE for every expectation: AWS's published default-quota data for each `ServiceCode` (what
//! `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports) as the
//! recorded listing of that code states it — which `QuotaCode` publishes which quota, the name
//! AWS words it with, its limit, its unit, its adjustability, the window and `AWS/Usage`
//! dimensions of a measured row, and the sentence published under a code — which is where
//! `src/state/quota_rows/<code>.rs` takes each row from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and the
//! `@length 0..350` bound asserted on every served sentence.
//!
//! A row whose own published sentence no source available here states carries the sentence of its
//! own CLASS or none at all, which is this catalog's choice rather than a published fact, so this
//! suite pins the sentences whose text is sourced — one from each of the eight catalogs — and only
//! bounds every other.
//!
//! One sentence this suite USED to pin is gone: panorama `L-02C701B0` was pinned as a sourced
//! sentence, and the recorded listing of that code reports it as a divergence
//! (`$.Quotas[QuotaCode="L-02C701B0"].Description`), so the text pinned here was not the one AWS
//! publishes. That row now carries the sentence of its service's class, which is unsourced, so it
//! is bounded rather than pinned — the pin is retired because the evidence contradicted it, not to
//! let a change through.
//!
//! The harness (`call_count`, `client`, `default_quotas`, `default_quotas_by_code`, `emulator`,
//! `pinned_sentence`, `published_row`, `resource_count`, `served_facts`,
//! `DESCRIPTION_MAX_LENGTH`) is the one `quota_workflow.rs` owns, so this suite keeps no second
//! copy of it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, default_quotas, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The `AWS/Usage` display names the metered rows below are published under.
const PCS_USAGE: &str = "PCS";
const POLLY_USAGE: &str = "Polly";

/// The service codes this suite reads.
const SERVICES: &[&str] = &[
    "panorama",
    "pca-connector-scep",
    "pcs",
    "personalize",
    "polly",
    "proton",
    "rbin",
    "repostspace",
];

/// The table this suite pins.
const ROWS: &[PublishedRow] = &[
    // panorama — the package, application, artifact-SIZE, deployment and asset planes beside the
    // three control-plane rates, every one of them published as fixed and over no window at all.
    // The control-plane rates are published at ONE request a second, far below the deployment
    // plane's figure; the package and deployment planes are the rows of this catalog whose own
    // sentences are sourced, and both are worded in the one voice this service publishes.
    published_row("panorama", "L-060C17BA", "Node packages", 50.0)
        .fixed()
        .describe(
            "The maximum number of node packages that you can create in this account in the \
             current AWS Region.",
        ),
    published_row("panorama", "L-90577688", "Applications per device", 10.0).fixed(),
    published_row("panorama", "L-BB504503", "Package artifact size", 8.0)
        .unit("Gigabytes")
        .fixed(),
    published_row("panorama", "L-F66DA511", "Rate of deployments", 200.0)
        .fixed()
        .describe(
            "The maximum number of times that you can deploy an application per day, per device.",
        ),
    published_row(
        "panorama",
        "L-02C701B0",
        "Rate of DescribePackage API requests",
        1.0,
    )
    .fixed(),
    published_row(
        "panorama",
        "L-601BD122",
        "Rate of CreateNodeFromTemplateJob API requests",
        1.0,
    )
    .fixed(),
    published_row("panorama", "L-2D9523BB", "Assets per package", 50.0).fixed(),
    published_row(
        "panorama",
        "L-BFD4B771",
        "Rate of ProvisionDevice API requests",
        1.0,
    )
    .fixed(),
    // pca-connector-scep — per-API rates of the enrolment protocol, published over a one-second
    // window with no usage series at all, each operation at a rate of its own: the challenge the
    // connector mints and the connector delete far below the certificate read, the tag write far
    // above it. The enrolment request is the row whose own sentence is sourced, and it words the
    // plane as what the CONNECTOR serves rather than what an account may ask for.
    published_row(
        "pca-connector-scep",
        "L-2F85730F",
        "Rate of GetChallengeMetadata requests",
        5.0,
    )
    .period(1, "SECOND"),
    published_row(
        "pca-connector-scep",
        "L-5967BA28",
        "Rate of GetCACert requests",
        20.0,
    )
    .period(1, "SECOND"),
    published_row(
        "pca-connector-scep",
        "L-A0B79F1B",
        "Rate of PKCSReq requests",
        10.0,
    )
    .period(1, "SECOND")
    .describe(
        "The maximum number of PKCSReq requests per second that your connector can perform in \
         the current Region.",
    ),
    published_row(
        "pca-connector-scep",
        "L-A87A2654",
        "Rate of DeleteConnector requests",
        5.0,
    )
    .period(1, "SECOND"),
    published_row(
        "pca-connector-scep",
        "L-F4B10249",
        "Rate of TagResource requests",
        50.0,
    )
    .period(1, "SECOND"),
    published_row(
        "pca-connector-scep",
        "L-F76F0010",
        "Rate of CreateChallenge requests",
        5.0,
    )
    .period(1, "SECOND"),
    // pcs — the CLUSTER plane of the account: a count of resources, so it is metered by that
    // plane's own resource-count series and carries the window those counts are published over
    // rather than a rate window, and its sentence names the Region the clusters are counted in.
    published_row("pcs", "L-0ADE95E3", "Clusters", 5.0)
        .period(5, "MINUTE")
        .metered(resource_count(PCS_USAGE, "Cluster"))
        .describe("The maximum number of clusters per Region."),
    // personalize — per-API rates published at one request a second and as NOT adjustable, beside
    // the TRAINING plane this service counts records on, which publishes no window at all.
    published_row(
        "personalize",
        "L-1B982452",
        "Rate of CreateSolutionVersion requests",
        1.0,
    )
    .fixed()
    .period(1, "SECOND"),
    published_row(
        "personalize",
        "L-3A79BA38",
        "Rate of ListRecipes requests",
        1.0,
    )
    .fixed()
    .period(1, "SECOND"),
    published_row(
        "personalize",
        "L-76C4D7A9",
        "Rate of UpdateDataset requests",
        1.0,
    )
    .fixed()
    .period(1, "SECOND"),
    published_row(
        "personalize",
        "L-AE7FD4E5",
        "Rate of ListCampaigns requests",
        1.0,
    )
    .fixed()
    .period(1, "SECOND"),
    published_row(
        "personalize",
        "L-D1699476",
        "Rate of CreateEventTracker requests",
        1.0,
    )
    .fixed()
    .period(1, "SECOND"),
    published_row(
        "personalize",
        "L-D551DB19",
        "Rate of DescribeAlgorithm requests",
        1.0,
    )
    .fixed()
    .period(1, "SECOND")
    .describe("The maximum number of DescribeAlgorithm requests that you can make per second."),
    published_row(
        "personalize",
        "L-E30A1A43",
        "Number of action interactions for model training",
        500_000_000.0,
    )
    .fixed(),
    // polly — the BILLED CHARACTERS of a task and of a synchronous call, counted over no window at
    // all, beside the task rates: the standard engine's task rate is metered by the call-count
    // series CloudWatch publishes that engine's calls under rather than by the operation's name,
    // and the task READS by the series of the tasks themselves, published under no usage class.
    published_row(
        "polly",
        "L-4F5CB3F8",
        "StartSpeechSynthesisTask billed characters count",
        100_000.0,
    ),
    published_row(
        "polly",
        "L-5C825113",
        "Rate of GetSpeechSynthesisTask and ListSpeechSynthesisTasks requests",
        10.0,
    )
    .period(1, "SECOND")
    .metered(call_count(POLLY_USAGE, "SpeechSynthesisTasks").without_class()),
    published_row(
        "polly",
        "L-BE18DBC0",
        "Rate of StartSpeechSynthesisTask (standard) requests",
        10.0,
    )
    .period(1, "SECOND")
    .metered(call_count(POLLY_USAGE, "StartSpeechSynthesisTaskStandard")),
    published_row(
        "polly",
        "L-E5FC9343",
        "SynthesizeSpeech billed character count",
        3000.0,
    )
    .describe(
        "Maximum size of the SynthesizeSpeech input text in billed characters. SSML tags are not \
         counted as billed characters. Applies to all engines.",
    ),
    published_row(
        "polly",
        "L-F041F337",
        "Rate of StartSpeechSynthesisTask (generative) requests",
        10.0,
    )
    .period(1, "SECOND"),
    // proton — the service, template, component, template-version and environment planes of the
    // account at one allowance, the connections of one environment account beside them, and the
    // instance plane of ONE service far below them, whose own sentence is sourced and is the form
    // this catalog words every row in.
    published_row("proton", "L-1C8983C3", "Services per account", 1000.0),
    published_row("proton", "L-37A692EA", "Environments per account", 1000.0),
    published_row("proton", "L-405DC02B", "Templates per account", 1000.0),
    published_row(
        "proton",
        "L-6CC8209C",
        "Environment account connections per environment account",
        1000.0,
    ),
    published_row("proton", "L-8FBB60E3", "Components per account", 1000.0),
    published_row(
        "proton",
        "L-A1B6A95A",
        "Template versions per template",
        1000.0,
    ),
    published_row("proton", "L-E8182F7E", "Service instances per service", 20.0)
        .describe("Maximum number of service instances per service"),
    // rbin — the whole catalog: the rules of the Region and the tags of ONE rule, both fixed and
    // both described in the counted-plane sentence around their own plane.
    published_row("rbin", "L-629917A2", "Rules per Region", 250.0)
        .fixed()
        .describe("The maximum number of rules per Region."),
    published_row("rbin", "L-BCC6359E", "Tags per rule", 50.0)
        .fixed()
        .describe("The maximum number of tags per rule."),
    // repostspace — the two rate planes this service publishes per operation: the steady rate of
    // its requests and the rate that operation's token bucket refills at, every one of them
    // published as NOT adjustable. The tag-write refill is the row whose own sentence is sourced.
    published_row(
        "repostspace",
        "L-173CE406",
        "Token refill rate for DeregisterAdmin API requests",
        10.0,
    )
    .fixed()
    .period(1, "SECOND"),
    published_row(
        "repostspace",
        "L-48DDB811",
        "Token refill rate for ListSpaces API requests",
        10.0,
    )
    .fixed()
    .period(1, "SECOND"),
    published_row(
        "repostspace",
        "L-5DA8E4B2",
        "Rate of RegisterAdmin API requests",
        100.0,
    )
    .fixed()
    .period(1, "SECOND"),
    published_row(
        "repostspace",
        "L-69C945E4",
        "Token refill rate for TagResource API requests",
        10.0,
    )
    .fixed()
    .period(1, "SECOND")
    .describe("TagResource throttle token refill rate per second."),
    published_row(
        "repostspace",
        "L-6E628E2D",
        "Rate of TagResource API requests",
        10.0,
    )
    .fixed()
    .period(1, "SECOND"),
    published_row(
        "repostspace",
        "L-A3894671",
        "Rate of SendInvites API requests",
        1.0,
    )
    .fixed()
    .period(1, "SECOND"),
    published_row(
        "repostspace",
        "L-E68D3B02",
        "Token refill rate for CreateSpace API requests",
        1.0,
    )
    .fixed()
    .period(1, "SECOND"),
];

/// RULE: each of these codes answers the quota published UNDER IT, with every member AWS
/// publishes for it, through the listing and through the single default read alike.
#[tokio::test]
async fn each_code_answers_the_row_published_under_it() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here are
    // the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        let mut catalogs = BTreeMap::new();
        for service_code in SERVICES {
            catalogs.insert(
                *service_code,
                default_quotas_by_code(&caller, service_code).await,
            );
        }

        for row in ROWS {
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let catalog = &catalogs[row.service_code];
            let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
                panic!(
                    "case {case}: a code this service publishes resolves to a row, got none among \
                     {:?}",
                    catalog.keys().collect::<Vec<_>>()
                )
            });

            let wanted = row.expected_facts();
            assert_eq!(
                served_facts(listed),
                wanted,
                "case {case}: expected {wanted}, got {listed}"
            );
            assert_eq!(
                listed["QuotaArn"],
                json!(format!(
                    "arn:aws:servicequotas:{region}::{}/{}",
                    row.service_code, row.quota_code
                )),
                "case {case}: an AWS-default quota's ARN names the Region, the service code and \
                 the quota code, got {listed}"
            );

            let single = caller
                .ok(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
                )
                .await["Quota"]
                .clone();
            assert_eq!(
                &single, listed,
                "case {case}: the single default read returns the record the listing carries, got \
                 {single}"
            );
        }
    }
}

/// RULE: a row publishes the WHOLE sentence AWS publishes under its own code, word for word, and
/// every sentence the catalog serves fits the modelled bound.
#[tokio::test]
async fn a_row_publishes_the_whole_sentence_its_code_carries() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    let mut pinned = 0_usize;
    for service_code in SERVICES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        for (quota_code, quota) in &catalog {
            let case = format!("{service_code}/{quota_code}");
            let served = quota["Description"].as_str();
            assert!(
                served.unwrap_or_default().chars().count() <= DESCRIPTION_MAX_LENGTH,
                "case {case}: a published sentence fits the modelled bound, got {} characters",
                served.unwrap_or_default().chars().count()
            );

            if let Some(expected) = ROWS
                .iter()
                .find(|row| {
                    row.service_code == *service_code && row.quota_code == quota_code.as_str()
                })
                .and_then(pinned_sentence)
            {
                assert_eq!(
                    served,
                    Some(expected),
                    "case {case}: expected the sentence published under this code, got {served:?}"
                );
                pinned += 1;
            }
        }
    }

    assert_eq!(
        pinned,
        ROWS.iter().filter_map(pinned_sentence).count(),
        "expected every pinned sentence to be served"
    );
}

/// RULE: a `ServiceCode` AWS publishes default quotas for answers them, so a code the inventory
/// registers never answers an empty `Quotas` list.
#[tokio::test]
async fn a_registered_code_publishes_the_catalog_aws_publishes_for_it() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    for service_code in SERVICES {
        let listed = default_quotas(&caller, service_code).await;
        assert!(
            !listed.is_empty(),
            "case {service_code}: a code AWS publishes quotas for answers rows, got an empty \
             listing"
        );
    }
}

/// RULE: a quota belongs to ONE service code, so a code of one of these services resolves
/// nothing under another.
#[tokio::test]
async fn a_code_resolves_under_its_own_service_code_only() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

    let mut catalogs = BTreeMap::new();
    for service_code in SERVICES {
        catalogs.insert(
            *service_code,
            default_quotas_by_code(&caller, service_code).await,
        );
    }

    for row in ROWS {
        for other in SERVICES.iter().filter(|code| **code != row.service_code) {
            let case = format!("{other}/{}", row.quota_code);
            assert!(
                !catalogs[*other].contains_key(row.quota_code),
                "case {case}: a quota belongs to one service code, got it published here too"
            );
        }
    }
}

/// The pinned table spans what the rule generalises over rather than one recorded row.
#[test]
fn the_pinned_table_spans_the_class() {
    let services: BTreeSet<&str> = ROWS.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    assert!(
        ROWS.iter().any(|row| row.adjustable) && ROWS.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );

    let windows: BTreeSet<&str> = ROWS
        .iter()
        .filter_map(|row| row.period.map(|(_, unit)| unit))
        .collect();
    assert!(
        windows.contains("SECOND") && windows.contains("MINUTE"),
        "expected both published windows beside the rows that publish none, got {windows:?}"
    );
    assert!(
        ROWS.iter().any(|row| row.period.is_none()),
        "expected rows publishing no window at all"
    );

    let units: BTreeSet<&str> = ROWS.iter().map(|row| row.unit).collect();
    assert!(
        units.len() == 2 && units.contains("None"),
        "expected a measured row beside the unitless counts, got {units:?}"
    );

    let metered = ROWS.iter().filter(|row| row.metric.is_some()).count();
    assert!(
        metered == 3 && metered < ROWS.len(),
        "expected a counted series and two called ones beside the rows that publish none, got \
         {metered} of {}",
        ROWS.len()
    );

    let limits: BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 9 && limits.contains(&1) && limits.contains(&500_000_000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );

    // The rows of these catalogs whose own sentence is sourced are pinned, one from each code;
    // the rest carry the sentence of their class or none, which is this catalog's choice rather
    // than a published fact, so nothing is asserted about their text beyond the modelled bound.
    let sentences: Vec<&str> = ROWS.iter().filter_map(pinned_sentence).collect();
    assert!(
        sentences.len() >= SERVICES.len() && sentences.len() < ROWS.len(),
        "expected a sourced sentence from each catalog beside the rows whose text no source \
         states, got {}",
        sentences.len()
    );
}
