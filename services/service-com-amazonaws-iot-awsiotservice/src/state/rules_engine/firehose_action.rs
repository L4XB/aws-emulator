// SPDX-License-Identifier: CC0-1.0

//! `Action$firehose`, "an action that writes data to an Amazon Kinesis Firehose stream": the
//! records one selected message is put as, and the hop the rules engine puts them over.
//!
//! The records' DATA is the message the rule's statement selected — the projection, not the
//! published payload — and the stream is the one the action names
//! (`FirehoseAction$deliveryStreamName`), resolved per message like every other action
//! parameter, so a name carrying `${…}` is computed from the message
//! ([`super::substitution_template`]). What a client observes is the stream's own destination:
//! Amazon Data Firehose buffers the records it took and writes them where it was created to
//! write them.
//!
//! How MANY records one message becomes is `batchMode`: "whether to deliver the Kinesis Data
//! Firehose stream as a batch by using `PutRecordBatch`… When `batchMode` is `true` and the
//! rule's SQL statement evaluates to an Array, each Array element forms one record in the
//! `PutRecordBatch` request" — so a batched action whose statement selected an array puts one
//! record per element, and every other action puts the selected message as one record
//! ([`records`]). The resulting array is Amazon Data Firehose's to weigh: a batch over the
//! limit its own `PutRecordBatch` takes is refused by it rather than trimmed here.
//!
//! `separator` is "a character separator that will be used to separate records written to the
//! Firehose stream", so it is appended to each record's own data: Amazon Data Firehose
//! concatenates the records it took into the object it writes, and the separator is what keeps
//! them apart in it. An action naming none puts each record's data exactly as it was selected.
//!
//! What decides whether anything is put at all is the action's role: `firehose` names "the IAM
//! role that grants access to the Amazon Kinesis Firehose stream", AWS IoT acts AS that role,
//! and the call it makes is the one `batchMode` chooses — [`PUT_RECORD_BATCH_ACTION`] for a
//! batched action and [`PUT_RECORD_ACTION`] otherwise ([`super::super::rule_action_role`]). A
//! role that does not admit this service principal or does not grant that call is a record NOT
//! put, which is the only observable the permission boundary has, and which the rule's
//! `errorAction` reports.
//!
//! Amazon Data Firehose's own refusal of the put — a stream the account does not hold, one not
//! yet active, a batch its own quota refuses — is the action FAILING, reported in that
//! service's own words ([`super::refusal_of`]) rather than in a sentence worded here.
//!
//! The call goes over the emulator's own IN-PROCESS transport, through the one construction of
//! the delivery-stream client this tree has ([`::service_common::firehose_client`]), so the
//! stream a rule names reaches only what this emulator serves itself: no socket is opened and
//! no host name is resolved.

use crate::ops::types::FirehoseAction;

/// The IAM action a BATCHED `firehose` rule action performs on the stream it names: the
/// `PutRecordBatch` call the member's own documentation points at.
pub const PUT_RECORD_BATCH_ACTION: &str = "firehose:PutRecordBatch";

/// The IAM action an unbatched `firehose` rule action performs on that stream: one record, so
/// one `PutRecord`.
pub const PUT_RECORD_ACTION: &str = "firehose:PutRecord";

/// The shape of the action this engine names in a rule-failure report, as the model names it.
pub const FAILED_ACTION: &str = "FirehoseAction";

/// Amazon Data Firehose's ARN namespace and the resource type of a delivery stream:
/// `arn:<partition>:firehose:<region>:<account>:deliverystream/<name>`, the resource an
/// action's role is granted its put on.
const FIREHOSE_ARN_NAMESPACE: &str = "firehose";
const DELIVERY_STREAM_RESOURCE_TYPE: &str = "deliverystream";

/// The ARN of the delivery stream `name` in `region`, which is the resource the action's role
/// has to be granted the put on.
#[must_use]
pub fn delivery_stream_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn(
        FIREHOSE_ARN_NAMESPACE,
        region,
        &format!("{DELIVERY_STREAM_RESOURCE_TYPE}/{name}"),
    )
}

/// Whether the action delivers its records as a BATCH: `batchMode`, whose "default value is
/// `false`", so an action naming none puts one record.
#[must_use]
pub fn is_batched(action: &FirehoseAction) -> bool {
    action.batch_mode.unwrap_or(false)
}

/// The call this action's role has to grant on the stream: the batched put for a batched
/// action, and the single-record put otherwise.
#[must_use]
pub fn put_action(action: &FirehoseAction) -> &'static str {
    if is_batched(action) {
        PUT_RECORD_BATCH_ACTION
    } else {
        PUT_RECORD_ACTION
    }
}

/// The records one selected message is put as, each already carrying the action's `separator`.
///
/// A BATCHED action whose selected message is a JSON ARRAY puts one record per element, each
/// the element's own JSON text — which is what a statement selecting a collection out of one
/// message delivers element by element. Everything else is one record holding the selected
/// message as it stands: an unbatched action, and a batched one whose statement selected a
/// document, a scalar or a payload that is no JSON value at all.
///
/// An empty selection — a batched action over an EMPTY array — is no record to put.
#[must_use]
pub fn records(action: &FirehoseAction, message: &[u8]) -> Vec<Vec<u8>> {
    let separator = action.separator.as_deref().unwrap_or_default().as_bytes();
    let elements = is_batched(action)
        .then(|| ::serde_json::from_slice::<::serde_json::Value>(message).ok())
        .flatten()
        .and_then(|value| match value {
            ::serde_json::Value::Array(elements) => Some(elements),
            _ => None,
        });
    match elements {
        Some(elements) => elements
            .iter()
            .map(|element| with_separator(element.to_string().as_bytes(), separator))
            .collect(),
        None => vec![with_separator(message, separator)],
    }
}

/// One record's data: what was selected, followed by the separator the action names.
fn with_separator(data: &[u8], separator: &[u8]) -> Vec<u8> {
    let mut record = Vec::with_capacity(data.len() + separator.len());
    record.extend_from_slice(data);
    record.extend_from_slice(separator);
    record
}

/// Put `records` onto the delivery stream `stream`.
///
/// A batched action puts them in one `PutRecordBatch`, and an unbatched one puts its single
/// record with `PutRecord` — the two calls the member's own documentation distinguishes.
///
/// `Err` is why nothing was put, worded by whatever refused it — Amazon Data Firehose's own
/// message, which is what the rule's `errorAction` reports. Call it with NO state guard held —
/// it awaits.
pub async fn put(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    stream: &str,
    action: &FirehoseAction,
    records: Vec<Vec<u8>>,
) -> Result<(), String> {
    let client = ::service_common::firehose_client::firehose_client(ctx.callback(), region);
    if !is_batched(action) {
        // An unbatched action puts ONE record — the one the selected message became. The two
        // other arities are told apart rather than sharing an answer: a put of NOTHING is not
        // made at all, while records this call cannot put as one are records that did not
        // reach the stream, so they travel the same failure channel a refusal does.
        match records.as_slice() {
            [] => return Ok(()),
            [data] => {
                return client
                    .put_record()
                    .delivery_stream_name(stream)
                    .record(record_of(data)?)
                    .send()
                    .await
                    .map(|_| ())
                    .map_err(|error| super::refusal_of(&error))
            }
            several => return Err(unbatched_arity(several.len())),
        }
    }
    let batch = records
        .iter()
        .map(|data| record_of(data))
        .collect::<Result<Vec<::aws_sdk_firehose::types::Record>, String>>()?;
    client
        .put_record_batch()
        .delivery_stream_name(stream)
        .set_records(Some(batch))
        .send()
        .await
        .map(|_| ())
        .map_err(|error| super::refusal_of(&error))
}

/// One `Record` holding `data`.
///
/// `Err` is a record the client itself would not build, which is a record NOT put — the same
/// failure channel a refusal by the service travels, because either way the data did not reach
/// the stream.
fn record_of(data: &[u8]) -> Result<::aws_sdk_firehose::types::Record, String> {
    ::aws_sdk_firehose::types::Record::builder()
        .data(::aws_smithy_types::Blob::new(data.to_vec()))
        .build()
        .map_err(|error| error.to_string())
}

/// What an unbatched put of several records reports: nothing was put, because one `PutRecord`
/// carries one record. [`records`] yields exactly one for an unbatched action, so this says a
/// record would have been DROPPED rather than delivered — which the rule's `errorAction`
/// reports, as every other record that did not reach the stream is.
fn unbatched_arity(records: usize) -> String {
    format!("an unbatched firehose action puts one record, so {records} records were not put")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `firehose` action with the `batchMode` and `separator` a row names.
    fn action(batch_mode: Option<bool>, separator: Option<&str>) -> FirehoseAction {
        FirehoseAction {
            role_arn: "arn:aws:iam::000000000000:role/rule".to_string(),
            delivery_stream_name: "telemetry".to_string(),
            separator: separator.map(str::to_string),
            batch_mode,
        }
    }

    /// The records of a selected message, as text.
    fn put_as(action: &FirehoseAction, message: &str) -> Vec<String> {
        records(action, message.as_bytes())
            .iter()
            .map(|record| String::from_utf8_lossy(record).into_owned())
            .collect()
    }

    /// One row of the record table: what the case is, the `batchMode` and `separator` the
    /// action names, the selected message, and the record data it must become.
    type RecordRow<'a> = (
        &'a str,
        Option<bool>,
        Option<&'a str>,
        &'a str,
        &'a [&'a str],
    );

    /// RULE: a batched action whose statement selected an ARRAY puts one record per element,
    /// and every other action puts the selected message as one record; each record carries the
    /// separator the action names.
    ///
    /// The rows differ along what the rule generalises over: `batchMode` set, unset and false;
    /// the selected message's JSON type (array of objects, array of scalars, empty array,
    /// object, scalar, text that is no JSON value); the element count; and each separator the
    /// member's own pattern admits
    /// (`smithy_query(query="shape", shape="FirehoseAction")`: `\n`, `\t`, `\r\n`, `,`) beside
    /// an action naming none.
    #[test]
    fn a_batched_array_puts_one_record_per_element_and_every_other_message_puts_one() {
        let rows: &[RecordRow<'_>] = &[
            (
                "a batched array of objects, one record each",
                Some(true),
                Some("\n"),
                r#"[{"seq":0},{"seq":1}]"#,
                &["{\"seq\":0}\n", "{\"seq\":1}\n"],
            ),
            (
                "a batched array of scalars, one record each",
                Some(true),
                Some("\t"),
                "[1,2,3]",
                &["1\t", "2\t", "3\t"],
            ),
            (
                "a batched array of one element",
                Some(true),
                Some("\r\n"),
                r#"["only"]"#,
                &["\"only\"\r\n"],
            ),
            (
                "a batched empty array, which is no record at all",
                Some(true),
                Some(","),
                "[]",
                &[],
            ),
            (
                "a batched document, which is not an array, so one record",
                Some(true),
                Some("\n"),
                r#"{"seq":0}"#,
                &["{\"seq\":0}\n"],
            ),
            (
                "a batched scalar, which is not an array either",
                Some(true),
                Some("\n"),
                "42",
                &["42\n"],
            ),
            (
                "a batched payload that is no JSON value",
                Some(true),
                Some("\n"),
                "not a document",
                &["not a document\n"],
            ),
            (
                "an unbatched array, which is one record carrying the whole array",
                Some(false),
                Some("\n"),
                r#"[{"seq":0},{"seq":1}]"#,
                &["[{\"seq\":0},{\"seq\":1}]\n"],
            ),
            (
                "an action naming no batchMode, which is unbatched",
                None,
                Some(","),
                r#"[{"seq":0},{"seq":1}]"#,
                &["[{\"seq\":0},{\"seq\":1}],"],
            ),
            (
                "an action naming no separator, which puts the data as selected",
                Some(true),
                None,
                r#"[{"seq":0},{"seq":1}]"#,
                &["{\"seq\":0}", "{\"seq\":1}"],
            ),
        ];
        for (case, batch_mode, separator, message, expected) in rows {
            let actual = put_as(&action(*batch_mode, *separator), message);
            assert_eq!(
                actual.as_slice(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the call the action's role has to grant is the one `batchMode` chooses.
    #[test]
    fn batch_mode_decides_which_put_the_role_has_to_grant() {
        let rows: &[(&str, Option<bool>, &str)] = &[
            ("a batched action", Some(true), PUT_RECORD_BATCH_ACTION),
            ("an unbatched action", Some(false), PUT_RECORD_ACTION),
            ("an action naming no batchMode", None, PUT_RECORD_ACTION),
        ];
        for (case, batch_mode, expected) in rows {
            let actual = put_action(&action(*batch_mode, None));
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a delivery stream's ARN names the service, the Region it lives in, the account and
    /// the stream, which is the resource a grant for the put names.
    #[test]
    fn a_delivery_stream_arn_names_the_region_and_the_stream() {
        let rows: &[(&str, &str, &str)] = &[
            ("a stream in the signing Region", "us-east-1", "telemetry"),
            ("a stream in another Region", "eu-west-1", "archive-stream"),
            ("a stream whose name carries a dot", "us-west-2", "a.b-c_1"),
        ];
        for (case, region, name) in rows {
            let actual = delivery_stream_arn(region, name);
            let expected = format!(
                "arn:aws:firehose:{region}:{}:deliverystream/{name}",
                ::emulator_server::emulator_account_id()
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
