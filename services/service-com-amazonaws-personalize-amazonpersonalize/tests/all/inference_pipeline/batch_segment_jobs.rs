// SPDX-License-Identifier: CC0-1.0

//! Amazon Personalize batch SEGMENT jobs, end to end over the wire.
//!
//! RULE: a batch segment job generates, for every record of the JSON file its `jobInput`
//! names, the segment of users its solution version's TRAINED model holds an affinity for —
//! at most `numResults` of them, the strongest affinity first — and writes those segments as
//! JSON under its `jobOutput` path, where the client that asked for them reads them back.
//!
//! Everything here is provisioned the way a client provisions it: the dataset group, the
//! schemas, the datasets and the IMPORTS that load the interactions, then the solution and
//! the solution version trained on them. So the users a segment reports are the users those
//! imported records mention and nothing else, and the file asserted is the object the job
//! actually wrote into the bucket.
//!
//! The rows span what the rule generalises over: how a record selects the items whose
//! audience it asks for (one item id, an attribute condition over the items' own metadata,
//! an id the imported data never mentions), how many records the file holds, and how many
//! users the request caps each segment at. What a submission this service cannot judge valid
//! is refused with is the companion rule, pinned beside the handler.

use serde_json::{json, Value};

use super::{Pipeline, ACCOUNT, BUCKET, REGION, SEGMENTATION_RECIPE};

/// The interactions every case imports: `user-a` read `item-1` twice, `user-c` read it
/// once, and `user-b` read `item-2`. So the audience of `item-1` is `user-a` then `user-c`,
/// and the audience of `item-2` is `user-b` alone.
const INTERACTIONS_CSV: &str = "USER_ID,ITEM_ID,TIMESTAMP\n\
                                user-a,item-1,1700000000\n\
                                user-a,item-1,1700000001\n\
                                user-c,item-1,1700000002\n\
                                user-b,item-2,1700000003\n";

/// The items those interactions mention, and the genre each carries — what an
/// `itemAttributes` record selects by.
const ITEMS_CSV: &str = "ITEM_ID,GENRES\n\
                         item-1,Adventure\n\
                         item-2,Drama\n";

/// One row of the table: the records the input file holds, the cap the submission asks for,
/// and the users the job must predict for each record, in order.
struct SegmentCase {
    case: &'static str,
    suffix: &'static str,
    records: &'static [&'static str],
    num_results: Option<i64>,
    expected: &'static [&'static [&'static str]],
}

/// A dataset group whose interactions and items are IMPORTED, with a solution version
/// trained on them by the user-segmentation recipe; answers that version's ARN.
async fn segmenting_pipeline(pipeline: &Pipeline, case: &str, suffix: &str) -> String {
    let group = pipeline.active_group(case, suffix).await;
    pipeline
        .import_dataset(
            case,
            suffix,
            &group,
            "Interactions",
            &["USER_ID", "ITEM_ID", "TIMESTAMP"],
            INTERACTIONS_CSV,
        )
        .await;
    pipeline
        .import_dataset(
            case,
            suffix,
            &group,
            "Items",
            &["ITEM_ID", "GENRES"],
            ITEMS_CSV,
        )
        .await;
    let (_, version, reported) = pipeline.train(case, suffix, &group, SEGMENTATION_RECIPE).await;
    assert_eq!(
        reported["status"].as_str().unwrap_or(""),
        "ACTIVE",
        "case {case:?}: expected the solution version to train on the imported records, got \
         {reported}"
    );
    version
}

/// The bytes of one object of [`BUCKET`], with the status the read answered.
///
/// The parent suite's own S3 helper reports the status alone, which is all an upload needs;
/// a segment file has to be READ back, so this issues the same path-style request and keeps
/// the body.
async fn object(pipeline: &Pipeline, key: &str) -> (u16, Vec<u8>) {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = ::http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}/{BUCKET}/{key}"))
        .header("host", host)
        .header("authorization", super::sigv4("s3"))
        .body(::bytes::Bytes::new())
        .expect("a well-formed request");
    let response = pipeline.router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, response.into_body().to_vec())
}

/// A job generates the segment its model holds for every record it read, reports the job
/// through `DescribeBatchSegmentJob`, and leaves the segments in the bucket.
#[tokio::test]
async fn a_batch_segment_job_writes_the_audience_its_imported_records_support() {
    let cases = [
        SegmentCase {
            case: "one item id per record",
            suffix: "segid",
            records: &["{\"itemId\": \"item-1\"}", "{\"itemId\": \"item-2\"}"],
            num_results: None,
            expected: &[&["user-a", "user-c"], &["user-b"]],
        },
        SegmentCase {
            case: "capped at one user per segment",
            suffix: "segcap",
            records: &["{\"itemId\": \"item-1\"}"],
            num_results: Some(1),
            expected: &[&["user-a"]],
        },
        SegmentCase {
            case: "an attribute condition over the items' own metadata",
            suffix: "segattr",
            records: &["{\"itemAttributes\": \"ITEMS.GENRES = \\\"Adventure\\\"\"}"],
            num_results: Some(10),
            expected: &[&["user-a", "user-c"]],
        },
        SegmentCase {
            case: "an item the imported records never mention",
            suffix: "segabsent",
            records: &["{\"itemId\": \"item-404\"}"],
            num_results: Some(10),
            expected: &[&[]],
        },
    ];

    for case in cases {
        let label = case.case;
        let pipeline = Pipeline::new();
        let version = segmenting_pipeline(&pipeline, label, case.suffix).await;

        let input_key = format!("{}/records.json", case.suffix);
        pipeline
            .upload(&input_key, &format!("{}\n", case.records.join("\n")))
            .await;
        let job_name = format!("segments-{}", case.suffix);
        let mut body = json!({
            "jobName": job_name,
            "solutionVersionArn": version,
            "jobInput": {"s3DataSource": {"path": format!("s3://{BUCKET}/{input_key}")}},
            "jobOutput": {"s3DataDestination": {"path": format!("s3://{BUCKET}/{}/out/", case.suffix)}},
            "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/PersonalizeBatch"),
        });
        if let Some(num_results) = case.num_results {
            body["numResults"] = json!(num_results);
        }
        let arn = pipeline
            .control_ok("CreateBatchSegmentJob", &body, label)
            .await["batchSegmentJobArn"]
            .as_str()
            .expect("a batchSegmentJobArn")
            .to_string();

        // The round trip: what the create persisted is what the describe reports.
        let job = pipeline
            .await_active(
                "DescribeBatchSegmentJob",
                "batchSegmentJobArn",
                "batchSegmentJob",
                &arn,
                label,
            )
            .await;
        assert_eq!(
            job["jobName"].as_str(),
            Some(job_name.as_str()),
            "case {label:?}: expected the job's own name, got {job}"
        );
        assert_eq!(
            job["solutionVersionArn"].as_str(),
            Some(version.as_str()),
            "case {label:?}: expected the solution version the job read, got {job}"
        );
        assert_eq!(
            job["numResults"].as_i64(),
            case.num_results,
            "case {label:?}: expected the cap the submission asked for, got {job}"
        );
        assert!(
            job["failureReason"].is_null(),
            "case {label:?}: expected no failure on a job that did its work, got {job}"
        );

        // The file the job actually wrote: one JSON record per input record, carrying the
        // record it was generated for and the segment generated for it.
        let key = format!("{}/out/records.json.out", case.suffix);
        let (status, bytes) = object(&pipeline, &key).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected the segments at {key} to be readable, got {status}"
        );
        let written: Vec<Value> = String::from_utf8(bytes)
            .expect("the segment file is UTF-8 text")
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str(line).expect("each output record is JSON"))
            .collect();
        assert_eq!(
            written.len(),
            case.records.len(),
            "case {label:?}: expected one output record per input record, got {written:?}"
        );
        for ((record, expected), sent) in written.iter().zip(case.expected).zip(case.records) {
            let sent: Value = serde_json::from_str(sent).expect("the input record is JSON");
            assert_eq!(
                record["input"], sent,
                "case {label:?}: expected the output record to carry the record it was \
                 generated for, got {record}"
            );
            let users: Vec<String> = record["output"]["usersList"]
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .filter_map(|user| user.as_str().map(str::to_string))
                .collect();
            let expected: Vec<String> = expected.iter().map(|user| (*user).to_string()).collect();
            assert_eq!(
                users, expected,
                "case {label:?}: expected the segment {expected:?}, got {users:?} ({record})"
            );
        }
    }
}
