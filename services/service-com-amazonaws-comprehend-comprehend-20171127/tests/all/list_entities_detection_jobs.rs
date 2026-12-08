// SPDX-License-Identifier: CC0-1.0

//! Enumerating the entity detection jobs an account has submitted:
//! `ListEntitiesDetectionJobs`.
//!
//! THE RULE, asserted over a SET of submissions, page sizes and filters rather than
//! over one call: a `List*DetectionJobs` reports the persisted records of ITS OWN
//! family, projected into that family's `*JobProperties` shape, in submission order —
//! reversed only when `Filter.SubmitTimeAfter` is set, which that member documents as
//! "descending order, newest to oldest" — narrowed by the ONE filter member a request
//! may set, truncated to `MaxResults`, with an opaque `NextToken` that resumes exactly
//! after the last record on the page and is the only cursor the service accepts.
//!
//! `entities_jobs.rs` covers what `StartEntitiesDetectionJob` persists and what the
//! family's `Describe`/`Stop` make of it; this suite is the enumeration half.

use serde_json::{json, Value};
use service_com_amazonaws_comprehend_comprehend_20171127::ops::types::JOB_STATUS_VALUES;

use crate::comprehend_client::{error_code, Comprehend};

/// The bucket every submission below points at. No object storage is mounted, so the
/// runs find nothing to read — a listing reports the records a submission persisted,
/// which is what this suite is about.
const BUCKET: &str = "entities-listing-bucket";

/// The role every submission below names.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/ComprehendRole";

/// A timestamp no submission of this suite can be at or after, for a
/// `SubmitTimeBefore` that selects every record (2100-01-01T00:00:00Z).
const FAR_FUTURE: f64 = 4_102_444_800_f64;

/// The modelled `MaxResults` ceiling (`@range` 1..500 on `MaxResultsInteger`,
/// `smithy_query(query="operation",operation="ListEntitiesDetectionJobs")`).
const MAX_RESULTS_CEILING: usize = 500;

/// One submission the rule is asserted over. The rows differ along what a listing
/// generalises over — whether the record carries a `JobName` at all, how its input is
/// read, and which optional members it holds — so a page is taken from a set of
/// records that are not copies of one another.
struct Submission {
    case: &'static str,
    /// The `JobName` the submission carries, or `None` for one that names no job:
    /// `JobName` is optional on this family's request.
    job_name: Option<&'static str>,
    /// The `InputFormat` the submission names, or `None` for one that names none.
    input_format: Option<&'static str>,
    /// Does the submission carry the optional `VolumeKmsKeyId`?
    volume_kms_key_id: bool,
}

/// The submissions every suite below pages over, in submission order.
const SUBMISSIONS: &[Submission] = &[
    Submission {
        case: "only the required members",
        job_name: None,
        input_format: None,
        volume_kms_key_id: false,
    },
    Submission {
        case: "a named job, one document per file",
        job_name: Some("entities-listing-per-file"),
        input_format: Some("ONE_DOC_PER_FILE"),
        volume_kms_key_id: false,
    },
    Submission {
        case: "a named job, one document per line",
        job_name: Some("entities-listing-per-line"),
        input_format: Some("ONE_DOC_PER_LINE"),
        volume_kms_key_id: false,
    },
    Submission {
        case: "a named job with a volume key",
        job_name: Some("entities-listing-encrypted"),
        input_format: None,
        volume_kms_key_id: true,
    },
];

/// The members a listed record reports from the submission that persisted it, so a
/// page can be compared against the Describe of the same job without reading the
/// members the clock moves (`JobStatus`, `Message`, `EndTime`, and the
/// `OutputDataConfig` a finished run names its archive in).
const PERSISTED_MEMBERS: &[&str] = &[
    "JobId",
    "JobArn",
    "JobName",
    "SubmitTime",
    "InputDataConfig",
    "LanguageCode",
    "DataAccessRoleArn",
    "VolumeKmsKeyId",
    "EntityRecognizerArn",
    "FlywheelArn",
];

/// The request body for `row`, whose input and output locations do not overlap.
fn submission_body(index: usize, row: &Submission) -> Value {
    let mut body = json!({
        "LanguageCode": "en",
        "InputDataConfig": { "S3Uri": format!("s3://{BUCKET}/input-{index}/") },
        "OutputDataConfig": { "S3Uri": format!("s3://{BUCKET}/output-{index}/") },
        "DataAccessRoleArn": ROLE_ARN,
    });
    if let Some(job_name) = row.job_name {
        body["JobName"] = json!(job_name);
    }
    if let Some(input_format) = row.input_format {
        body["InputDataConfig"]["InputFormat"] = json!(input_format);
    }
    if row.volume_kms_key_id {
        body["VolumeKmsKeyId"] =
            json!("arn:aws:kms:eu-west-1:123456789012:key/0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0");
    }
    body
}

/// Submit every row of [`SUBMISSIONS`], returning the `JobId`s in submission order.
async fn submit_every_row(comprehend: &Comprehend) -> Vec<String> {
    let mut ids = Vec::new();
    for (index, row) in SUBMISSIONS.iter().enumerate() {
        let started = comprehend
            .ok(
                "StartEntitiesDetectionJob",
                &submission_body(index, row),
            )
            .await;
        let job_id = started["JobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: expected a JobId, got {started}", row.case))
            .to_string();
        ids.push(job_id);
    }
    ids
}

/// One `ListEntitiesDetectionJobs` page: the records it carries and the cursor it
/// hands back.
async fn page(comprehend: &Comprehend, request: &Value) -> (Vec<Value>, Option<String>) {
    let output = comprehend
        .ok("ListEntitiesDetectionJobs", request)
        .await;
    let records = output["EntitiesDetectionJobPropertiesList"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("expected a page of records, got {output}"));
    let next_token = output["NextToken"].as_str().map(str::to_string);
    (records, next_token)
}

/// Every record the listing serves for `filter` at `page_size`, walked through the
/// cursors it issues, in the order it served them.
async fn walk(
    comprehend: &Comprehend,
    case: &str,
    filter: Option<&Value>,
    page_size: usize,
    bound: usize,
) -> Vec<Value> {
    let mut collected: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut request = json!({ "MaxResults": page_size });
        if let Some(filter) = filter {
            request["Filter"] = filter.clone();
        }
        if let Some(token) = &next_token {
            request["NextToken"] = json!(token);
        }
        let (records, token) = page(comprehend, &request).await;
        assert!(
            records.len() <= page_size,
            "case {case:?}: a page asked for {page_size} carried {} records",
            records.len()
        );
        collected.extend(records);
        pages += 1;
        assert!(
            pages <= bound + 1,
            "case {case:?}: paging did not terminate after {pages} pages"
        );
        match token {
            Some(token) => next_token = Some(token),
            None => break,
        }
    }
    collected
}

/// The `JobId`s of `records`, in the order the listing served them.
fn ids(records: &[Value]) -> Vec<String> {
    records
        .iter()
        .map(|record| record["JobId"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[tokio::test]
async fn an_empty_store_serves_an_empty_last_page() {
    let comprehend = Comprehend::new();
    let (records, next_token) = page(&comprehend, &json!({})).await;
    assert!(
        records.is_empty() && next_token.is_none(),
        "a store holding no entity detection job serves an empty last page, got \
         {records:?} and {next_token:?}"
    );
}

#[tokio::test]
async fn a_page_reports_every_submitted_job_in_submission_order_at_every_page_size() {
    let comprehend = Comprehend::new();
    let expected = submit_every_row(&comprehend).await;

    // A page that holds the whole set, a page shorter than it, and the modelled
    // ceiling: the membership and the order are the same whichever it is.
    for page_size in [1usize, 2, SUBMISSIONS.len(), MAX_RESULTS_CEILING] {
        let case = format!("MaxResults={page_size}");
        let collected = walk(&comprehend, &case, None, page_size, expected.len()).await;
        assert_eq!(
            ids(&collected),
            expected,
            "case {case:?}: expected every job once, oldest to newest"
        );
    }

    // A request that sets no `MaxResults` gets the documented default page of 100,
    // which holds this whole set, so it reports it all and resumes nothing.
    let (records, next_token) = page(&comprehend, &json!({})).await;
    assert_eq!(
        ids(&records),
        expected,
        "case \"no MaxResults\": the default page holds the whole set"
    );
    assert!(
        next_token.is_none(),
        "case \"no MaxResults\": a page holding the whole set resumes nothing, got \
         {next_token:?}"
    );

    // Each record is the one the family's Describe reports for the same job, down to
    // the members the submission persisted, and carries a modelled `JobStatus`.
    for (index, record) in records.iter().enumerate() {
        let case = SUBMISSIONS[index].case;
        let job_id = record["JobId"].as_str().unwrap_or_default();
        let described = comprehend
            .ok(
                "DescribeEntitiesDetectionJob",
                &json!({ "JobId": job_id }),
            )
            .await["EntitiesDetectionJobProperties"]
            .clone();
        for member in PERSISTED_MEMBERS {
            assert_eq!(
                record.get(member),
                described.get(member),
                "case {case:?}: the listed {member} differs from the Describe's: \
                 {record} against {described}"
            );
        }
        let status = record["JobStatus"].as_str().unwrap_or_default();
        assert!(
            JOB_STATUS_VALUES.contains(&status),
            "case {case:?}: {status:?} is not a modelled JobStatus: {record}"
        );
        let submitted = submission_body(index, &SUBMISSIONS[index]);
        assert_eq!(
            record["InputDataConfig"], submitted["InputDataConfig"],
            "case {case:?}: the listed record reports the input it was submitted \
             with: {record}"
        );
        assert_eq!(
            record.get("JobName").and_then(Value::as_str),
            SUBMISSIONS[index].job_name,
            "case {case:?}: the listed record reports the name it was submitted \
             with: {record}"
        );
        // This family's own two members: both report what the submission named, so a
        // job the service's pre-trained recognizer analyses reports neither.
        for member in ["EntityRecognizerArn", "FlywheelArn"] {
            assert!(
                record.get(member).is_none_or(Value::is_null),
                "case {case:?}: a job submitted without {member} reports none: {record}"
            );
        }
    }
}

#[tokio::test]
async fn the_order_a_page_is_served_in_follows_the_filter_the_request_sets() {
    let comprehend = Comprehend::new();
    let oldest_first = submit_every_row(&comprehend).await;
    let newest_first: Vec<String> = oldest_first.iter().rev().cloned().collect();

    for (case, filter, expected) in [
        (
            "SubmitTimeAfter: descending, newest to oldest",
            json!({ "SubmitTimeAfter": 0.0 }),
            &newest_first,
        ),
        (
            "SubmitTimeBefore: ascending, oldest to newest",
            json!({ "SubmitTimeBefore": FAR_FUTURE }),
            &oldest_first,
        ),
        (
            "JobStatus: ascending, oldest to newest",
            json!({ "JobStatus": "SUBMITTED" }),
            &oldest_first,
        ),
    ] {
        // One record at a time through the cursor, and the whole set in one page: the
        // order a page is served in cannot depend on how it was cut.
        for page_size in [1usize, SUBMISSIONS.len()] {
            let case = format!("{case} with MaxResults={page_size}");
            let collected =
                walk(&comprehend, &case, Some(&filter), page_size, oldest_first.len()).await;
            // A `JobStatus` page selects on the status the clock has already made
            // due, so it may hold fewer records than the whole set; whatever it
            // holds has to be a prefix-preserving subsequence of the expected order.
            let served = ids(&collected);
            let subsequence: Vec<String> = expected
                .iter()
                .filter(|id| served.contains(id))
                .cloned()
                .collect();
            assert_eq!(
                served, subsequence,
                "case {case:?}: wrong order or membership against {expected:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_job_name_filter_selects_exactly_the_jobs_that_carry_it() {
    let comprehend = Comprehend::new();
    let ids_in_order = submit_every_row(&comprehend).await;

    for (index, row) in SUBMISSIONS.iter().enumerate() {
        let Some(job_name) = row.job_name else {
            continue;
        };
        let (records, next_token) = page(
            &comprehend,
            &json!({ "Filter": { "JobName": job_name } }),
        )
        .await;
        assert_eq!(
            ids(&records),
            vec![ids_in_order[index].clone()],
            "case {:?}: a JobName filter selects the job that carries it",
            row.case
        );
        assert!(
            next_token.is_none(),
            "case {:?}: a page holding the whole selection resumes nothing, got \
             {next_token:?}",
            row.case
        );
    }

    // A name no record carries selects nothing — including a name that is a prefix of
    // one that is carried, because `JobName` matches exactly.
    for absent in [
        "entities-listing",
        "entities-listing-per-file-2",
        "no-such-job",
    ] {
        let (records, next_token) =
            page(&comprehend, &json!({ "Filter": { "JobName": absent } })).await;
        assert!(
            records.is_empty() && next_token.is_none(),
            "case {absent:?}: expected an empty last page, got {records:?}"
        );
    }
}

#[tokio::test]
async fn a_job_status_filter_selects_only_jobs_that_carry_that_status() {
    let comprehend = Comprehend::new();
    let submitted = submit_every_row(&comprehend).await;

    // Every modelled status, from the service's own `JOB_STATUS_VALUES`: each either
    // selects jobs carrying it or selects none, and never selects a job carrying
    // another.
    for status in JOB_STATUS_VALUES {
        let (records, _) = page(
            &comprehend,
            &json!({ "MaxResults": MAX_RESULTS_CEILING, "Filter": { "JobStatus": status } }),
        )
        .await;
        for record in &records {
            assert_eq!(
                record["JobStatus"].as_str(),
                Some(*status),
                "case Filter.JobStatus={status:?}: selected a job carrying another \
                 status: {record}"
            );
            assert!(
                submitted.contains(&record["JobId"].as_str().unwrap_or_default().to_string()),
                "case Filter.JobStatus={status:?}: selected a job nobody submitted: \
                 {record}"
            );
        }
    }

    // A status no modelled value spells is refused by the boundary rather than
    // selecting a page.
    let (status, response) = comprehend
        .call(
            "ListEntitiesDetectionJobs",
            &json!({ "Filter": { "JobStatus": "NOT_A_STATUS" } }),
        )
        .await;
    assert_eq!(
        status, 400,
        "a JobStatus outside the modelled enum is refused, got {status}: {response}"
    );
}

#[tokio::test]
async fn a_submit_time_bound_selects_the_records_on_its_own_side_of_it() {
    let comprehend = Comprehend::new();
    let expected = submit_every_row(&comprehend).await;

    for (case, filter, selects_everything) in [
        (
            "SubmitTimeBefore in the far future",
            json!({ "SubmitTimeBefore": FAR_FUTURE }),
            true,
        ),
        ("SubmitTimeAfter at the epoch", json!({ "SubmitTimeAfter": 0.0 }), true),
        (
            "SubmitTimeAfter in the far future",
            json!({ "SubmitTimeAfter": FAR_FUTURE }),
            false,
        ),
        ("SubmitTimeBefore at the epoch", json!({ "SubmitTimeBefore": 0.0 }), false),
    ] {
        let (records, next_token) = page(
            &comprehend,
            &json!({ "MaxResults": MAX_RESULTS_CEILING, "Filter": filter }),
        )
        .await;
        let selected = ids(&records);
        if selects_everything {
            let mut sorted = selected.clone();
            sorted.sort();
            let mut all = expected.clone();
            all.sort();
            assert_eq!(
                sorted, all,
                "case {case:?}: expected every submitted job, got {selected:?}"
            );
        } else {
            assert!(
                selected.is_empty(),
                "case {case:?}: expected no job, got {selected:?}"
            );
        }
        assert!(
            next_token.is_none(),
            "case {case:?}: a page holding the whole selection resumes nothing, got \
             {next_token:?}"
        );
    }
}

#[tokio::test]
async fn more_than_one_filter_member_is_refused() {
    let comprehend = Comprehend::new();
    submit_every_row(&comprehend).await;

    // Every pair the four filter members form, plus one request that sets them all:
    // "You can only set one filter at a time".
    let members: [(&str, Value); 4] = [
        ("JobName", json!(SUBMISSIONS[1].job_name)),
        ("JobStatus", json!("SUBMITTED")),
        ("SubmitTimeBefore", json!(FAR_FUTURE)),
        ("SubmitTimeAfter", json!(0.0)),
    ];
    let mut cases: Vec<(String, Value)> = Vec::new();
    for (first_name, first) in &members {
        for (second_name, second) in &members {
            if first_name == second_name {
                continue;
            }
            let mut filter = serde_json::Map::new();
            filter.insert((*first_name).to_string(), first.clone());
            filter.insert((*second_name).to_string(), second.clone());
            cases.push((
                format!("{first_name} and {second_name}"),
                Value::Object(filter),
            ));
        }
    }
    let every_member: Value = Value::Object(
        members
            .iter()
            .map(|(name, value)| ((*name).to_string(), value.clone()))
            .collect::<serde_json::Map<String, Value>>(),
    );
    cases.push(("every member at once".to_string(), every_member));

    for (case, filter) in cases {
        let (status, response) = comprehend
            .call("ListEntitiesDetectionJobs", &json!({ "Filter": filter }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        assert_eq!(
            error_code(&response),
            "InvalidFilterException",
            "case {case:?}: expected InvalidFilterException, got {response}"
        );
    }
}

#[tokio::test]
async fn only_a_cursor_this_service_issued_resumes_a_page() {
    let comprehend = Comprehend::new();
    let expected = submit_every_row(&comprehend).await;

    // The cursor a bounded page issues resumes exactly after the last record on it.
    let (first, next_token) = page(&comprehend, &json!({ "MaxResults": 2 })).await;
    assert_eq!(
        ids(&first),
        expected[..2].to_vec(),
        "a bounded page carries the oldest records first"
    );
    let token = next_token.expect("a page shorter than the set resumes with a cursor");
    let (second, _) = page(
        &comprehend,
        &json!({ "MaxResults": 2, "NextToken": token }),
    )
    .await;
    assert_eq!(
        ids(&second),
        expected[2..].to_vec(),
        "the next page resumes after the last record of the first"
    );

    // A string the service never issued is refused, whatever makes it one: not the
    // cursor codec's form, a sequence number no submission has, or the sequence
    // before the first.
    for (case, bogus) in [
        ("not the cursor form", "not-a-cursor"),
        ("too few bytes", "00ff"),
        ("too many bytes", "000000000000000001"),
        ("a sequence no submission minted", "00000000000000ff"),
        ("the sequence before the first", "0000000000000000"),
    ] {
        let (status, response) = comprehend
            .call(
                "ListEntitiesDetectionJobs",
                &json!({ "NextToken": bogus }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        assert_eq!(
            error_code(&response),
            "InvalidRequestException",
            "case {case:?}: expected InvalidRequestException, got {response}"
        );
    }
}

#[tokio::test]
async fn a_page_carries_this_familys_jobs_and_no_others() {
    let comprehend = Comprehend::new();

    // One job in each family whose submission this store accepts, so a page that
    // scoped its records by anything but the family would carry a stranger.
    let entities = comprehend
        .ok(
            "StartEntitiesDetectionJob",
            &submission_body(0, &SUBMISSIONS[1]),
        )
        .await["JobId"]
        .as_str()
        .expect("the entities submission reports a JobId")
        .to_string();

    let mut siblings: Vec<(&str, &str, String)> = Vec::new();
    for (start, list, properties_list) in [
        (
            "StartSentimentDetectionJob",
            "ListSentimentDetectionJobs",
            "SentimentDetectionJobPropertiesList",
        ),
        (
            "StartKeyPhrasesDetectionJob",
            "ListKeyPhrasesDetectionJobs",
            "KeyPhrasesDetectionJobPropertiesList",
        ),
        (
            "StartDominantLanguageDetectionJob",
            "ListDominantLanguageDetectionJobs",
            "DominantLanguageDetectionJobPropertiesList",
        ),
    ] {
        let mut body = submission_body(1, &SUBMISSIONS[1]);
        body["JobName"] = json!(format!("sibling-of-{start}"));
        if start == "StartDominantLanguageDetectionJob" {
            // The family whose job DETECTS the language models no `LanguageCode`.
            body.as_object_mut()
                .expect("the body is an object")
                .remove("LanguageCode");
        }
        let started = comprehend.ok(start, &body).await;
        let job_id = started["JobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {start}: expected a JobId, got {started}"))
            .to_string();
        siblings.push((list, properties_list, job_id));
    }

    let (records, _) = page(&comprehend, &json!({ "MaxResults": MAX_RESULTS_CEILING })).await;
    assert_eq!(
        ids(&records),
        vec![entities.clone()],
        "the entities page carries this family's job and no other family's"
    );

    // And the rule is the family's, not this operation's: each sibling's page carries
    // its own job and not the entities one.
    for (list, properties_list, job_id) in siblings {
        let output = comprehend
            .ok(list, &json!({ "MaxResults": MAX_RESULTS_CEILING }))
            .await;
        let served: Vec<String> = output[properties_list]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|record| record["JobId"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            served,
            vec![job_id.clone()],
            "case {list}: expected only that family's own job, got {output}"
        );
        assert!(
            !served.contains(&entities),
            "case {list}: the entities job leaked into another family's page: {output}"
        );
    }
}
