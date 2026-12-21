// SPDX-License-Identifier: CC0-1.0

//! A batch inference job over a TEXT-EMBEDDING model, end to end with this emulator's own
//! Amazon S3 mounted beside the control plane on one engine.
//!
//! RULE: a batch inference job whose `modelId` names a model the inference plane serves, and
//! whose `inputDataConfig` names a readable `.jsonl` object of records in the documented
//! form, RUNS: it reads the records of the object that URI names and of no other object,
//! invokes the model on every record's `modelInput` — for an embedding model, the vector
//! that model's own invoke surface answers for that body — writes one result record per
//! input record under `<outputPrefix>/<jobId>/`, with the job's own `manifest.json.out`
//! beside them, and reaches `Completed` with record counts that account for them.
//! "Completed – This job has successfully completed. View the output
//! files in the output S3 location"
//! (`smithy_query(query="shape",shape="ModelInvocationJobSummary")`, member `status`).
//!
//! Two halves of that rule need an object store and an inference plane rather than a status
//! record, which is what this suite drives, beside the table in
//! `all/model_invocation_job_execution.rs` whose harness it shares: a job reads ONLY the
//! object its input URI names, so a sibling object under the same prefix is neither read nor
//! written over; and the vectors it writes are the invoked model's own, one per record, of
//! the number of values that model publishes.
//!
//! The rows span what the rule generalises over: the provider whose embedding envelope the
//! model speaks, the published vector size, how many texts one record submits and the shape
//! of the output location.

use serde_json::{json, Value};

use crate::model_invocation_job_execution::{
    count, emulator, given_bucket, given_input_object, job_id, poll_until_status, record, submit,
    titan_embedding_input, BUCKET,
};

/// One row: the job to submit, and what its run must leave behind.
struct Row {
    case: &'static str,
    /// `jobName`.
    name: &'static str,
    /// `modelId`: a text-embedding model the published catalog carries.
    model_id: &'static str,
    /// The key the input object is staged under, beside [`Row::sibling_key`].
    input_key: &'static str,
    /// Another object under the SAME prefix, which this job must leave alone.
    sibling_key: &'static str,
    /// The `outputDataConfig.s3OutputDataConfig.s3Uri` suffix after the bucket.
    output_suffix: &'static str,
    /// The input file's records, in order.
    lines: Vec<String>,
    /// Where the vectors live in the provider's response envelope: `embedding` for the
    /// Amazon envelope, `embeddings` for the Cohere one.
    vectors_member: &'static str,
    /// Whether that member holds ONE vector (the Amazon envelope) or one per submitted text.
    one_vector: bool,
    /// How many values each vector of this model carries.
    dimensions: usize,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an Amazon text-embedding model, at its own vector size, under a prefix",
            name: "embed-batch-titan",
            model_id: "amazon.titan-embed-text-v2:0",
            input_key: "embed-in/records.jsonl",
            sibling_key: "embed-in/not-this-one.jsonl",
            output_suffix: "/embed-results",
            lines: vec![
                record(Some("RECORD00001"), titan_embedding_input("a cat sat on the mat")),
                record(None, titan_embedding_input("a second document to embed")),
            ],
            vectors_member: "embedding",
            one_vector: true,
            dimensions: 1024,
        },
        Row {
            case: "the first-generation Amazon text-embedding model, whose vector is larger, \
                   under a nested prefix",
            model_id: "amazon.titan-embed-text-v1",
            name: "embed-batch-titan-g1",
            input_key: "embed-in-g1/records.jsonl",
            sibling_key: "embed-in-g1/not-this-one.jsonl",
            output_suffix: "/embed-results/g1",
            lines: vec![record(
                Some("RECORD00001"),
                titan_embedding_input("a cat sat on the mat"),
            )],
            vectors_member: "embedding",
            one_vector: true,
            dimensions: 1536,
        },
        Row {
            case: "another provider's text-embedding model, each record submitting several \
                   texts, with the results at the bucket root",
            name: "embed-batch-cohere",
            model_id: "cohere.embed-multilingual-v3",
            input_key: "embed-in-cohere/records.jsonl",
            sibling_key: "embed-in-cohere/not-this-one.jsonl",
            output_suffix: "",
            lines: vec![
                record(
                    Some("RECORD00001"),
                    json!({"texts": ["a cat sat on the mat"], "input_type": "search_document"}),
                ),
                record(
                    Some("RECORD00002"),
                    json!({"texts": ["one", "two"], "input_type": "search_document"}),
                ),
            ],
            vectors_member: "embeddings",
            one_vector: false,
            dimensions: 1024,
        },
    ]
}

/// What the sibling object under the input's own prefix holds: records of the documented
/// form, so the only reason a job leaves it alone is that its input URI does not name it.
const SIBLING_RECORDS: &str = "{\"recordId\":\"SIBLING0001\",\"modelInput\":{\"inputText\":\"a \
                               sibling nobody asked to embed\"}}\n";

#[tokio::test]
async fn a_batch_job_over_an_embedding_model_embeds_the_object_its_input_uri_names() {
    let emu = emulator();
    given_bucket(&emu).await;

    let rows = rows();
    let mut submitted: Vec<(usize, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        given_input_object(&emu, row.input_key, &row.lines).await;
        // The sibling, staged under the SAME prefix before the job is submitted.
        let (status, body) = emu
            .s3(
                "PUT",
                &format!("/{BUCKET}/{}", row.sibling_key),
                SIBLING_RECORDS.as_bytes(),
            )
            .await;
        assert_eq!(
            status,
            200,
            "case {:?}: the sibling object must be stored, got {status} with body {:?}",
            row.case,
            String::from_utf8_lossy(&body)
        );
        let arn = submit(
            &emu,
            row.name,
            row.model_id,
            "InvokeModel",
            &format!("s3://{BUCKET}/{}", row.input_key),
            &format!("s3://{BUCKET}{}", row.output_suffix),
        )
        .await;
        submitted.push((index, arn));
    }

    for (index, arn) in &submitted {
        let row = &rows[*index];
        let case = row.case;
        // The job is polled the way a client polls it, to the terminal status its run ended
        // in: every record was processed, so "Completed – This job has successfully
        // completed. View the output files in the output S3 location."
        let reply = poll_until_status(&emu, case, arn, "Completed").await;
        assert_eq!(
            reply.get("message"),
            Value::Null,
            "case {case:?}: a job every record of which was processed reports no failure \
             message, got {:?}",
            reply.body
        );
        let total = i64::try_from(row.lines.len()).expect("a small record count");
        for (member, expected) in [
            ("totalRecordCount", total),
            ("processedRecordCount", total),
            ("successRecordCount", total),
            ("errorRecordCount", 0),
        ] {
            let actual = count(&reply, member);
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: {member} must be {expected}, got {actual:?}"
            );
        }

        // Only the job's OWN two objects were written, in the folder the output layout puts
        // them in: the prefix the submission named, a folder named for the job, the results
        // of its input file under that file's own name, and the job's manifest beside them.
        let prefix = row.output_suffix.trim_matches('/');
        let folder = if prefix.is_empty() {
            format!("{}/", job_id(arn))
        } else {
            format!("{prefix}/{}/", job_id(arn))
        };
        let written = listed_keys(&emu, case, &folder).await;
        let input_name = row
            .input_key
            .rsplit('/')
            .next()
            .expect("the key has a last segment");
        let expected_key = format!("{folder}{input_name}.out");
        let manifest_key = format!("{folder}manifest.json.out");
        assert_eq!(
            written,
            vec![manifest_key.clone(), expected_key.clone()],
            "case {case:?}: the job writes its results at {expected_key:?} and its manifest at \
             {manifest_key:?}, got {written:?}"
        );

        // The manifest reports what the run came to over the whole input.
        let (status, body) = emu.s3("GET", &format!("/{BUCKET}/{manifest_key}"), &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the manifest must be readable at {BUCKET}/{manifest_key}, got \
             {status}"
        );
        let manifest: Value = serde_json::from_slice(&body).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the manifest is a JSON object, got {:?}: {error}",
                String::from_utf8_lossy(&body)
            )
        });
        for (member, expected) in [
            ("totalRecordCount", total),
            ("processedRecordCount", total),
            ("successRecordCount", total),
            ("errorRecordCount", 0),
        ] {
            assert_eq!(
                manifest[member].as_i64(),
                Some(expected),
                "case {case:?}: the manifest reports {member} as {expected}, got {manifest}"
            );
        }
        assert!(
            manifest["inputTokenCount"]
                .as_i64()
                .is_some_and(|count| count > 0),
            "case {case:?}: the manifest reports the input tokens the invocations counted, got \
             {manifest}"
        );
        assert_eq!(
            manifest["outputTokenCount"].as_i64(),
            Some(0),
            "case {case:?}: an embedding generates no text, so the manifest reports no output \
             tokens, got {manifest}"
        );

        let (status, body) = emu
            .s3("GET", &format!("/{BUCKET}/{expected_key}"), &[])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the results must be readable at {BUCKET}/{expected_key}, got {status}"
        );
        let text = String::from_utf8(body.to_vec()).expect("the results are UTF-8 text");
        let results: Vec<Value> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                serde_json::from_str(line).unwrap_or_else(|error| {
                    panic!("case {case:?}: result line {line:?} is not JSON: {error}")
                })
            })
            .collect();
        assert_eq!(
            results.len(),
            row.lines.len(),
            "case {case:?}: one result record per input record, expected {}, got {}",
            row.lines.len(),
            results.len()
        );
        for (position, result) in results.iter().enumerate() {
            let output = result
                .get("modelOutput")
                .unwrap_or_else(|| panic!("case {case:?}: result {position} carries what the \
                                           model answered, got {result}"));
            let vectors: Vec<&Value> = if row.one_vector {
                vec![&output[row.vectors_member]]
            } else {
                output[row.vectors_member]
                    .as_array()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: result {position} carries one vector per \
                                submitted text, got {output}")
                    })
                    .iter()
                    .collect()
            };
            assert!(
                !vectors.is_empty(),
                "case {case:?}: result {position} carries at least one vector, got {output}"
            );
            for (which, vector) in vectors.iter().enumerate() {
                let values = vector.as_array().unwrap_or_else(|| {
                    panic!("case {case:?}: result {position} vector {which} is an array, got \
                            {output}")
                });
                assert_eq!(
                    values.len(),
                    row.dimensions,
                    "case {case:?}: result {position} vector {which} carries {} values, \
                     expected the {} this model publishes",
                    values.len(),
                    row.dimensions
                );
                assert!(
                    values.iter().any(|value| value.as_f64() != Some(0.0)),
                    "case {case:?}: result {position} vector {which} of a text carrying tokens \
                     is not the zero vector"
                );
            }
        }

        // The sibling under the same prefix: neither read into the results nor written over.
        let (status, sibling) = emu
            .s3("GET", &format!("/{BUCKET}/{}", row.sibling_key), &[])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the sibling object must still be there, got {status}"
        );
        assert_eq!(
            String::from_utf8_lossy(&sibling),
            SIBLING_RECORDS,
            "case {case:?}: the sibling object must be untouched"
        );
        assert!(
            !text.contains("sibling"),
            "case {case:?}: the job reads only the object its input URI names, so no record of \
             the sibling is in the results, got {text}"
        );
    }
}

/// Every key the bucket holds under `prefix`, as `ListObjectsV2` reports them — the call a
/// client makes to find a finished job's results. An empty prefix lists the whole bucket.
async fn listed_keys(
    emu: &crate::model_invocation_job_execution::Emulator,
    case: &str,
    prefix: &str,
) -> Vec<String> {
    let (status, body) = emu
        .s3("GET", &format!("/{BUCKET}?list-type=2&prefix={prefix}"), &[])
        .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: the output bucket must be listable, got {status} with body {:?}",
        String::from_utf8_lossy(&body)
    );
    let listing = String::from_utf8_lossy(&body).to_string();
    listing
        .split("<Key>")
        .skip(1)
        .filter_map(|tail| tail.split("</Key>").next())
        .map(str::to_string)
        .collect()
}
