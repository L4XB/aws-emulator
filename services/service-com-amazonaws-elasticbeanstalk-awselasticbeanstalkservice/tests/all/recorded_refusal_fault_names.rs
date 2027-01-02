// SPDX-License-Identifier: CC0-1.0

//! WHICH name event history carries for a refusal of this service, beside the code the caller
//! was answered with.
//!
//! RULE: a record's `errorCode` is the name of the FAULT the service raised, which is not
//! always the legacy awsQuery `<Code>` its envelope carries — a fault of the request framework
//! the Query APIs share is a shape whose name ends in `Exception` and whose `awsQueryError`
//! code is the shorter legacy spelling, so the caller reads the code and the record reports the
//! shape — while a fault this service's OWN model declares is propagated unchanged, because
//! every error shape of it carries an `awsQueryError.code` equal to its own name. The
//! `errorMessage` follows the same split: a framework fault is no shape of this API, so this
//! control plane hands CloudTrail no message of its own for one and the record carries the fixed
//! text AWS words it with, where a fault the model declares records the very sentence the caller
//! was answered with.
//!
//! The pairing of the two spellings is read off the model of the Query service of this
//! workspace that DOES declare those framework shapes: `InvalidParameterValueException`,
//! `InvalidParameterCombinationException` and `MissingRequiredParameterException` carry the
//! `awsQueryError` codes `InvalidParameterValue`, `InvalidParameterCombination` and
//! `MissingParameter` respectively
//! (`smithy_query(query="shape",shape="InvalidParameterValueException,InvalidParameterCombinationException,MissingRequiredParameterException")`
//! on Amazon CloudWatch's model). This service's own modelled faults are read off its own model
//! (`smithy_query(query="operation",operation="ListTagsForResource")` declares
//! `ResourceNotFoundException` with the `awsQueryError` code `ResourceNotFoundException` and
//! `ResourceTypeNotSupportedException` with its own name likewise).
//!
//! The rows span what the rule generalises over: every class of refusal this service answers
//! that the two spellings differ for, each raised by a different kind of statement about the
//! request (a resource that is not there, two members that cannot be used together, a selector
//! the request left out) and reached through more than one operation and both kinds of call,
//! closed by the modelled faults whose record carries the very code the caller read.
//!
//! The two surfaces are held apart per row: the CALLER reads the legacy code and the sentence
//! that names what it asked for, built from the very request it sent, while the RECORD of that
//! same call names the fault and — for a framework fault — carries the fixed text. The record's
//! own shape is held to the rest of the rule beside the two names: a refused call reports the
//! parameters it was dispatched with under CloudTrail's lower-first-letter spelling and answered
//! nothing, so its record carries no `responseElements`.
//!
//! Every call goes over the wire through the shared harness exactly as a client's would, and
//! the records are read back out of the SHARED log in the engine the service was mounted on:
//! the one store CloudTrail's `LookupEvents` reports.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};

use crate::harness::{Emulator, TEST_REGION};
use crate::lifecycle::account;

/// An environment name no call of this suite creates, for the rows whose call the handler
/// refuses for the environment it names. Four characters at least, as `EnvironmentName`'s own
/// `@length 4..40` requires, so the request reaches the handler.
const GHOST_ENVIRONMENT: &str = "faulted-ghost";

/// The text a record carries in place of the sentence the caller read, for a fault of the shared
/// request framework: spelled here independently of the crate under test.
const UNREPORTED: &str = "An unknown error occurred";

/// One refused call under test: what it asks for, the code its CALLER reads, and the fault name
/// its record carries.
struct Refused {
    case: &'static str,
    /// The `Action` the call names, which is the record's `eventName`.
    action: &'static str,
    params: Vec<(&'static str, String)>,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// The `<Code>` of the error envelope the caller is answered with.
    answered_code: &'static str,
    /// The `errorCode` the record carries — the fault shape's own name.
    recorded_code: &'static str,
    /// The `errorMessage` the record carries: the fixed text for a fault of the shared request
    /// framework, which is no shape of this API, and `None` where it is the caller's own
    /// sentence.
    recorded_message: Option<&'static str>,
    /// The sentence the CALLER is answered with, where the row states it: the fixed text of that
    /// refusal class with the value the request itself carried filled in. `None` where the row
    /// leaves the caller's own wording to the suite that owns it.
    answered_message: Option<String>,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold — the members the
    /// refused call was dispatched with; empty where the request carried no member at all.
    parameters: Vec<(&'static str, Value)>,
}

/// One row's parameters, owned so a table can mix literals with values built per run.
fn owned(params: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    params
        .iter()
        .map(|(name, value)| (*name, (*value).to_string()))
        .collect()
}

/// The sentence this service answers a request that REPORTS ON an environment the account
/// does not hold with: fixed text, with the name the REQUEST carried inside the quotes.
fn no_such_environment(name: &str) -> String {
    format!("No Environment found for EnvironmentName = '{name}'.")
}

/// And the sentence the calls that act on an environment's own LIFECYCLE answer it with: the
/// account-scoped template, naming the kind of identifier, the value the request carried and
/// the account the lookup was made in.
fn no_such_environment_in_account(name: &str) -> String {
    format!("Environment not found with Name: {name} in account '{}'", account())
}

/// The ARN of an Elastic Beanstalk resource of this account and Region, as a caller submits
/// one.
fn beanstalk_arn(resource: &str) -> String {
    format!(
        "arn:aws:elasticbeanstalk:{TEST_REGION}:{}:{resource}",
        account()
    )
}

/// Every record the shared log holds, oldest first.
fn recorded(aws: &Emulator) -> Vec<ManagementEvent> {
    let log = aws.engine().state::<ManagementEventLog>();
    let guard = log.lock();
    guard.iter().cloned().collect()
}

/// RULE: event history names a refusal by the FAULT the service raised — the shape name, which
/// for the Query request framework's faults is the legacy code the caller read plus the
/// `Exception` its shape carries, and the code itself for a fault this model declares — with
/// the message that fault reports: the fixed text for a framework fault, whose shape is none of
/// this API's, and the caller's own sentence for a fault the model declares.
#[tokio::test]
async fn a_refusal_is_recorded_under_the_name_of_the_fault_it_raised() {
    let aws = Emulator::new();

    let rows = vec![
        Refused {
            case: "a write naming an environment the account does not hold",
            action: "UpdateEnvironment",
            params: owned(&[
                ("EnvironmentName", GHOST_ENVIRONMENT),
                ("Description", "never applied"),
            ]),
            read_only: false,
            answered_code: "InvalidParameterValue",
            answered_message: Some(no_such_environment_in_account(GHOST_ENVIRONMENT)),
            recorded_code: "InvalidParameterValueException",
            recorded_message: Some(UNREPORTED),
            parameters: vec![
                ("/environmentName", json!(GHOST_ENVIRONMENT)),
                ("/description", json!("never applied")),
            ],
        },
        Refused {
            case: "a termination naming an environment the account does not hold",
            action: "TerminateEnvironment",
            params: owned(&[("EnvironmentName", GHOST_ENVIRONMENT)]),
            read_only: false,
            answered_code: "InvalidParameterValue",
            answered_message: Some(no_such_environment_in_account(GHOST_ENVIRONMENT)),
            recorded_code: "InvalidParameterValueException",
            recorded_message: Some(UNREPORTED),
            parameters: vec![("/environmentName", json!(GHOST_ENVIRONMENT))],
        },
        Refused {
            case: "a read of the health of an environment the account does not hold",
            action: "DescribeEnvironmentHealth",
            params: owned(&[("EnvironmentName", GHOST_ENVIRONMENT)]),
            read_only: true,
            answered_code: "InvalidParameterValue",
            answered_message: Some(no_such_environment(GHOST_ENVIRONMENT)),
            recorded_code: "InvalidParameterValueException",
            recorded_message: Some(UNREPORTED),
            parameters: vec![("/environmentName", json!(GHOST_ENVIRONMENT))],
        },
        Refused {
            case: "a write naming a release and a configuration in one call",
            action: "UpdateEnvironment",
            params: owned(&[
                ("EnvironmentName", GHOST_ENVIRONMENT),
                ("VersionLabel", "v1"),
                ("TemplateName", "a-template"),
            ]),
            read_only: false,
            answered_code: "InvalidParameterCombination",
            answered_message: None,
            recorded_code: "InvalidParameterCombinationException",
            recorded_message: Some(UNREPORTED),
            parameters: vec![
                ("/environmentName", json!(GHOST_ENVIRONMENT)),
                ("/versionLabel", json!("v1")),
                ("/templateName", json!("a-template")),
            ],
        },
        Refused {
            case: "a write naming neither environment selector",
            action: "UpdateEnvironment",
            params: Vec::new(),
            read_only: false,
            answered_code: "MissingRequiredParameter",
            answered_message: None,
            recorded_code: "MissingRequiredParameterException",
            recorded_message: Some(UNREPORTED),
            parameters: Vec::new(),
        },
        Refused {
            case: "a read naming neither environment selector",
            action: "DescribeEnvironmentHealth",
            params: Vec::new(),
            read_only: true,
            answered_code: "MissingParameter",
            answered_message: None,
            recorded_code: "MissingRequiredParameterException",
            recorded_message: Some(UNREPORTED),
            parameters: Vec::new(),
        },
        Refused {
            case: "a read of the tags of an application nothing resolves",
            action: "ListTagsForResource",
            params: vec![("ResourceArn", beanstalk_arn("application/never-created"))],
            read_only: true,
            answered_code: "ResourceNotFoundException",
            answered_message: Some(format!(
                "Resource not found for ARN '{}'.",
                beanstalk_arn("application/never-created")
            )),
            recorded_code: "ResourceNotFoundException",
            // A fault this model declares: the record carries the sentence the caller read.
            recorded_message: None,
            parameters: vec![(
                "/resourceArn",
                json!(beanstalk_arn("application/never-created")),
            )],
        },
        Refused {
            case: "a read of the tags of a resource type this service does not tag",
            action: "ListTagsForResource",
            params: vec![(
                "ResourceArn",
                beanstalk_arn("solutionstack/64bit Amazon Linux 2 v5.8.0 running Node.js 18"),
            )],
            read_only: true,
            answered_code: "ResourceTypeNotSupportedException",
            answered_message: Some(format!(
                "Tags aren't supported for the resource type of the ARN '{}'.",
                beanstalk_arn("solutionstack/64bit Amazon Linux 2 v5.8.0 running Node.js 18")
            )),
            recorded_code: "ResourceTypeNotSupportedException",
            recorded_message: None,
            parameters: vec![(
                "/resourceArn",
                json!(beanstalk_arn(
                    "solutionstack/64bit Amazon Linux 2 v5.8.0 running Node.js 18"
                )),
            )],
        },
    ];

    for row in &rows {
        let case = row.case;
        let before = recorded(&aws).len();
        let params: Vec<(&str, &str)> = row
            .params
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let answer = aws.call(row.action, &params).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            row.answered_code,
            "case {case:?}: expected the caller to read <Code>{}, got {}",
            row.answered_code,
            answer.body
        );
        if let Some(stated) = &row.answered_message {
            let answered_message = answer.error_message();
            assert_eq!(
                &answered_message, stated,
                "case {case:?}: expected the caller to read the sentence {stated:?}, got \
                 {answered_message:?}"
            );
        }

        let after = recorded(&aws);
        assert_eq!(
            after.len(),
            before + 1,
            "case {case:?}: expected the refused call to append exactly one management event, \
             got {} new record(s)",
            after.len() - before
        );
        let record = after
            .last()
            .expect("the log holds the record just appended")
            .to_cloudtrail_event_json();
        assert_eq!(
            record["eventName"],
            Value::String(row.action.to_string()),
            "case {case:?}: expected eventName {:?}, got {record}",
            row.action
        );
        assert_eq!(
            record["readOnly"],
            Value::Bool(row.read_only),
            "case {case:?}: expected readOnly {}, got {record}",
            row.read_only
        );
        assert_eq!(
            record["errorCode"],
            Value::String(row.recorded_code.to_string()),
            "case {case:?}: expected errorCode {:?}, got {record}",
            row.recorded_code
        );
        let expected_message = row
            .recorded_message
            .map_or_else(|| answer.error_message(), str::to_string);
        assert_eq!(
            record["errorMessage"],
            Value::String(expected_message.clone()),
            "case {case:?}: expected errorMessage {expected_message:?}, got {record}"
        );
        // The parameters the refused call was DISPATCHED with, which the record reports under
        // CloudTrail's lower-first-letter spelling of the model — the reader of event history
        // sees what was asked for, whatever the refusal then said about it.
        for (pointer, expected) in &row.parameters {
            let found = record["requestParameters"].pointer(pointer);
            assert_eq!(
                found,
                Some(expected),
                "case {case:?}: expected requestParameters{pointer} {expected}, got {record}"
            );
        }
        // Those members and no others, so a row whose request carried nothing is held to a
        // record that reports nothing rather than to no assertion at all.
        let reported: BTreeSet<&str> = record["requestParameters"]
            .as_object()
            .map(|members| members.keys().map(String::as_str).collect())
            .unwrap_or_default();
        let submitted: BTreeSet<&str> = row
            .parameters
            .iter()
            .map(|(pointer, _)| pointer.trim_start_matches('/'))
            .collect();
        assert_eq!(
            reported, submitted,
            "case {case:?}: expected requestParameters to name exactly {submitted:?}, got \
             {record}"
        );
        // A refused call answered nothing, so its record carries no `responseElements`.
        let answered = record.get("responseElements").unwrap_or(&Value::Null);
        assert!(
            answered.is_null(),
            "case {case:?}: expected no responseElements on a refused call, got {record}"
        );
    }
}
