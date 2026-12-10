// SPDX-License-Identifier: CC0-1.0

//! What a `LAMBDA()` metric-math call HANDS its connector: every argument as the JSON value of
//! the kind its literal is written in.
//!
//! Driven end to end over the wire through the real `MultiServiceRouter` with CloudWatch and AWS
//! Lambda on one engine, so what is asserted is what the RUNNING connector actually received: the
//! handler echoes the argument array it was handed, in JSON, as the label of the series it
//! answers, and the label a client then reads off `GetMetricData` is the argument list the
//! function saw.
//!
//! The RULE asserted: each argument a `LAMBDA()` call passes reaches the connector as a JSON
//! value of that literal's own type — a quoted string as a JSON string, a numeric literal as a
//! JSON number, and the two boolean words as the JSON literals `true`/`false` — so a connector
//! that type-checks an argument, or uses a boolean directly, reads the value the expression
//! wrote rather than a rendering of it.
//!
//! The rows differ along what the rule generalises over: the kind of every literal (string,
//! number, boolean), the case a bare word is written in, whether a boolean's letters are QUOTED
//! (which makes them a string and nothing else), the sign and the fractional part of a number,
//! how MANY arguments the call carries, and the order the kinds appear in.
//!
//! Beside it, the bound on how many PARAMETERS one such call may be written with: the connector's
//! name and the values after it are counted together, and a call past the bound is refused
//! instead of being made.

use std::io::Write as _;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::harness::{error_code, error_message, Emulator};
use crate::lambda_alarm_actions::{emulator_with_lambda, lambda, until_active};
use crate::metric_data_source_queries::{base_time, grant_data_source, read, result_of};

/// How many parameters one `LAMBDA()` call may carry, the connector's name included — so a call
/// names a connector and passes at most nineteen values.
const MAX_PARAMETERS: usize = 20;

/// The module and attribute the deployment package carries its handler as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The role the created connector names. No IAM store is mounted here, so it is a value the
/// create carries rather than a record this suite relies on.
const ROLE: &str = "arn:aws:iam::000000000000:role/lambda-exec";

/// The connector this suite deploys: it echoes the argument array it was handed, serialised as
/// JSON, as the LABEL of the one series it answers — so the types the function received are
/// readable off the response a client gets, and one function serves every row.
///
/// The separators are the compact ones, so the text is the same rendering `serde_json` gives the
/// array a row expects and the comparison is of the VALUES rather than of two spacings.
const CONNECTOR_SOURCE: &str = r#"
import json

def lambda_handler(event, context):
    request = event.get("GetMetricDataRequest") or {}
    arguments = request.get("Arguments")
    if arguments is None:
        arguments = []
    start = int(request.get("StartTime") or 0)
    period = int(request.get("Period") or 60)
    return {"MetricDataResults": [{
        "StatusCode": "Complete",
        "Label": json.dumps(arguments, separators=(",", ":")),
        "Timestamps": [start, start + period],
        "Values": [1.0, 2.0],
    }]}
"#;

/// A .zip deployment package holding the connector as `lambda_function.py`, base64-encoded the
/// way `FunctionCode$ZipFile` carries one.
fn package() -> String {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(CONNECTOR_SOURCE.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    base64::engine::general_purpose::STANDARD.encode(buffer.into_inner())
}

/// Create the connector this suite reads through.
async fn create_connector(emulator: &Emulator, case: &str, name: &str) {
    let (status, created) = lambda(
        emulator,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": 20,
            "Code": {"ZipFile": package()},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected HTTP 201 from Lambda CreateFunction, got {status} ({created})"
    );
}

/// One row: the argument list the expression writes after the connector's name, and the JSON
/// array the connector must be handed for it.
struct Row {
    case: &'static str,
    /// The arguments as the expression spells them, without the connector's name; empty for a
    /// call that passes none.
    written: String,
    /// The array the function must receive.
    expected: Value,
}

/// The nineteen-argument row: the kinds interleaved, then a run of plain strings — the shape a
/// caller uses to pass a connector a dataset name, two flags and a list of parameters.
fn many_arguments() -> Row {
    let parameters: Vec<String> = (0..14).map(|index| format!("p{index}")).collect();
    let written = format!(
        "'series', true, 3.25, false, 42.0, {}",
        parameters
            .iter()
            .map(|parameter| format!("'{parameter}'"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let mut expected = vec![json!("series"), json!(true), json!(3.25), json!(false), json!(42.0)];
    expected.extend(parameters.iter().map(|parameter| json!(parameter)));
    Row {
        case: "nineteen arguments of every kind, interleaved",
        written,
        expected: Value::Array(expected),
    }
}

/// RULE: every argument of a `LAMBDA()` call reaches the connector as a JSON value of its own
/// literal's type — strings as strings, numbers as numbers and the boolean words as `true` and
/// `false`.
#[tokio::test]
async fn a_data_source_call_hands_its_connector_typed_arguments() {
    let case = "a connector echoing the arguments it was handed";
    let emulator = emulator_with_lambda();
    let base = base_time();
    let function = "argument-echo-connector";
    create_connector(&emulator, case, function).await;
    grant_data_source(&emulator, case, function, None).await;
    until_active(&emulator, case, function).await;

    let rows = [
        Row {
            case: "a quoted string",
            written: "'series'".to_string(),
            expected: json!(["series"]),
        },
        Row {
            case: "a bare word that spells no value of this language",
            written: "loadtest".to_string(),
            expected: json!(["loadtest"]),
        },
        Row {
            case: "the two boolean words",
            written: "true, false".to_string(),
            expected: json!([true, false]),
        },
        Row {
            case: "the boolean words in other cases",
            written: "TRUE, False".to_string(),
            expected: json!([true, false]),
        },
        Row {
            case: "the boolean words QUOTED, which makes them strings",
            written: "'true', 'false'".to_string(),
            expected: json!(["true", "false"]),
        },
        Row {
            case: "a whole number, a fractional one and a negative one",
            written: "42.0, 3.25, -7".to_string(),
            expected: json!([42.0, 3.25, -7.0]),
        },
        Row {
            case: "a boolean between two strings",
            written: "'before', true, 'after'".to_string(),
            expected: json!(["before", true, "after"]),
        },
        Row {
            case: "a boolean between two numbers",
            written: "1, false, 2".to_string(),
            expected: json!([1.0, false, 2.0]),
        },
        many_arguments(),
        Row {
            case: "no arguments beyond the connector's name",
            written: String::new(),
            expected: json!([]),
        },
    ];

    for row in rows {
        let expression = if row.written.is_empty() {
            format!("LAMBDA('{function}')")
        } else {
            format!("LAMBDA('{function}', {})", row.written)
        };
        let (status, body) = read(
            &emulator,
            base,
            json!([{"Id": "source", "Expression": expression, "Period": 60}]),
        )
        .await;
        let case = row.case;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 for {expression:?}, got {status} with {body}"
        );
        let (label, found_status, values) = result_of(&body, "source");
        assert_eq!(
            found_status, "Complete",
            "case {case:?}: expected the status Complete for {expression:?}, got \
             {found_status:?} in {body}"
        );
        assert_eq!(
            values,
            vec![1.0, 2.0],
            "case {case:?}: expected the connector's series for {expression:?}, got {values:?} \
             in {body}"
        );
        let handed: Value = serde_json::from_str(&label).unwrap_or(Value::Null);
        assert_eq!(
            handed, row.expected,
            "case {case:?}: expected the connector of {expression:?} to be handed \
             {}, got {label:?}",
            row.expected
        );
    }
}

/// RULE: a boolean argument and the string spelling it are DIFFERENT arguments, so two calls
/// differing only in that are answered by their own invocations rather than one serving both.
#[tokio::test]
async fn a_boolean_argument_is_not_the_string_spelling_it() {
    let case = "two calls differing only in an argument's type";
    let emulator = emulator_with_lambda();
    let base = base_time();
    let function = "argument-type-connector";
    create_connector(&emulator, case, function).await;
    grant_data_source(&emulator, case, function, None).await;
    until_active(&emulator, case, function).await;

    // Both calls arrive in ONE request, so a store that keyed them the same would answer the
    // second with the first's invocation.
    let (status, body) = read(
        &emulator,
        base,
        json!([
            {
                "Id": "typed",
                "Expression": format!("LAMBDA('{function}', true)"),
                "Period": 60,
            },
            {
                "Id": "quoted",
                "Expression": format!("LAMBDA('{function}', 'true')"),
                "Period": 60,
            },
        ]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {body}"
    );
    for (id, expected) in [("typed", json!([true])), ("quoted", json!(["true"]))] {
        let (label, _status, _values) = result_of(&body, id);
        let handed: Value = serde_json::from_str(&label).unwrap_or(Value::Null);
        assert_eq!(
            handed, expected,
            "case {case:?}: expected the query {id:?} to hand its connector {expected}, got \
             {label:?} in {body}"
        );
    }
}

/// RULE: one `LAMBDA()` call is written with at most twenty PARAMETERS — the connector's name and
/// the values after it counted together — and a call carrying more is refused for the query that
/// wrote it, with nothing invoked for it.
///
/// The rows differ along how many values the call passes: well under the bound, at the bound, and
/// one past it; the row past the bound is the refusal, the others are answered.
#[tokio::test]
async fn a_call_is_written_with_at_most_twenty_parameters() {
    let case = "a call at the parameter bound";
    let emulator = emulator_with_lambda();
    let base = base_time();
    let function = "parameter-bound-connector";
    create_connector(&emulator, case, function).await;
    grant_data_source(&emulator, case, function, None).await;
    until_active(&emulator, case, function).await;

    // The refusal carries the query's own `Id` and the bound, as a validation error of the call.
    let refusal =
        format!("Error in expression 'source': A maximum of {MAX_PARAMETERS} parameters are allowed for LAMBDA()");

    for passed in [0usize, 1, MAX_PARAMETERS - 2, MAX_PARAMETERS - 1, MAX_PARAMETERS] {
        let case = format!("a call passing {passed} value(s) after the connector's name");
        let written: Vec<String> = (0..passed).map(|index| format!("'v{index}'")).collect();
        let expression = if written.is_empty() {
            format!("LAMBDA('{function}')")
        } else {
            format!("LAMBDA('{function}', {})", written.join(", "))
        };
        let (status, body) = read(
            &emulator,
            base,
            json!([{"Id": "source", "Expression": expression, "Period": 60}]),
        )
        .await;
        // The name is one parameter, so a call passing fewer values than the bound is within it.
        if passed < MAX_PARAMETERS {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {body}"
            );
            let (label, _status, _values) = result_of(&body, "source");
            let handed: Value = serde_json::from_str(&label).unwrap_or(Value::Null);
            let expected = Value::Array(
                (0..passed).map(|index| json!(format!("v{index}"))).collect(),
            );
            assert_eq!(
                handed, expected,
                "case {case:?}: expected the connector to be handed {expected}, got {label:?}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        let (code, message) = (error_code(&body), error_message(&body));
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected the request-validation class, got {code:?} in {body}"
        );
        assert_eq!(
            message, refusal,
            "case {case:?}: expected the message {refusal:?}, got {message:?}"
        );
    }
}
