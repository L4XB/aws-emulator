// SPDX-License-Identifier: CC0-1.0

//! What this service REFUSES on the command-execution surface, and how it says so.
//!
//! Four rules, each asserted over a set of inputs rather than one case:
//!
//! 1. an execution starts only for a command that EXISTS — an unregistered
//!    `commandArn` is refused 400 `ValidationException` naming the command, and
//!    nothing is persisted;
//! 2. an execution starts only in the form the referenced command ADMITS — a command
//!    the control plane deprecated admits none, and a command whose payload is static
//!    admits none carrying `parameters` — and such a start is refused 400
//!    `ValidationException` with nothing persisted either; the deprecation refusal is
//!    built from the request, naming the command the `commandArn` named;
//! 3. a `targetArn` the service cannot target is refused 400 with the value READ
//!    BACK out of the request — the resource type when it names an IoT resource of
//!    another type, the value itself when no thing this plane can address can be
//!    read out of it — so two rejections of two targets are distinguishable;
//! 4. a per-execution read or write for a job the thing has no execution of is
//!    404, reporting the job and the thing the request named — one form, from
//!    both operations that address a single execution.
//!
//! Every request goes over the wire (restJson1 through the multi-service router),
//! so what is asserted is the HTTP behaviour a client sees.

use serde_json::{json, Value};
use service_com_amazonaws_iotjobsdataplane_iotlaserthingjobmanagerexternalservice::state::iot_commands::CommandFacts;

use crate::support::{error_code, error_message as message, Emulator, COMMAND_ARN};

/// The one read a per-execution row makes of an execution it just started: the
/// shared harness takes this read's query string, and these rows send none.
const NO_QUERY: &str = "";

/// The status a device's own write reports in the rows that drive
/// `UpdateJobExecution` — a pending value of the model's `JobExecutionStatus`, so
/// what the row asserts is the refusal and not a transition.
fn in_progress_report() -> Value {
    json!({"status": "IN_PROGRESS"})
}

/// A thing ARN for `thing_name` in the `aws` partition — the accepted target
/// form, used as the fixed half of the command-existence rows.
fn thing_arn(thing_name: &str) -> String {
    format!("arn:aws:iot:us-east-1:111122223333:thing/{thing_name}")
}

/// RULE: `StartCommandExecution` starts an execution only for a command that
/// EXISTS ("using the command created with the CreateCommand API, start a command
/// execution on a specific device"). A `commandArn` naming no command is refused
/// 400 `ValidationException` whose message names that command, and nothing is
/// persisted for the target; a registered one is accepted and the execution is
/// readable back.
///
/// The rows differ in command id, region, partition and account — a command is
/// identified by its whole ARN, so the same id in another region is another
/// command.
#[tokio::test]
async fn an_execution_starts_only_for_a_command_that_exists() {
    const REGISTERED: &[&str] = &[
        "arn:aws:iot:us-east-1:111122223333:command/reboot",
        "arn:aws-cn:iot:cn-north-1:444455556666:command/install_firmware",
    ];
    let emulator = Emulator::with_commands(
        &REGISTERED
            .iter()
            .map(|command_arn| (*command_arn, CommandFacts::default()))
            .collect::<Vec<(&str, CommandFacts)>>(),
    );

    // (case, thing, commandArn, exists)
    let rows: [(&str, &str, &str, bool); 6] = [
        (
            "a registered command",
            "laser-exists-1",
            REGISTERED[0],
            true,
        ),
        (
            "a registered command in another partition and region",
            "laser-exists-2",
            REGISTERED[1],
            true,
        ),
        (
            "a command id nobody created",
            "laser-absent-1",
            "arn:aws:iot:us-east-1:111122223333:command/no-such-command",
            false,
        ),
        (
            "a registered id in another region",
            "laser-absent-2",
            "arn:aws:iot:eu-west-1:111122223333:command/reboot",
            false,
        ),
        (
            "a registered id in another account",
            "laser-absent-3",
            "arn:aws:iot:us-east-1:999988887777:command/reboot",
            false,
        ),
        (
            "a command id that only prefixes a registered one",
            "laser-absent-4",
            "arn:aws:iot:us-east-1:111122223333:command/reboo",
            false,
        ),
    ];

    for (case, thing, command_arn, exists) in rows {
        // The device exists in every row: what this table varies is the COMMAND, so the
        // target is registered as `iot:CreateThing` leaves it (a start is served only on a
        // device the registry holds — `command_execution_target_registry.rs`).
        emulator.register_thing(thing);
        let (status, body) = emulator
            .start_command(&thing_arn(thing), command_arn, None)
            .await;
        if exists {
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 for a command that exists, got {status} {body}"
            );
            let execution_id = body["executionId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected an executionId, got {body}"))
                .to_string();

            // Round trip: the execution the accept created is readable back, and
            // its job document names the command it was started for.
            let (status, described) = emulator.describe(thing, &execution_id, NO_QUERY).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the started execution to be readable, got {status} {described}"
            );
            let document: Value = serde_json::from_str(
                described["execution"]["jobDocument"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: no jobDocument in {described}")),
            )
            .unwrap_or_else(|error| panic!("case {case:?}: the job document must be JSON: {error}"));
            assert_eq!(
                document["commandArn"], command_arn,
                "case {case:?}: the job document names the command, got {document}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for a command that does not exist, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
        let command_name = command_arn.rsplit('/').next().unwrap_or_default();
        assert_eq!(
            message(&body),
            format!("The command {command_name} was not found."),
            "case {case:?}: the refusal must name the missing command, got {body}"
        );

        // A refused start persists NOTHING: the target keeps an empty queue.
        let (status, pending) = emulator.pending(thing).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the queue read, got {status} {pending}"
        );
        assert_eq!(
            pending["queuedJobs"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: a refused start must queue nothing, got {pending}"
        );
    }
}

/// RULE: a `targetArn` the service cannot target is refused 400
/// `ValidationException` with a message built FROM THE REQUEST: it states how the
/// supplied value was READ — the resource type parsed out of it when it names an
/// IoT resource, the value itself when no IoT resource type can be read out of it
/// — followed by "not supported as a target". The one supported type is an IoT
/// `thing` (`targetArn` is "the ARN of the device where the command execution is
/// occurring").
///
/// The rows differ in the resource type named, in which of the two forms AWS
/// writes a resource in (`<type>/<id>` and `<type>:<id>`), in the partition and
/// region, in whether the ARN carries an id at all, in whether it is this
/// service's ARN, and in whether the value parses as an ARN. The types are those
/// of the IoT resource ARNs the service's own models write — `job/<jobId>`,
/// `thinggroup/<name>`, `command/<commandId>` (the form
/// `StartCommandExecution$commandArn` documents: "arn:aws:iot:::command/"),
/// `policy/<name>`, `cert/<id>` — plus one type no AWS service defines, to show
/// the message is parsed and not looked up in a list.
#[tokio::test]
async fn an_unsupported_target_is_read_back_in_the_refusal() {
    let emulator = Emulator::with_commands(&[(COMMAND_ARN, CommandFacts::default())]);

    // (case, targetArn, how the message must say the value was read)
    let rows: [(&str, &str, &str); 13] = [
        (
            "a job",
            "arn:aws:iot:us-east-1:111122223333:job/upgrade-42",
            "Resource type job",
        ),
        (
            "a thing group",
            "arn:aws:iot:us-east-1:111122223333:thinggroup/plant-floor",
            "Resource type thinggroup",
        ),
        (
            "a command",
            "arn:aws:iot:us-east-1:111122223333:command/reboot",
            "Resource type command",
        ),
        (
            "a policy in another partition",
            "arn:aws-us-gov:iot:us-gov-west-1:111122223333:policy/device-policy",
            "Resource type policy",
        ),
        (
            "a certificate written with a colon",
            "arn:aws:iot:eu-west-1:111122223333:cert:9f3c",
            "Resource type cert",
        ),
        (
            "a type no service defines",
            "arn:aws:iot:us-east-1:111122223333:unicorn/sparkle",
            "Resource type unicorn",
        ),
        (
            "a resource with no id at all",
            "arn:aws:iot:us-east-1:111122223333:job",
            "Resource type job",
        ),
        (
            "a thing of another service",
            "arn:aws:s3:us-east-1:111122223333:thing/laser-1",
            "Invalid target arn arn:aws:s3:us-east-1:111122223333:thing/laser-1",
        ),
        ("not an ARN", "not-an-arn", "Invalid target arn not-an-arn"),
        (
            "an ARN with too few fields",
            "arn:aws:iot:thing/laser-1",
            "Invalid target arn arn:aws:iot:thing/laser-1",
        ),
        (
            "an ARN with an empty resource",
            "arn:aws:iot:us-east-1:111122223333:",
            "Invalid target arn arn:aws:iot:us-east-1:111122223333:",
        ),
        (
            // The supported TYPE, but naming no thing: read back as the value it
            // is, since "Resource type thing not supported" would deny the one
            // type that is supported. An empty name reads the same way as none.
            "an IoT thing ARN with no name",
            "arn:aws:iot:us-east-1:111122223333:thing",
            "Invalid target arn arn:aws:iot:us-east-1:111122223333:thing",
        ),
        (
            "an IoT thing ARN with an empty name",
            "arn:aws:iot:us-east-1:111122223333:thing/",
            "Invalid target arn arn:aws:iot:us-east-1:111122223333:thing/",
        ),
    ];

    let mut reported: Vec<String> = Vec::new();
    for (case, target_arn, reading) in rows {
        let (status, body) = emulator.start_command(target_arn, COMMAND_ARN, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for an unsupported target, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
        assert_eq!(
            message(&body),
            format!("{reading} not supported as a target"),
            "case {case:?}: the refusal must read the supplied target back, got {body}"
        );
        reported.push(message(&body).to_string());
    }

    // Two rejections of two different targets are DISTINGUISHABLE, which a fixed
    // template could not be: only the two `job` rows (with and without an id)
    // share a message, so 13 rows report 12 distinct messages.
    let distinct: std::collections::BTreeSet<&String> = reported.iter().collect();
    assert_eq!(
        distinct.len(),
        12,
        "expected one message per rejected target, got {reported:?}"
    );

    // The supported type is accepted, so the refusal is about what the value
    // names and not about the ARN's shape.
    emulator.register_thing("laser-target-ok");
    let (status, body) = emulator
        .start_command(&thing_arn("laser-target-ok"), COMMAND_ARN, None)
        .await;
    assert_eq!(
        status, 200,
        "case \"a thing\": expected 200 for the supported target type, got {status} {body}"
    );
}

/// RULE: a `targetArn` of the one SUPPORTED type that still names no addressable
/// thing is refused exactly as every other value no target can be read out of — 400
/// `ValidationException` reading the supplied value back ("Invalid target arn
/// <value> not supported as a target") — so no refusal of this member carries a
/// fixed template, restates the name shape's own length bound, or quotes its
/// `@pattern` in a form of this plane's own.
///
/// Addressable is the modelled `ThingName`: 1..128 characters of `[a-zA-Z0-9:_-]`
/// (source: `smithy_query(query="operation",operation="DescribeJobExecution")` for
/// `ThingName`, the grammar `service_common::iot_job_executions` holds the whole IoT
/// family to), since an execution stored under any other name could never be
/// addressed through this plane's `/things/{thingName}` operations.
///
/// The refused rows differ in WHICH part of that grammar the name breaks — an
/// excluded punctuation mark, a space, a dot, a second separator inside the resource
/// field, a non-ASCII letter — and in LENGTH: one character past the published
/// maximum. The accepted rows are that grammar's own boundaries: the shortest name,
/// a name of exactly the maximum length, and one carrying every character class it
/// admits.
#[tokio::test]
async fn a_thing_arn_naming_no_addressable_thing_is_read_back_in_the_refusal() {
    const MAX_LEN: usize = ::service_common::iot_job_executions::MAX_THING_NAME_LEN;
    let emulator = Emulator::with_commands(&[(COMMAND_ARN, CommandFacts::default())]);

    let too_long = "x".repeat(MAX_LEN + 1);
    // (case, the thing name the ARN's resource field carries)
    let refused: [(&str, &str); 6] = [
        ("an excluded punctuation mark", "bad!name"),
        ("a space", "laser 1"),
        ("a dot", "laser.1"),
        ("a second separator inside the resource field", "bay/laser-1"),
        ("a non-ASCII letter", "lasér-1"),
        ("one character past the maximum length", too_long.as_str()),
    ];

    let mut reported: Vec<String> = Vec::new();
    for (case, thing_name) in refused {
        let target_arn = thing_arn(thing_name);
        let (status, body) = emulator.start_command(&target_arn, COMMAND_ARN, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for an unaddressable thing, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
        assert_eq!(
            message(&body),
            format!("Invalid target arn {target_arn} not supported as a target"),
            "case {case:?}: the refusal must read the supplied target back, got {body}"
        );
        reported.push(message(&body).to_string());
    }

    // Each rejection reads its OWN value back, so the six are distinguishable — a
    // fixed sentence about the name shape would report one message six times.
    let distinct: std::collections::BTreeSet<&String> = reported.iter().collect();
    assert_eq!(
        distinct.len(),
        reported.len(),
        "expected one message per rejected target, got {reported:?}"
    );

    // (case, a name the modelled shape admits)
    let accepted: [(&str, String); 3] = [
        ("the shortest admissible name", "x".to_string()),
        ("a name of exactly the maximum length", "x".repeat(MAX_LEN)),
        ("every character class the name admits", "Laser:bay_9-a".to_string()),
    ];
    for (case, thing_name) in accepted {
        emulator.register_thing(&thing_name);
        let (status, body) = emulator
            .start_command(&thing_arn(&thing_name), COMMAND_ARN, None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 for an addressable thing, got {status} {body}"
        );
        // The accepted start is REAL: the named device's queue holds the execution.
        let (status, pending) = emulator.pending(&thing_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the queue read, got {status} {pending}"
        );
        assert_eq!(
            pending["queuedJobs"].as_array().map(Vec::len),
            Some(1),
            "case {case:?}: the started execution must be queued for the target, got {pending}"
        );
    }
}

/// RULE: an operation that addresses ONE job execution takes the job and the
/// thing as required path labels, so when the thing has no execution of that job
/// it answers 404 `ResourceNotFoundException` with a message built from those two
/// request members — the same form from `DescribeJobExecution` and
/// `UpdateJobExecution`.
///
/// The rows differ in whether the thing is unknown or merely has other
/// executions, and in the form of the job id (hyphens, underscores, digits,
/// mixed case, a 64-character id).
#[tokio::test]
async fn a_missing_execution_reports_the_job_and_the_thing_it_was_asked_for() {
    let emulator = Emulator::with_commands(&[(COMMAND_ARN, CommandFacts::default())]);

    // A thing that DOES hold an execution, so a missing job on a known thing is
    // covered as well as one on a thing nobody has ever targeted.
    emulator.register_thing("laser-known");
    let (status, started) = emulator
        .start_command(&thing_arn("laser-known"), COMMAND_ARN, None)
        .await;
    assert_eq!(status, 200, "seeding an execution: got {status} {started}");

    // (case, thing, jobId)
    let rows: [(&str, &str, &str); 5] = [
        ("a thing with no executions", "laser-unknown", "upgrade-7"),
        ("a thing that holds another execution", "laser-known", "upgrade-7"),
        ("an underscored job id", "laser-known", "upgrade_firmware_2"),
        ("a numeric job id", "laser-unknown", "20261022"),
        (
            "a 64-character job id",
            "laser-unknown",
            "jjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjj",
        ),
    ];

    for (case, thing, job_id) in rows {
        let expected = format!("Job {job_id} not found for {thing}");
        for (operation, (status, body)) in [
            (
                "DescribeJobExecution",
                emulator.describe(thing, job_id, NO_QUERY).await,
            ),
            (
                "UpdateJobExecution",
                emulator.update(thing, job_id, in_progress_report()).await,
            ),
        ] {
            assert_eq!(
                status, 404,
                "case {case:?} ({operation}): expected 404, got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case:?} ({operation}): expected ResourceNotFoundException, got {body}"
            );
            assert_eq!(
                message(&body),
                expected,
                "case {case:?} ({operation}): expected {expected:?}, got {body}"
            );
        }
    }

    // The execution that DOES exist is still found, so the 404 is about the job
    // and not about the operation.
    let execution_id = started["executionId"]
        .as_str()
        .unwrap_or_else(|| panic!("expected an executionId, got {started}"));
    let (status, body) = emulator
        .describe("laser-known", execution_id, NO_QUERY)
        .await;
    assert_eq!(
        status, 200,
        "the seeded execution must still be readable, got {status} {body}"
    );
}

/// RULE: a start is served only in the form the referenced COMMAND admits. A command
/// the control plane has DEPRECATED (`iot:UpdateCommand$deprecated`) is no longer one
/// new executions may be created from, and a command whose payload is STATIC (created
/// with a literal `payload` and no `payloadTemplate`) has no placeholder a
/// per-execution parameter could fill, so a start carrying `parameters` against one is
/// not a request the service can honor. Either is refused 400 `ValidationException`,
/// and the refusal persists nothing; everything else about the same command is
/// accepted.
///
/// The rows span both facts the shared index carries and both ways a start can be
/// shaped: which payload kind the command has, whether it has been deprecated, and
/// whether the start carries parameters (and how many, of which modelled types).
#[tokio::test]
async fn a_command_admits_only_the_starts_its_payload_and_lifecycle_allow() {
    const STATIC: &str = "arn:aws:iot:us-east-1:111122223333:command/static-reboot";
    const TEMPLATED: &str = "arn:aws:iot:us-east-1:111122223333:command/templated-reboot";
    const STATIC_DEPRECATED: &str = "arn:aws:iot:us-east-1:111122223333:command/static-retired";
    const TEMPLATED_DEPRECATED: &str =
        "arn:aws:iot:us-east-1:111122223333:command/templated-retired";

    let emulator = Emulator::with_commands(&[
        (
            STATIC,
            CommandFacts {
                static_payload: true,
                deprecated: false,
            },
        ),
        (TEMPLATED, CommandFacts::default()),
        (
            STATIC_DEPRECATED,
            CommandFacts {
                static_payload: true,
                deprecated: true,
            },
        ),
        (
            TEMPLATED_DEPRECATED,
            CommandFacts {
                static_payload: false,
                deprecated: true,
            },
        ),
    ]);

    /// The refusal a start against a static-payload command carrying parameters gets.
    const STATIC_PAYLOAD_REFUSAL: &str =
        "The parameters option is unsupported for commands with static payloads.";

    /// The refusal a start against a DEPRECATED command gets, which names the command
    /// the request's `commandArn` named and states that it has been deprecated.
    fn deprecated_refusal(command_arn: &str) -> String {
        format!(
            "The command {} has been deprecated.",
            command_arn.rsplit('/').next().unwrap_or_default()
        )
    }

    /// One start the table makes: which command it names, how it is shaped, and what the
    /// service answers.
    struct Row {
        case: &'static str,
        thing: &'static str,
        command_arn: &'static str,
        /// The `parameters` the start carries, as the request body renders them; empty
        /// when it carries none. (`CommandExecutionParameterMap` is modelled `len 1..`,
        /// so an EMPTY map is refused by the constraint before the handler and is not
        /// one of these rows.)
        parameters: &'static str,
        /// Whether the service serves the start; a row it refuses states which refusal.
        served: bool,
    }

    let rows: [Row; 8] = [
        Row {
            case: "a static-payload command, started with no parameters",
            thing: "laser-admits-1",
            command_arn: STATIC,
            parameters: "",
            served: true,
        },
        Row {
            case: "a static-payload command, started with one parameter",
            thing: "laser-admits-2",
            command_arn: STATIC,
            parameters: r#"{ "level": { "S": "high" } }"#,
            served: false,
        },
        Row {
            case: "a static-payload command, started with parameters of several types",
            thing: "laser-admits-3",
            command_arn: STATIC,
            parameters: r#"{ "level": { "S": "high" }, "retries": { "I": 2 }, "dry": { "B": true } }"#,
            served: false,
        },
        Row {
            case: "a templated command, started with parameters",
            thing: "laser-admits-4",
            command_arn: TEMPLATED,
            parameters: r#"{ "level": { "S": "high" } }"#,
            served: true,
        },
        Row {
            case: "a templated command, started with none",
            thing: "laser-admits-5",
            command_arn: TEMPLATED,
            parameters: "",
            served: true,
        },
        Row {
            case: "a deprecated static-payload command",
            thing: "laser-admits-6",
            command_arn: STATIC_DEPRECATED,
            parameters: "",
            served: false,
        },
        Row {
            case: "a deprecated static-payload command, started with parameters",
            thing: "laser-admits-7",
            command_arn: STATIC_DEPRECATED,
            parameters: r#"{ "level": { "S": "high" } }"#,
            served: false,
        },
        Row {
            case: "a deprecated templated command",
            thing: "laser-admits-8",
            command_arn: TEMPLATED_DEPRECATED,
            parameters: r#"{ "level": { "S": "high" } }"#,
            served: false,
        },
    ];

    for row in rows {
        let Row {
            case,
            thing,
            command_arn,
            parameters,
            served,
        } = row;
        // The DEPRECATION is read first: a deprecated command admits no start at all,
        // whatever shape it has.
        let refusal = if served {
            None
        } else if [STATIC_DEPRECATED, TEMPLATED_DEPRECATED].contains(&command_arn) {
            Some(deprecated_refusal(command_arn))
        } else {
            Some(STATIC_PAYLOAD_REFUSAL.to_string())
        };
        let parameters: Option<Value> = (!parameters.is_empty()).then(|| {
            serde_json::from_str(parameters)
                .unwrap_or_else(|why| panic!("case {case:?}: the row's parameters must be JSON: {why}"))
        });
        emulator.register_thing(thing);
        let (status, body) = emulator
            .start_command(&thing_arn(thing), command_arn, parameters.as_ref())
            .await;
        let (status, queue) = match &refusal {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the start to be served, got {status} {body}"
                );
                assert!(
                    body["executionId"].as_str().is_some_and(|id| !id.is_empty()),
                    "case {case:?}: a served start mints an executionId, got {body}"
                );
                emulator.pending(thing).await
            }
            Some(expected) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the start to be refused 400, got {status} {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "ValidationException",
                    "case {case:?}: expected ValidationException, got {body}"
                );
                assert_eq!(
                    message(&body),
                    *expected,
                    "case {case:?}: expected {expected:?}, got {body}"
                );
                emulator.pending(thing).await
            }
        };
        assert_eq!(status, 200, "case {case:?}: the queue read must answer 200, got {queue}");
        // A refusal persists NOTHING, and a served start persists exactly one
        // execution: the device's queue is the record of which of the two happened.
        assert_eq!(
            queue["queuedJobs"].as_array().map(Vec::len),
            Some(usize::from(refusal.is_none())),
            "case {case:?}: expected {} queued execution(s), got {queue}",
            usize::from(refusal.is_none())
        );
    }
}

/// RULE: the refusal of a start whose command the control plane has DEPRECATED is built
/// FROM THE REQUEST — the modelled `ValidationException` (HTTP 400) whose message names
/// the command the supplied `commandArn` named and states that THAT command has been
/// deprecated — so two rejections of two deprecated commands are distinguishable
/// rather than one fixed template, and nothing is persisted for the target device.
///
/// The rows differ in what the rule generalises over: the form of the command id
/// (hyphens, underscores, digits, mixed case, a 64-character id — `CommandId` is
/// modelled `len 1..64, ^[a-zA-Z0-9_-]+$`), the partition, region and account of the
/// command's ARN, and the command's payload kind — a deprecated command admits no start
/// whichever payload it carries, and the message depends on none of these except the
/// command the ARN names.
#[tokio::test]
async fn a_deprecated_command_is_read_back_in_the_refusal() {
    /// One deprecated command, and the start the table makes against it.
    struct Row {
        case: &'static str,
        thing: &'static str,
        command_arn: &'static str,
        /// Whether the command was created with a literal, static payload.
        static_payload: bool,
    }

    let rows: [Row; 6] = [
        Row {
            case: "a hyphenated command id",
            thing: "laser-retired-1",
            command_arn: "arn:aws:iot:us-east-1:111122223333:command/reboot-now",
            static_payload: true,
        },
        Row {
            case: "an underscored command id, templated payload",
            thing: "laser-retired-2",
            command_arn: "arn:aws:iot:us-east-1:111122223333:command/install_firmware_2",
            static_payload: false,
        },
        Row {
            case: "a numeric command id",
            thing: "laser-retired-3",
            command_arn: "arn:aws:iot:us-east-1:111122223333:command/20261024",
            static_payload: true,
        },
        Row {
            case: "a mixed-case command id, templated payload",
            thing: "laser-retired-4",
            command_arn: "arn:aws:iot:eu-west-1:111122223333:command/Reboot_Laser-7",
            static_payload: false,
        },
        Row {
            case: "a 64-character command id",
            thing: "laser-retired-5",
            command_arn: "arn:aws:iot:us-east-1:111122223333:command/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
            static_payload: true,
        },
        Row {
            case: "a command of another partition and account",
            thing: "laser-retired-6",
            command_arn: "arn:aws-cn:iot:cn-north-1:444455556666:command/eject",
            static_payload: true,
        },
    ];

    /// A command that is NOT deprecated, to show the refusal is about the deprecation
    /// and not about the ARN or the payload kind.
    const LIVE: &str = "arn:aws:iot:us-east-1:111122223333:command/reboot-now-live";

    let mut registered: Vec<(&str, CommandFacts)> = rows
        .iter()
        .map(|row| {
            (
                row.command_arn,
                CommandFacts {
                    static_payload: row.static_payload,
                    deprecated: true,
                },
            )
        })
        .collect();
    registered.push((LIVE, CommandFacts::default()));
    let emulator = Emulator::with_commands(&registered);

    let mut reported: Vec<String> = Vec::new();
    for row in &rows {
        let Row {
            case,
            thing,
            command_arn,
            ..
        } = *row;
        let command_id = command_arn.rsplit('/').next().unwrap_or_default();
        let (status, body) = emulator
            .start_command(&thing_arn(thing), command_arn, None)
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for a deprecated command, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
        assert_eq!(
            message(&body),
            format!("The command {command_id} has been deprecated."),
            "case {case:?}: the refusal must name the deprecated command the request \
             named, got {body}"
        );
        reported.push(message(&body).to_string());

        // The refused start persists NOTHING: the target keeps an empty queue.
        let (status, pending) = emulator.pending(thing).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the queue read, got {status} {pending}"
        );
        assert_eq!(
            pending["queuedJobs"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: a refused start must queue nothing, got {pending}"
        );
    }

    // One message per rejected command, which a fixed template could not be.
    let distinct: std::collections::BTreeSet<&String> = reported.iter().collect();
    assert_eq!(
        distinct.len(),
        rows.len(),
        "expected one message per deprecated command, got {reported:?}"
    );

    // The command that was never deprecated is still one an execution starts for.
    emulator.register_thing("laser-retired-live");
    let (status, body) = emulator
        .start_command(&thing_arn("laser-retired-live"), LIVE, None)
        .await;
    assert_eq!(
        status, 200,
        "case \"a command that is not deprecated\": expected the start to be served, got \
         {status} {body}"
    );
}
