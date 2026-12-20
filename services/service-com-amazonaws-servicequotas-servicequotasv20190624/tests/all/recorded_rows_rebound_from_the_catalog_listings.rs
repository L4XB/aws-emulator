// SPDX-License-Identifier: CC0-1.0

//! What `ListAWSDefaultServiceQuotas` publishes under the `QuotaCode`s of `codecatalyst`,
//! `fms`, `fsx`, `glue` and `kms` whose quota, limit, adjustability or sentence a source
//! available here states but this catalog had not yet bound to them.
//!
//! THE RULE: a row published under a `QuotaCode` carries the `QuotaName`, `Value`, `Unit`,
//! `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and `Description` of the quota AWS
//! publishes UNDER THAT CODE — never a neighbouring quota's and never a paraphrase of its
//! sentence — a quota is published under exactly one code, and a quota whose own code no
//! source states is published under no code at all. `QuotaCode` is the only key
//! `GetAWSDefaultServiceQuota`, `GetServiceQuota` and `RequestServiceQuotaIncrease` take,
//! which is why the pairing and the published text are the contract.
//!
//! The table spans what the rule generalises over rather than the cited rows alone: five
//! service codes; a code that answered ANOTHER quota's row (the OpenZFS IOPS plane, the
//! `ScheduleKeyDeletion` rate) beside codes that answered NO row at all (three CodeCatalyst
//! planes, two shared KMS rates); counted planes, a MEASURED plane (`Unit` `Megabits`) and
//! RATE rows published over a one-second window with their own `AWS/Usage` series; rows
//! published as adjustable beside rows published as fixed; sentences this service closes with
//! a stop, one it closes without and rows whose own sentence no source states; and values
//! from 4 to 500 000.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` responses of the
//! five service codes, as the reports under `issues/` quote them — which state the quota a
//! code publishes and the members published under it. A member such a report does not state
//! is NOT pinned here as a published fact: the row tables in `src/state/quota_rows.rs` and
//! `src/state/quota_rows/*.rs` name beside each row the class an unstated member was taken
//! from, and a row whose own sentence no source states carries `RowSentence::Unpublished`
//! below, so nothing about its text is asserted. No value here is a per-run one: a published
//! catalog row is the same for every caller.
//!
//! The row shape (`PublishedRow`, `published_row`, `call_count`), the readers
//! (`expected_facts`, `served_facts`, `pinned_sentence`) and the harness (`client`,
//! `emulator`, `default_quotas_by_code`, `codes_publishing`) are the ones
//! `quota_workflow.rs` owns.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, served_facts, Client, PublishedRow,
};

/// The `AWS/Usage` display name KMS publishes its call counts under, which is the `Service`
/// dimension of every metered row of that catalog.
const KMS_USAGE_SERVICE: &str = "KMS";

/// The sentence KMS publishes for a per-operation rate row, which is its class's fixed text
/// around the operation the row throttles.
const SCHEDULE_KEY_DELETION_SENTENCE: &str =
    "Maximum ScheduleKeyDeletion requests per second. When you reach this quota, KMS rejects \
     requests for this operation for the remainder of the interval.";

/// The rows this suite pins.
const ROWS: &[PublishedRow] = &[
    // codecatalyst — three space planes no code answered a row for at all, one of them
    // MEASURED in megabits, beside the two codes the recording states a different
    // adjustability and a different limit for than this catalog had carried. No source states
    // the sentence of any of them, so every one publishes none and this suite pins no text for
    // them.
    published_row("codecatalyst", "L-109E3AB2", "Projects per space", 100.0),
    published_row("codecatalyst", "L-45B15694", "Slack channels per space", 500.0).fixed(),
    published_row("codecatalyst", "L-66F8F842", "Metadata per commit", 6.0)
        .unit("Megabits")
        .fixed(),
    published_row("codecatalyst", "L-54710612", "Secrets per space", 500_000.0),
    published_row("codecatalyst", "L-D7D81B65", "Workflows per space", 800.0).fixed(),
    // fms — two codes whose quota this catalog already published, with the sentence the
    // recording states under each: one worded by the admin accounts an organization may
    // ONBOARD and closed with no stop, one that states the capacity as the COMBINED usage of
    // every rule group a policy uses and names who fixes it.
    published_row(
        "fms",
        "L-74591874",
        "Admins per organization in Firewall Manager",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of admin accounts that you can onboard under a single organization \
         in Firewall Manager",
    ),
    published_row(
        "fms",
        "L-1E778CA5",
        "Web ACL capacity units (WCU) used in an AWS WAF policy",
        5000.0,
    )
    .fixed()
    .describe(
        "The maximum combined number of web ACL capacity units (WCU) for all of the rule groups \
         used in a Firewall Manager AWS WAF policy. The WCU usage for a rule group is fixed by \
         the rule group owner at creation time.",
    ),
    // fsx — the DISK IOPS plane of the OpenZFS family, under the code that had answered with
    // the file-cache capacity plane named in `DISPLACED` below. The recording states the
    // quota's name and its IOPS but not its sentence, so no text is pinned for it.
    published_row("fsx", "L-E24B4DE4", "OpenZFS disk IOPS", 400_000.0),
    // glue — a row whose sentence this catalog had re-worded to its own name: the recording
    // words the plane by the CONCURRENT generative AI completion requests of the Region and
    // names what they are used for.
    published_row(
        "glue",
        "L-958728D1",
        "Maximum number of in-flight completion requests allowed per account",
        10.0,
    )
    .describe(
        "The maximum number of concurrent generative AI completion requests allowed per account \
         in the current Region. These requests are used for code generation and Spark \
         troubleshooting in AWS Glue.",
    ),
    // kms — the per-operation rate whose limit the recording states, published over the
    // one-second window of its class, metered by that operation's own call count and with the
    // class's sentence around the operation it throttles.
    published_row("kms", "L-88313D4A", "ScheduleKeyDeletion request rate", 15.0)
        .period(1, "SECOND")
        .metered(call_count(KMS_USAGE_SERVICE, "ScheduleKeyDeletion"))
        .describe(SCHEDULE_KEY_DELETION_SENTENCE),
    // The two SHARED rates no code answered a row for: one shared across a key KIND's
    // cryptographic operations, one shared by the two data-key-pair operations for a key SPEC.
    // Each is metered by the series of what it is shared across rather than by one operation.
    published_row(
        "kms",
        "L-2AC98190",
        "Cryptographic operations (RSA) request rate",
        1000.0,
    )
    .period(1, "SECOND")
    .metered(call_count(KMS_USAGE_SERVICE, "CryptographicOperationsRsa")),
    published_row(
        "kms",
        "L-DC14942D",
        "Cryptographic operations (ECC & SM2) request rate",
        1000.0,
    )
    .period(1, "SECOND")
    .metered(call_count(KMS_USAGE_SERVICE, "CryptographicOperationsEccSm2")),
    published_row(
        "kms",
        "L-FCE4492D",
        "GenerateDataKeyPair (RSA_4096) request rate",
        4.0,
    )
    .period(1, "SECOND")
    .metered(call_count(
        KMS_USAGE_SERVICE,
        "GenerateDataKeyPair-RSA_4096",
    )),
];

/// The quota a sourced binding DISPLACED: a quota this catalog used to publish under a code
/// the recording binds to another quota, and whose own code no source available here states —
/// so it is published under NO code of the service rather than under a neighbour's.
const DISPLACED: &[(&str, &str)] = &[("fsx", "File cache total storage capacity")];

/// Every catalog these rows belong to, keyed by `QuotaCode`, read over the wire once.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, Value>> {
    let mut catalogs: BTreeMap<&'static str, BTreeMap<String, Value>> = BTreeMap::new();
    for service_code in ROWS
        .iter()
        .map(|row| row.service_code)
        .chain(DISPLACED.iter().map(|(service_code, _)| *service_code))
    {
        if !catalogs.contains_key(service_code) {
            catalogs.insert(
                service_code,
                default_quotas_by_code(caller, service_code).await,
            );
        }
    }
    catalogs
}

/// RULE: the row published under a `QuotaCode` reports that quota's own members, in the
/// default listing and in the code-keyed default read alike.
#[tokio::test]
async fn a_rebound_row_reports_the_quota_published_under_its_own_code() {
    let engine = emulator();
    let region = "eu-west-2";
    let caller = client(&engine, region);

    let catalogs = catalogs(&caller).await;
    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let listed = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: every code this catalog publishes keeps a row, got the codes \
                     {:?}",
                    catalogs[row.service_code].keys().collect::<Vec<_>>()
                )
            });

        assert_eq!(
            served_facts(listed),
            row.expected_facts(),
            "case {case}: expected the quota AWS publishes under this code, got {listed}"
        );
        if let Some(sentence) = pinned_sentence(row) {
            assert_eq!(
                listed["Description"],
                json!(sentence),
                "case {case}: a row publishes the sentence AWS words this quota with, got \
                 {listed}"
            );
        }
        assert_eq!(
            listed["QuotaArn"],
            json!(format!(
                "arn:aws:servicequotas:{region}::{}/{}",
                row.service_code, row.quota_code
            )),
            "case {case}: a default quota's ARN names the Region and no account, got {listed}"
        );

        // The code-keyed single read answers exactly the record the listing carries, so a
        // client that resolved the code either way reads one quota.
        let read = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
            )
            .await["Quota"]
            .clone();
        assert_eq!(
            &read, listed,
            "case {case}: the single read must answer the record the listing carries, got {read}"
        );
    }
}

/// RULE, the other half: a quota is published under exactly ONE code of its service, and a
/// quota a sourced binding displaced, whose own code no source states, is published under
/// none.
#[tokio::test]
async fn a_rebound_quota_names_one_code_and_a_displaced_plane_names_none() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    let catalogs = catalogs(&caller).await;
    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let claimants = codes_publishing(&catalogs[row.service_code], row.quota_name);
        assert_eq!(
            claimants,
            vec![&row.quota_code.to_string()],
            "case {case}: {:?} is published under exactly one code, got {claimants:?}",
            row.quota_name
        );
    }

    for (service_code, quota_name) in DISPLACED {
        let claimants = codes_publishing(&catalogs[*service_code], quota_name);
        assert!(
            claimants.is_empty(),
            "case {service_code} {quota_name:?}: a quota whose own code no source states is \
             published under none, got {claimants:?}"
        );
    }

    // A guard on the table above, not on the emulator: the rows must span the shapes the rule
    // holds over, or the assertions would be one shape repeated.
    let services: BTreeSet<&str> = ROWS.iter().map(|row| row.service_code).collect();
    let rates = ROWS.iter().filter(|row| row.period.is_some()).count();
    let fixed = ROWS.iter().filter(|row| !row.adjustable).count();
    let measured = ROWS.iter().filter(|row| row.unit != "None").count();
    let described = ROWS
        .iter()
        .filter(|row| pinned_sentence(row).is_some())
        .count();
    assert!(
        services.len() == 5
            && rates >= 2
            && rates < ROWS.len()
            && fixed >= 2
            && measured >= 1
            && described >= 2
            && described < ROWS.len(),
        "case the pinned table: expected rows spanning every service code, both kinds of \
         window, both adjustabilities, a measured unit and both stated and unstated sentences, \
         got {} services, {rates} rates, {fixed} fixed, {measured} measured and {described} \
         described of {} rows",
        services.len(),
        ROWS.len()
    );
}

/// RULE, as the client acts on it: an increase requested by a code is minted against the
/// quota that code publishes, and leaves the published default where it was.
#[tokio::test]
async fn an_increase_by_a_rebound_code_is_minted_against_that_code_s_quota() {
    let engine = emulator();
    let caller = client(&engine, "ap-south-1");

    for row in ROWS.iter().filter(|row| row.adjustable) {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});
        let desired = row.value + 1.0;

        let mut body = pair.clone();
        body["DesiredValue"] = json!(desired);
        let requested =
            caller.ok("RequestServiceQuotaIncrease", body).await["RequestedQuota"].clone();
        assert_eq!(
            (
                requested["QuotaCode"].as_str(),
                requested["QuotaName"].as_str(),
                requested["DesiredValue"].as_f64(),
            ),
            (Some(row.quota_code), Some(row.quota_name), Some(desired)),
            "case {case}: an increase is minted against the quota published under the code it \
             names, got {requested}"
        );

        let after = caller.ok("GetAWSDefaultServiceQuota", pair).await["Quota"].clone();
        assert_eq!(
            (after["QuotaName"].as_str(), after["Value"].as_f64()),
            (Some(row.quota_name), Some(row.value)),
            "case {case}: the published default is unchanged by a request, got {after}"
        );
    }
}
