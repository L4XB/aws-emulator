// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `ListImagesInRecycleBin`, driven over the wire the service actually
//! speaks — `ec2Query`, through the crate's shared [`super::ec2_query`] harness.
//!
//! The rules under test are:
//!
//! 1. THE REPORT ANSWERS THE ENTRIES THE CALLING ACCOUNT'S RECYCLE BIN HOLDS, in `ImageId`
//!    order, each carrying the name and description of the AMI itself and the two instants its
//!    retention period spans — and nothing else: a live AMI is not in the bin, and the bin is
//!    per-ACCOUNT, so another account's recycled AMI is no entry of this account's even when it
//!    is public;
//! 2. "Omit this parameter to list all of the AMIs that are in the Recycle Bin. You can specify
//!    up to 20 IDs in a single request" (`ImageIds`): a request that names ids is NARROWED to
//!    them, whatever order it names them in, an id the bin holds no entry of this account's for
//!    is a refusal rather than an absent row — the one code every Recycle Bin lookup of an AMI
//!    answers — and more ids than one request may name is refused before any id is resolved;
//! 3. the report is PAGED: a page is at most `MaxResults` entries, its `NextToken` continues
//!    from the end of it and is present exactly while entries follow, a token this service did
//!    not issue is refused, and the paged walk is the unpaged report;
//! 4. reporting the bin is a READ — two calls answer the same, and a `DryRun` reports whether
//!    the call would have succeeded and lists nothing — while the CLOCK, not a caller, takes an
//!    entry out of the report once its retention period has run out;
//! 5. WHAT PUTS AN AMI IN THE REPORT is a deregister a Recycle Bin retention rule covers: "if a
//!    deregistered EBS-backed AMI matches a Recycle Bin retention rule, it moves to the Recycle
//!    Bin for the specified retention period … If the deregistered AMI doesn't match a
//!    retention rule, it is permanently deleted immediately" (`DeregisterImage`) — and a
//!    restore takes it back out of the report.
//!
//! Each table row is a distinct input along what the rules generalise over — how many AMIs the
//! bin holds, which of them a request names and in which order, which page size, which shape
//! of unresolvable id, which side of the exit instant an entry sits on, and which kind of
//! retention rule decides the deregistration — so no row is the specification.
//!
//! The suites about the REPORT alone put an AMI in the bin the way a covered deregistration
//! does, through the state primitive that deregistration writes the bin with
//! ([`Ec2State::recycle_image`]), so each of them is one call away from the case it is about;
//! RULE 5's own suite drives the whole path instead, creating the retention rule through the
//! `rbin` service that OWNS it, mounted on the same engine — exactly as the assembled emulator
//! mounts them.

use std::time::{Duration, SystemTime};

use ec2::ops::types::Tag;
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, IMAGE_RECYCLE_BIN_MAX_REQUESTED_IDS,
    IMAGE_RECYCLE_BIN_PAGE_SIZE_RANGE, ImageSpec, LINUX_ROOT_DEVICE_NAME,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_com_amazonaws_rbin_amazonrecyclebin as rbin;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, indexed, unescaped};
use super::rbin_retention_rules::{
    RESOURCE_TYPE_SNAPSHOT, RetentionRule, create_available_rule, emulator_with_retention_rules,
};
use super::volume_lifecycle::{REGION, p, zone_name};

/// The HTTP status EC2 answers a refusal about the request with.
const REFUSAL_STATUS: u16 = 400;

/// The HTTP status `DryRunOperation` carries: the request was refused because a precondition
/// the CALLER set holds, not because anything in it was wrong.
const DRY_RUN_STATUS: u16 = 412;

/// The one code every Recycle Bin lookup of an AMI answers for an id it cannot resolve there,
/// whatever the shape of that id.
const INVALID_AMI_ID_MALFORMED: &str = "InvalidAMIID.Malformed";

/// The `ResourceType` a retention rule for an AMI names, as the service that owns rules spells
/// it (`rbin::state::RESOURCE_TYPE_EC2_IMAGE`).
const RESOURCE_TYPE_IMAGE: &str = rbin::state::RESOURCE_TYPE_EC2_IMAGE;

/// The longest retention period, in days, a rule for an AMI may carry: "EBS snapshots and
/// EBS-backed AMIs: 1 - 365 days" (`RetentionPeriod$RetentionPeriodValue`), read off the owning
/// service's own catalog rather than repeated as a figure of this crate's.
const MAX_RETENTION_DAYS_IMAGE: i64 = rbin::state::MAX_RETENTION_DAYS_SNAPSHOT_OR_IMAGE as i64;

/// A retention period long enough that nothing in the report suites reaches its end. Stands for
/// the retention period of the rule that retained the AMI, which is the `rbin` service's value
/// rather than one this crate owns.
const LONG_RETENTION: Duration = Duration::from_secs(3_600);

/// How many AMI ids one request may name, read off the bound the image Recycle Bin store states
/// (`ec2::state::IMAGE_RECYCLE_BIN_MAX_REQUESTED_IDS`, "you can specify up to 20 IDs in a single
/// request") rather than repeated here.
const MAX_REQUESTED_IDS: usize = IMAGE_RECYCLE_BIN_MAX_REQUESTED_IDS;

/// The top of the modelled `ListImagesInRecycleBinMaxResults` range, `1..1000`, read off the
/// bound the image Recycle Bin store states (`ec2::state::IMAGE_RECYCLE_BIN_PAGE_SIZE_RANGE`)
/// rather than repeated here.
const LARGEST_PAGE_SIZE: i32 = IMAGE_RECYCLE_BIN_PAGE_SIZE_RANGE.1;

/// The bottom of that range, which is the smallest page the report serves.
const SMALLEST_PAGE_SIZE: i32 = IMAGE_RECYCLE_BIN_PAGE_SIZE_RANGE.0;

/// Another account, whose recycled AMIs are no entries of the calling account's bin.
const PARTNER_ACCOUNT: &str = "111122223333";

/// One `ListImagesInRecycleBin` call carrying `params`.
async fn list_bin(router: &MultiServiceRouter, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, "ListImagesInRecycleBin", params).await
}

/// The ids the report answers for `params`, asserting it was served at all.
async fn listed_ids(
    router: &MultiServiceRouter,
    case: &str,
    params: &[(String, String)],
) -> Vec<String> {
    let (status, body) = list_bin(router, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListImagesInRecycleBin, got {status} with body \
         {body}"
    );
    elements(&body, "imageId")
}

/// An AMI of `owner`, as a register operation would store one, carrying one tag so the whole
/// image is shown to be what the bin keeps.
fn image_spec(name: &str, owner: Option<&str>, public: bool) -> ImageSpec {
    let mut spec = ImageSpec {
        name: name.to_string(),
        description: format!("{name} description"),
        tags: vec![Tag {
            key: Some("Name".to_string()),
            value: Some(name.to_string()),
        }],
        public,
        ..ImageSpec::default()
    };
    if let Some(owner_id) = owner {
        spec.owner_id = owner_id.to_string();
    }
    spec
}

/// Store `spec` and answer the `ImageId` it was given.
fn seed_image(engine: &engine::InMemoryEngine, spec: ImageSpec) -> String {
    engine.state::<Ec2State>().lock().insert_image(spec)
}

/// Move `image_id` into the Recycle Bin for `retention`, the way a covered `DeregisterImage`
/// does — through the state primitive that deregistration writes the bin with.
fn recycle(engine: &engine::InMemoryEngine, case: &str, image_id: &str, retention: Duration) {
    assert!(
        engine
            .state::<Ec2State>()
            .lock()
            .recycle_image(image_id, retention),
        "case {case:?}: expected {image_id} to be a stored image the bin could take"
    );
}

/// Seed one recycled AMI of the calling account and answer its id.
fn recycled_image(engine: &engine::InMemoryEngine, case: &str, name: &str) -> String {
    let image_id = seed_image(engine, image_spec(name, None, false));
    recycle(engine, case, &image_id, LONG_RETENTION);
    image_id
}

/// One timestamp the report carries, as the instant it names.
fn reported_instant(case: &str, member: &str, body: &str) -> chrono::DateTime<chrono::FixedOffset> {
    let text =
        element(body, member).unwrap_or_else(|| panic!("case {case:?}: no {member} in {body}"));
    chrono::DateTime::parse_from_rfc3339(&text)
        .unwrap_or_else(|error| panic!("case {case:?}: {member} {text:?} is not a timestamp ({error})"))
}

/// RULES 1 and 3: the report answers the account's own entries in `ImageId` order with the AMI's
/// own name and description, leaves out everything the bin does not hold for this account, and
/// pages the set at the size the request asks for.
///
/// The rows of the paging walk differ along the page size — one entry at a time, a size that
/// divides the set unevenly, the whole set in one page, and the largest page the report serves —
/// so no single size is the rule.
#[tokio::test]
async fn the_report_answers_the_accounts_recycled_amis_in_id_order() {
    let (router, engine) = super::ec2_query::emulator();
    let case = "seven recycled AMIs beside a live one and another account's";

    let mut recycled: Vec<String> = Vec::new();
    for nth in 0..7 {
        recycled.push(recycled_image(&engine, case, &format!("app-recycled-{nth}")));
    }
    // A live AMI of the account, which nobody deregistered, and another account's two recycled
    // AMIs — one private and one PUBLIC, which this account can otherwise see through
    // `DescribeImages`. The bin is per-account, so none of the three is an entry of this
    // account's.
    let live = seed_image(&engine, image_spec("app-live", None, false));
    for (name, public) in [("partner-private", false), ("partner-public", true)] {
        let partner = seed_image(&engine, image_spec(name, Some(PARTNER_ACCOUNT), public));
        recycle(&engine, case, &partner, LONG_RETENTION);
    }

    // The report's order is the store's `ImageId` order, which a minted-id sequence need not be
    // in, so the expectation is the sorted set rather than the creation order.
    let mut expected = recycled.clone();
    expected.sort();

    let reported = listed_ids(&router, case, &[]).await;
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the account's own entries in id order, got {reported:?}"
    );
    assert!(
        !reported.contains(&live),
        "case {case:?}: a live AMI is not in the Recycle Bin, got {reported:?}"
    );

    // A read changes nothing a later caller sees.
    let again = listed_ids(&router, case, &[]).await;
    assert_eq!(
        again, reported,
        "case {case:?}: expected a second report to answer the same, got {again:?}"
    );

    let (status, body) = list_bin(&router, &[]).await;
    assert_eq!(status, 200, "case {case:?}: expected HTTP 200, got {body}");
    assert!(
        element(&body, "nextToken").is_none(),
        "case {case:?}: a report that fits in one page carries no token, got {body}"
    );

    // Each entry carries the AMI's own name and description, and the two instants its retention
    // period spans.
    let first = expected
        .first()
        .expect("the bin holds the seeded entries")
        .clone();
    let name = engine
        .state::<Ec2State>()
        .lock()
        .images_in_recycle_bin
        .get(&first)
        .and_then(|record| record.image.name.clone())
        .unwrap_or_else(|| panic!("case {case:?}: the bin must hold {first}"));
    let (status, body) = list_bin(&router, &indexed("ImageId", &[first.as_str()])).await;
    assert_eq!(status, 200, "case {case:?}: expected HTTP 200, got {body}");
    assert_eq!(
        element(&body, "name").as_deref(),
        Some(name.as_str()),
        "case {case:?}: expected the AMI's own name, got {body}"
    );
    assert_eq!(
        element(&body, "description").as_deref(),
        Some(format!("{name} description").as_str()),
        "case {case:?}: expected the AMI's own description, got {body}"
    );
    let entered = reported_instant(case, "recycleBinEnterTime", &body);
    let exits = reported_instant(case, "recycleBinExitTime", &body);
    assert!(
        exits > entered,
        "case {case:?}: expected the exit instant after the enter instant, got {entered} to \
         {exits}"
    );

    // Rows: the page size the walk uses. Each page is at most that size, the token is present
    // exactly while entries follow, and the walk is the unpaged report.
    let page_sizes: [i32; 4] = [
        SMALLEST_PAGE_SIZE,
        3,
        expected.len() as i32,
        LARGEST_PAGE_SIZE,
    ];
    for page_size in page_sizes {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut params = vec![p("MaxResults", page_size.to_string())];
            if let Some(cursor) = &token {
                params.push(p("NextToken", cursor.as_str()));
            }
            let (status, body) = list_bin(&router, &params).await;
            assert_eq!(
                status, 200,
                "page size {page_size}: expected HTTP 200 from the paged report, got {status} / \
                 {body}"
            );
            let page = elements(&body, "imageId");
            assert!(
                page.len() <= page_size as usize,
                "page size {page_size}: expected at most {page_size} entries, got {page:?}"
            );
            walked.extend(page);
            token = element(&body, "nextToken");
            let left = expected.len() - walked.len();
            assert_eq!(
                token.is_some(),
                left > 0,
                "page size {page_size}: expected a token exactly while entries follow ({left} \
                 left), got {body}"
            );
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, expected,
            "page size {page_size}: expected the paged walk to be the whole bin in id order, got \
             {walked:?}"
        );
    }
}

/// RULE 2: a request that names ids is narrowed to them, in the report's own order whatever
/// order it named them in.
///
/// The rows differ along which of the bin's entries the request names and in which order — one,
/// two in order, the same two reversed, every one of them, and a repeat of one id.
#[tokio::test]
async fn the_report_is_narrowed_to_the_ids_the_request_names() {
    let (router, engine) = super::ec2_query::emulator();
    let case = "four recycled AMIs";

    let mut held: Vec<String> = Vec::new();
    for nth in 0..4 {
        held.push(recycled_image(&engine, case, &format!("app-narrowed-{nth}")));
    }
    let mut all = held.clone();
    all.sort();

    let rows: Vec<(&str, Vec<String>)> = vec![
        ("one id", vec![held[0].clone()]),
        ("two ids", vec![held[1].clone(), held[2].clone()]),
        (
            "the same two ids, reversed",
            vec![held[2].clone(), held[1].clone()],
        ),
        ("every id the bin holds", held.clone()),
        (
            "one id named twice",
            vec![held[3].clone(), held[3].clone()],
        ),
    ];
    for (row_case, named) in rows {
        let refs: Vec<&str> = named.iter().map(String::as_str).collect();
        let reported = listed_ids(&router, row_case, &indexed("ImageId", &refs)).await;
        // The answer is the named set in the report's own `ImageId` order, each entry once.
        let mut wanted: Vec<String> = named.clone();
        wanted.sort();
        wanted.dedup();
        assert_eq!(
            reported, wanted,
            "case {row_case:?}: expected exactly the named entries in id order, got {reported:?}"
        );
    }

    // And the unnarrowed report still answers them all, so no call above changed the bin.
    let reported = listed_ids(&router, case, &[]).await;
    assert_eq!(
        reported, all,
        "case {case:?}: expected the whole bin after the narrowed reports, got {reported:?}"
    );
}

/// RULES 2, 3 and 4: the report refuses a request it cannot serve and lists nothing for it — an
/// `ImageIds` entry the bin holds no entry of this account's for, more ids than one request may
/// name, a `NextToken` this service did not issue, a page size outside the modelled range, and a
/// `DryRun`.
#[tokio::test]
async fn the_report_refuses_a_request_it_cannot_serve() {
    let (router, engine) = super::ec2_query::emulator();
    let case = "one recycled AMI, one live AMI and another account's recycled AMIs";

    let recycled = recycled_image(&engine, case, "app-held");
    let live = seed_image(&engine, image_spec("app-live", None, false));
    let partner_private = seed_image(
        &engine,
        image_spec("partner-private", Some(PARTNER_ACCOUNT), false),
    );
    let partner_public = seed_image(
        &engine,
        image_spec("partner-public", Some(PARTNER_ACCOUNT), true),
    );
    for partner in [&partner_private, &partner_public] {
        recycle(&engine, case, partner, LONG_RETENTION);
    }

    // "Checks whether you have the required permissions for the action, without actually making
    // the request" (`DryRun`): the probe answers that it would have succeeded and reports no
    // entry at all.
    let (status, body) = list_bin(&router, &[p("DryRun", "true")]).await;
    assert_eq!(
        status, DRY_RUN_STATUS,
        "case {case:?}: expected HTTP {DRY_RUN_STATUS} from a dry-run report, got {status} / \
         {body}"
    );
    assert_eq!(
        error_code(&body),
        "DryRunOperation",
        "case {case:?}: expected DryRunOperation, got {body}"
    );
    assert!(
        elements(&body, "imageId").is_empty(),
        "case {case:?}: a dry run reports nothing, got {body}"
    );

    // Rows, over every shape an id the bin holds no entry of this account's for comes in:
    // another resource's id, a non-hex digit, too few digits, too many, an uppercase suffix,
    // free text, a well-formed long id nothing was ever stored under, a well-formed short one, a
    // live AMI nobody deregistered, and the two recycled AMIs another account owns — the private
    // one and the PUBLIC one. Every one is the same refusal.
    let unresolvable: Vec<String> = vec![
        "i-0123456789abcdef0".to_string(),
        "snap-0123456789abcdef0".to_string(),
        "ami-0123456789abcdefg".to_string(),
        "ami-0123456".to_string(),
        "ami-0123456789abcdef01".to_string(),
        "ami-0123456789ABCDEF0".to_string(),
        "not-an-ami".to_string(),
        "ami-0ffffffffffffffff".to_string(),
        "ami-0abc1234".to_string(),
        live.clone(),
        partner_private.clone(),
        partner_public.clone(),
    ];
    for image_id in &unresolvable {
        // Named alone, and named beside the one id the bin DOES hold: one unresolvable entry
        // refuses the whole request either way.
        for (probe, params) in [
            ("alone", indexed("ImageId", &[image_id.as_str()])),
            (
                "beside a held id",
                indexed("ImageId", &[recycled.as_str(), image_id.as_str()]),
            ),
        ] {
            let (status, body) = list_bin(&router, &params).await;
            assert_eq!(
                status, REFUSAL_STATUS,
                "case {image_id:?} ({probe}): expected HTTP {REFUSAL_STATUS}, got {status} / \
                 {body}"
            );
            assert_eq!(
                error_code(&body),
                INVALID_AMI_ID_MALFORMED,
                "case {image_id:?} ({probe}): expected {INVALID_AMI_ID_MALFORMED}, got {body}"
            );
            let message = unescaped(&element(&body, "Message").unwrap_or_default());
            assert_eq!(
                message,
                format!("The image ID '{image_id}' is malformed"),
                "case {image_id:?} ({probe}): the refusal must name the id the request gave, got \
                 {message:?}"
            );
            assert!(
                elements(&body, "imageId").is_empty(),
                "case {image_id:?} ({probe}): a refused report lists nothing, got {body}"
            );
        }
    }

    // "You can specify up to 20 IDs in a single request" (`ImageIds`): the ceiling is checked
    // before any id is resolved, so a request one id past it is refused even when every id it
    // names is an entry the bin holds.
    for (names, expected_status) in [
        (MAX_REQUESTED_IDS, 200u16),
        (MAX_REQUESTED_IDS + 1, REFUSAL_STATUS),
    ] {
        let ids: Vec<&str> = (0..names).map(|_| recycled.as_str()).collect();
        let (status, body) = list_bin(&router, &indexed("ImageId", &ids)).await;
        assert_eq!(
            status, expected_status,
            "case {names} ids: expected HTTP {expected_status}, got {status} / {body}"
        );
        if expected_status != 200 {
            assert_eq!(
                error_code(&body),
                "InvalidParameterValue",
                "case {names} ids: expected InvalidParameterValue for an over-long id list, got \
                 {body}"
            );
        }
    }

    // A `NextToken` this service did not issue is refused rather than read as a position.
    for bogus in ["not-a-token", "0123456789abcdef", "ami-0abc1234"] {
        let (status, body) = list_bin(&router, &[p("NextToken", bogus)]).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "token {bogus:?}: expected HTTP {REFUSAL_STATUS} from a token this service did not \
             issue, got {status} / {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidPaginationToken",
            "token {bogus:?}: expected InvalidPaginationToken, got {body}"
        );
    }

    // A page size outside the range the model declares is refused before the handler runs: "range
    // 1..1000" (the modelled `@range` of `ListImagesInRecycleBinMaxResults`), so each bound is
    // probed, and once past it.
    for max_results in [SMALLEST_PAGE_SIZE - 1, -1, LARGEST_PAGE_SIZE + 1] {
        let (status, body) = list_bin(&router, &[p("MaxResults", max_results.to_string())]).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "page size {max_results}: expected HTTP {REFUSAL_STATUS} for a size outside the \
             modelled range, got {status} / {body}"
        );
    }
    for max_results in [SMALLEST_PAGE_SIZE, LARGEST_PAGE_SIZE] {
        let reported = listed_ids(
            &router,
            &format!("page size {max_results}"),
            &[p("MaxResults", max_results.to_string())],
        )
        .await;
        assert_eq!(
            reported,
            vec![recycled.clone()],
            "page size {max_results}: expected the one entry the bin holds, got {reported:?}"
        );
    }

    // Nothing above wrote anything: the bin still holds exactly the one entry, and the live AMI is
    // still the account's.
    let reported = listed_ids(&router, case, &[]).await;
    assert_eq!(
        reported,
        vec![recycled.clone()],
        "case {case:?}: expected the bin to still hold exactly {recycled}, got {reported:?}"
    );
    let (status, body) = call(&router, REGION, "DescribeImages", &indexed("ImageId", &[&live])).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the live AMI to be the account's still, got {status} / {body}"
    );
}

/// RULE 4: the CLOCK takes an entry out of the report once its retention period has run out,
/// whether or not anybody called.
///
/// The rows differ along which side of the exit instant the entry sits on — a second and a day
/// past it against a second and the published 365-day ceiling ahead of it.
#[tokio::test]
async fn the_report_leaves_out_an_entry_whose_retention_period_has_run_out() {
    let (router, engine) = super::ec2_query::emulator();

    let day = Duration::from_secs(24 * 60 * 60);
    let rows: [(&str, i64, bool); 4] = [
        ("one second past the exit instant", -1, false),
        ("a day past the exit instant", -(day.as_secs() as i64), false),
        ("one second before the exit instant", 1, true),
        (
            "the published 365-day ceiling ahead of it",
            (day.as_secs() as i64) * MAX_RETENTION_DAYS_IMAGE,
            true,
        ),
    ];

    for (case, offset_seconds, expect_reported) in rows {
        let image_id = recycled_image(&engine, case, &format!("app-retention-{offset_seconds}"));
        // Move the entry's exit instant to `offset_seconds` from now: the retention period is the
        // rule's, and what this row varies is which side of it the clock is on.
        {
            let state = engine.state::<Ec2State>();
            let mut store = state.lock();
            let record = store
                .images_in_recycle_bin
                .get_mut(&image_id)
                .unwrap_or_else(|| panic!("case {case:?}: the entry must be in the bin"));
            let offset = Duration::from_secs(offset_seconds.unsigned_abs());
            record.recycle_bin_exit_time = if offset_seconds < 0 {
                SystemTime::now() - offset
            } else {
                SystemTime::now() + offset
            };
        }

        let reported = listed_ids(&router, case, &[]).await;
        assert_eq!(
            reported.contains(&image_id),
            expect_reported,
            "case {case:?}: expected the report to carry {image_id} = {expect_reported}, got \
             {reported:?}"
        );
        if expect_reported {
            // An entry still inside its period is reportable AND resolvable by id.
            let named = listed_ids(&router, case, &indexed("ImageId", &[image_id.as_str()])).await;
            assert_eq!(
                named,
                vec![image_id.clone()],
                "case {case:?}: expected the entry to resolve by id, got {named:?}"
            );
            continue;
        }
        // A permanently deleted entry resolves to nothing at all, which is the same refusal
        // `RestoreImageFromRecycleBin` answers for that id.
        let (status, body) = list_bin(&router, &indexed("ImageId", &[image_id.as_str()])).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected a permanently deleted entry to resolve to nothing, got \
             {status} / {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_AMI_ID_MALFORMED,
            "case {case:?}: expected {INVALID_AMI_ID_MALFORMED}, got {body}"
        );
    }
}

/// One row of the retention-rule table: the rule the account holds, the tags the AMI carries —
/// which is what a tag-level rule matches on — and whether the deregistered AMI is retained.
struct RuleRow {
    case: &'static str,
    /// `CreateRuleRequest$ResourceType` — the type of resource the rule retains.
    resource_type: &'static str,
    /// `RetentionPeriod$RetentionPeriodValue`, in days.
    retention_days: i64,
    /// `CreateRuleRequest$ResourceTags` — a rule naming none is a Region-level rule.
    resource_tags: &'static [(&'static str, &'static str)],
    /// The tags the AMI is registered with.
    image_tags: &'static [(&'static str, &'static str)],
    /// Whether the deregistration this rule decides retains the AMI in the Recycle Bin.
    retained: bool,
}

/// RULE 5: a `DeregisterImage` a retention rule covers puts the AMI in the report — with the
/// AMI's own name and description and the two instants the rule's retention period spans — a
/// deregister no rule covers puts nothing there, and a restore takes the entry back out.
///
/// The rows differ along the kind of rule the account holds: a Region-level rule for AMIs at the
/// published 1-day floor, one at the 365-day ceiling, a tag-level rule the AMI's own tags match,
/// and a rule for another resource type — so no row is the rule.
#[tokio::test]
async fn a_deregister_a_retention_rule_covers_puts_the_ami_in_the_report() {
    let rows: Vec<RuleRow> = vec![
        RuleRow {
            case: "a Region-level rule for AMIs at the 1-day floor",
            resource_type: RESOURCE_TYPE_IMAGE,
            retention_days: 1,
            resource_tags: &[],
            image_tags: &[],
            retained: true,
        },
        RuleRow {
            case: "a Region-level rule for AMIs at the 365-day ceiling",
            resource_type: RESOURCE_TYPE_IMAGE,
            retention_days: MAX_RETENTION_DAYS_IMAGE,
            resource_tags: &[],
            image_tags: &[],
            retained: true,
        },
        RuleRow {
            case: "a tag-level rule one of the AMI's tags matches",
            resource_type: RESOURCE_TYPE_IMAGE,
            retention_days: 7,
            resource_tags: &[("Name", "keep")],
            image_tags: &[("Team", "A"), ("Name", "keep")],
            retained: true,
        },
        RuleRow {
            case: "a rule for another resource type",
            resource_type: RESOURCE_TYPE_SNAPSHOT,
            retention_days: 7,
            resource_tags: &[],
            image_tags: &[],
            retained: false,
        },
    ];

    for row in rows {
        let RuleRow {
            case,
            retention_days,
            retained,
            ..
        } = row;
        // One emulator per row, so the rules of one row decide only that row's deregistration.
        let (router, _engine) = emulator_with_retention_rules();
        create_available_rule(
            &router,
            case,
            &RetentionRule {
                resource_type: row.resource_type,
                retention_days,
                resource_tags: row.resource_tags,
                exclude_resource_tags: &[],
                region: REGION,
            },
        )
        .await;

        let image_id = register_ebs_backed_image(&router, case, row.image_tags).await;
        let (status, body) = call(
            &router,
            REGION,
            "DeregisterImage",
            &[p("ImageId", &image_id)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeregisterImage of {image_id}, got {status} \
             with body {body}"
        );

        if !retained {
            // "If the deregistered AMI doesn't match a retention rule, it is permanently deleted
            // immediately": the bin holds nothing, and the id resolves to no entry.
            let reported = listed_ids(&router, case, &[]).await;
            assert!(
                reported.is_empty(),
                "case {case:?}: expected an empty report, got {reported:?}"
            );
            let (status, body) = list_bin(&router, &indexed("ImageId", &[image_id.as_str()])).await;
            assert_eq!(
                status, REFUSAL_STATUS,
                "case {case:?}: expected the id of a permanently deleted AMI to resolve to \
                 nothing, got {status} / {body}"
            );
            continue;
        }

        // The rule covers the deregistration, so the AMI is in the report, with its own name and
        // description and the two instants the rule's period spans.
        let (status, body) = list_bin(&router, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the report, got {status} / {body}"
        );
        assert_eq!(
            elements(&body, "imageId"),
            vec![image_id.clone()],
            "case {case:?}: expected the report to carry exactly {image_id}, got {body}"
        );
        assert_eq!(
            element(&body, "name").as_deref(),
            Some(case_image_name(case).as_str()),
            "case {case:?}: expected the AMI's own name, got {body}"
        );
        let entered = reported_instant(case, "recycleBinEnterTime", &body);
        let exits = reported_instant(case, "recycleBinExitTime", &body);
        assert_eq!(
            exits - entered,
            chrono::TimeDelta::try_days(retention_days).expect("a representable period"),
            "case {case:?}: expected the bin to keep the AMI for the rule's {retention_days} \
             day(s), got {entered} to {exits}"
        );

        // And a restore takes the entry out of the report, putting the AMI back among the images
        // the account can see.
        let (status, body) = call(
            &router,
            REGION,
            "RestoreImageFromRecycleBin",
            &[p("ImageId", &image_id)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 restoring {image_id}, got {status} / {body}"
        );
        let reported = listed_ids(&router, case, &[]).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: expected the report to be empty after the restore, got {reported:?}"
        );
        let (status, body) =
            call(&router, REGION, "DescribeImages", &indexed("ImageId", &[&image_id])).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the restored AMI to be the account's again, got {status} / \
             {body}"
        );
    }
}

/// The `Name` the row's AMI is registered under — derived from the case so each row's assertion
/// names its own AMI.
fn case_image_name(case: &str) -> String {
    format!(
        "ami-for-{}",
        case.chars()
            .map(|character| if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            })
            .collect::<String>()
    )
}

/// Register one EBS-backed AMI of this account, whose root device restores from a snapshot of a
/// freshly minted volume, carrying `tags` — which is what a tag-level retention rule matches on —
/// and answer its `ImageId`.
///
/// "If a deregistered EBS-backed AMI matches a Recycle Bin retention rule, it moves to the
/// Recycle Bin" (`DeregisterImage`), so the AMI a rule can retain is one with a block device
/// mapping, registered through the operations that create one rather than seeded into the store.
async fn register_ebs_backed_image(
    router: &MultiServiceRouter,
    case: &str,
    tags: &[(&str, &str)],
) -> String {
    let (status, body) = call(
        router,
        REGION,
        "CreateVolume",
        &[p("AvailabilityZone", zone_name(0)), p("Size", "1")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateVolume, got {status} with body {body}"
    );
    let volume_id =
        element(&body, "volumeId").unwrap_or_else(|| panic!("case {case:?}: no volumeId in {body}"));

    let (status, body) = call(
        router,
        REGION,
        "CreateSnapshot",
        &[p("VolumeId", &volume_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateSnapshot, got {status} with body {body}"
    );
    let snapshot_id = element(&body, "snapshotId")
        .unwrap_or_else(|| panic!("case {case:?}: no snapshotId in {body}"));

    let name = case_image_name(case);
    let mut params = vec![
        p("Name", name.as_str()),
        p("Description", format!("{name} description")),
        p("RootDeviceName", LINUX_ROOT_DEVICE_NAME),
        p("BlockDeviceMapping.1.DeviceName", LINUX_ROOT_DEVICE_NAME),
        p("BlockDeviceMapping.1.Ebs.SnapshotId", snapshot_id),
    ];
    if !tags.is_empty() {
        params.push(p("TagSpecification.1.ResourceType", "image"));
        for (index, (key, value)) in tags.iter().enumerate() {
            let at = index + 1;
            params.push(p(&format!("TagSpecification.1.Tag.{at}.Key"), *key));
            params.push(p(&format!("TagSpecification.1.Tag.{at}.Value"), *value));
        }
    }
    let (status, body) = call(router, REGION, "RegisterImage", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from RegisterImage, got {status} with body {body}"
    );
    element(&body, "imageId").unwrap_or_else(|| panic!("case {case:?}: no imageId in {body}"))
}
