// SPDX-License-Identifier: CC0-1.0

//! A Firehose target takes one rendered record per event. Firehose owns buffering,
//! compression and delivery to the destination. The source can advance as soon as
//! PutRecordBatch accepts a record, independently of that later delivery.
//! https://docs.aws.amazon.com/firehose/latest/APIReference/API_PutRecordBatch.html

use super::{called_service, CallFailure, Delivery};
use ::aws_sdk_firehose::types::{PutRecordBatchResponseEntry, Record};
use ::service_common::batch_item_failures::BatchReport;

pub(super) const ACTION: &str = "firehose:PutRecordBatch";
const MAX_RECORDS: usize = 500;
const MAX_RECORD_BYTES: usize = 1000 * 1024;
const MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Stream {
    region: String,
    name: String,
}

pub(super) fn resolve(arn: &::service_common::arn::Arn<'_>) -> Result<Stream, String> {
    // The operation takes a name only. Never silently rebind another account's ARN.
    let name = arn
        .resource
        .strip_prefix("deliverystream/")
        .unwrap_or_default();
    if arn.account != ::engine::emulator_account_id()
        || arn.region.is_empty()
        || name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    {
        return Err("its Target names no local Firehose delivery stream".into());
    }
    Ok(Stream {
        region: arn.region.into(),
        name: name.into(),
    })
}

/// Validate every size before making the first call. The byte limit applies before
/// the SDK encodes the blob. Preserve order and never split one event.
fn batches(sizes: impl Iterator<Item = usize>) -> Result<Vec<std::ops::Range<usize>>, String> {
    let (mut start, mut end, mut bytes) = (0, 0, 0);
    let mut ranges = Vec::new();
    for size in sizes {
        if size == 0 || size > MAX_RECORD_BYTES {
            return Err("invalid Firehose record size".into());
        }
        if end - start == MAX_RECORDS || bytes + size > MAX_BATCH_BYTES {
            ranges.push(start..end);
            start = end;
            bytes = 0;
        }
        bytes += size;
        end += 1;
    }
    if start != end {
        ranges.push(start..end);
    }
    Ok(ranges)
}

/// A short or contradictory response cannot attest to any record of this call.
fn refused(
    entries: &[PutRecordBatchResponseEntry],
    count: i32,
    expected: usize,
) -> Option<Vec<usize>> {
    if entries.len() != expected {
        return None;
    }
    let mut failed = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        match (entry.record_id(), entry.error_code()) {
            (Some(id), None) if !id.is_empty() && entry.error_message().is_none() => {}
            (None, Some(code)) if !code.is_empty() => failed.push(index),
            _ => return None,
        }
    }
    (usize::try_from(count).ok()? == failed.len()).then_some(failed)
}

fn report(failed: Vec<usize>, records: &[String], total: usize) -> BatchReport {
    if failed.is_empty() {
        return BatchReport::WholeBatchProcessed;
    }
    if failed.len() == total || records.len() != total {
        return BatchReport::WholeBatchFailed(
            "Firehose did not confirm an identifiable subset of records".into(),
        );
    }
    BatchReport::RecordsFailed(failed.into_iter().map(|pos| records[pos].clone()).collect())
}

pub(super) async fn put(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    clients: &mut super::Clients,
    stream: &Stream,
    arn: &str,
    payloads: &[Delivery<'_>],
    records: &[String],
) -> Result<BatchReport, CallFailure> {
    let bodies: Vec<_> = payloads.iter().map(|d| d.payload().body()).collect();
    let ranges = batches(bodies.iter().map(|b| b.len()))?;
    let client = clients.firehose(callback, &stream.region);
    let mut failed = Vec::new();
    for range in ranges {
        let mut request = client.put_record_batch().delivery_stream_name(&stream.name);
        for body in &bodies[range.clone()] {
            let item = Record::builder()
                .data(::aws_sdk_firehose::primitives::Blob::new(body.as_bytes()))
                .build()
                .map_err(|error| format!("invalid Firehose record ({error})"))?;
            request = request.records(item);
        }
        let answer = match request.send().await {
            Ok(answer) => answer,
            Err(error) if range.start == 0 => {
                return Err(called_service::call_failure(
                    format!(
                        "the Firehose target {arn} refused the batch ({})",
                        ::aws_smithy_types::error::display::DisplayErrorContext(&error)
                    ),
                    called_service::FIREHOSE,
                    arn,
                    &error,
                ))
            }
            Err(_) => {
                // Earlier requests succeeded. Retry only the unconfirmed suffix
                // and any individual failures in the earlier requests.
                failed.extend(range.start..bodies.len());
                break;
            }
        };
        match refused(
            answer.request_responses(),
            answer.failed_put_count(),
            range.len(),
        ) {
            Some(indices) => failed.extend(indices.into_iter().map(|pos| range.start + pos)),
            None => failed.extend(range),
        }
    }
    Ok(report(failed, records, bodies.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_local_stream_name_can_be_addressed_by_name() {
        let account = ::engine::emulator_account_id();
        let parse = |owner: &str, name: &str| {
            let value = format!("arn:aws:firehose:us-east-1:{owner}:deliverystream/{name}");
            resolve(&::service_common::arn::parse(&value).unwrap())
        };
        assert_eq!(parse(account, "audit.1-A_B").unwrap().name, "audit.1-A_B");
        assert!(parse("another-owner", "audit").is_err());
        for name in ["", "a/b", "a:b", "a b", &"x".repeat(65)] {
            assert!(parse(account, name).is_err());
        }
    }

    #[test]
    fn the_pipe_authorizes_the_batch_operation_on_the_named_target() {
        let owner = ::engine::emulator_account_id();
        let arn = format!("arn:aws:firehose:us-east-1:{owner}:deliverystream/trial");
        let target = super::super::resolve_target(&arn, None, "aws:sqs", "test-pipe").unwrap();
        assert_eq!(target.delivery_action(), "firehose:PutRecordBatch");
        assert!(super::super::resolve_target(
            &arn.replace("deliverystream/", "stream/"),
            None,
            "aws:sqs",
            "test-pipe"
        )
        .is_err());
    }

    #[test]
    fn request_boundaries_respect_both_limits() {
        assert_eq!(
            batches(std::iter::repeat_n(7, 501)).unwrap(),
            vec![0..500, 500..501]
        );
        let rest = MAX_BATCH_BYTES - 4 * MAX_RECORD_BYTES;
        let sizes = std::iter::repeat_n(MAX_RECORD_BYTES, 4).chain([rest, 1]);
        assert_eq!(batches(sizes).unwrap(), vec![0..5, 5..6]);
        for bad in [0, MAX_RECORD_BYTES + 1] {
            assert!(batches([1, bad].into_iter()).is_err());
        }
        assert!(batches(std::iter::empty()).unwrap().is_empty());
    }

    #[test]
    fn failures_are_positions_in_the_filtered_request() {
        let good = PutRecordBatchResponseEntry::builder()
            .record_id("abc")
            .build();
        let bad = PutRecordBatchResponseEntry::builder()
            .error_code("ServiceUnavailableException")
            .build();
        let rows = [good, bad];
        let failed = refused(&rows, 1, 2).unwrap();
        let ids = ["second".to_string(), "fourth".to_string()];
        assert_eq!(
            report(failed.clone(), &ids, 2),
            BatchReport::RecordsFailed(vec![ids[1].clone()])
        );
        assert!(matches!(
            report(failed, &[], 2),
            BatchReport::WholeBatchFailed(_)
        ));
        assert!(matches!(
            report(vec![0, 1], &ids, 2),
            BatchReport::WholeBatchFailed(_)
        ));
        assert_eq!(
            report(Vec::new(), &ids, 2),
            BatchReport::WholeBatchProcessed
        );
    }

    #[test]
    fn inconsistent_replies_never_acknowledge_the_request() {
        let row = PutRecordBatchResponseEntry::builder()
            .record_id("ok")
            .build();
        assert_eq!(refused(std::slice::from_ref(&row), 0, 1), Some(vec![]));
        assert_eq!(refused(std::slice::from_ref(&row), 0, 2), None);
        assert_eq!(refused(&[row], 1, 1), None);
        let both = PutRecordBatchResponseEntry::builder()
            .record_id("ok")
            .error_code("bad")
            .build();
        assert_eq!(refused(&[both], 1, 1), None);
        assert_eq!(
            refused(&[PutRecordBatchResponseEntry::builder().build()], 0, 1),
            None
        );
    }
}
