// SPDX-License-Identifier: CC0-1.0

//! The LANGUAGE a Glue code-generation request may ask its code in, and what a refusal of that
//! member states.
//!
//! RULE: a member naming the language generated code is written in admits the set the service
//! runs, and a value outside it is refused 400 — by the surface that generates a script from a
//! GRAPH in AWS's own constraint envelope, naming the value the caller submitted, the member
//! path it was sent at, and the whole set the service PUBLISHES for that type in the order its
//! own table lists it; and by the surface that plans a MAPPING in its own sentence, carried in
//! that operation's modelled error, which names the value and no set at all.
//!
//! The published set is larger than this crate's Smithy model declares: the model declares
//! `PYTHON` and `SCALA` (`smithy_query(query="shape",shape="Language")`), while a recorded
//! refusal of a value outside the type enumerates `SQL` beside them (corpus
//! `simparity-wire-aws-v1`, fixture `glue-create-script-refuses-malformed-dag` step `task#4`).
//! What a member ADMITS stays the model's enum — the published set is what a refusal STATES,
//! which is the only place the service tells a caller what the member takes.
//!
//! The rows differ along what the rule generalises over: which operation carries the member
//! (the two that generate code from a graph and from a mapping), and how a submitted value
//! misses the set — an unknown language, a declared value in another case, one with trailing
//! space, and the empty string.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};

use crate::wire::{call, constraint_message, emulator, error_code, ok};

/// The whole value set a refusal of this member states, in the order the service lists it.
/// See the module note for the two sources.
const PUBLISHED: [&str; 3] = ["SCALA", "SQL", "PYTHON"];

/// The values the MODEL declares, which the published set has to hold as well: what a refusal
/// states cannot drop a value the model publishes.
const MODEL_DECLARED: [&str; 2] = ["PYTHON", "SCALA"];

/// Values outside the set, each missing it in a different way.
const OUTSIDE: [(&str, &str); 4] = [
    ("a language the service does not generate", "RUBY"),
    ("a declared value in lower case", "python"),
    ("a declared value with a trailing space", "SCALA "),
    ("the empty string", ""),
];

/// The request `operation` sends asking its code in `language`: the smallest graph or mapping
/// each of the two takes, so what a row varies is the language alone.
fn request_for(operation: &str, language: &str) -> Value {
    match operation {
        "GetPlan" => json!({
            "Mapping": [],
            "Source": { "DatabaseName": "sales", "TableName": "orders" },
            "Language": language,
        }),
        _ => json!({
            "DagNodes": [ { "Id": "source", "NodeType": "DataSource", "Args": [] } ],
            "Language": language,
        }),
    }
}

/// The member path a clause about the language names, as the framework's walk spells it.
const MEMBER_PATH: &str = "language";

/// The sentence the surface that PLANS a mapping refuses a language it does not plan in with:
/// fixed text around the value the request sent, naming no set. RECORDED wording.
fn not_supported(language: &str) -> String {
    format!("Language {language} not supported")
}

/// The refusal a plan whose language IS accepted reaches instead: the destination requirement,
/// which the smallest request below states none of — so an accepted value is told from a
/// refused one by which refusal it earns.
const PLAN_DESTINATION_REQUIRED: &str = "Either Sinks or Location must be non-empty.";

/// The clause a refusal of `value` carries, around the value set it states: everything before
/// the set, and everything after it.
fn clause_around_the_set(value: &str) -> (String, String) {
    (
        format!(
            "1 validation error detected: Value '{value}' at '{MEMBER_PATH}' failed to satisfy \
             constraint: Member must satisfy enum value set: ["
        ),
        "]".to_string(),
    )
}

/// The value set a clause states, as the LIST it writes it in — in the clause's own order and
/// with nothing dropped, so a caller can ask both what the set holds and how it is listed.
fn stated_values(case: &str, message: &str, value: &str) -> Vec<String> {
    let (opening, closing) = clause_around_the_set(value);
    let rest = message.strip_prefix(&opening).unwrap_or_else(|| {
        panic!("case {case:?}: expected a clause opening {opening:?}, got {message:?}")
    });
    let inside = rest.strip_suffix(&closing).unwrap_or_else(|| {
        panic!("case {case:?}: expected a clause closing {closing:?}, got {message:?}")
    });
    inside.split(", ").map(str::to_string).collect()
}

/// A value outside the set is refused by the surface that generates a script from a graph, and
/// the clause states the whole published set, in the order the service lists it and each value
/// exactly once.
#[tokio::test]
async fn a_language_outside_the_published_set_is_refused_with_that_set() {
    let router = emulator();

    for (case, language) in OUTSIDE {
        let (case, operation) = (format!("{case}, through CreateScript"), "CreateScript");
        let (status, body) = call(&router, operation, &request_for(operation, language)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {operation} must refuse the language {language:?}, got {status} \
             with {body}"
        );
        assert!(
            error_code(&body).ends_with("ValidationException"),
            "case {case:?}: expected the validator's ValidationException, got {} in {body}",
            error_code(&body)
        );
        let message = constraint_message(&body);
        assert_eq!(
            stated_values(&case, &message, language),
            PUBLISHED.iter().map(|value| (*value).to_string()).collect::<Vec<String>>(),
            "case {case:?}: the clause must state the published set as the service lists \
             it, got {message:?}"
        );
    }
}

/// The surface that PLANS a mapping is judged against the same set — the set belongs to the
/// type — and states its own sentence for a value outside it, in its modelled error. It matches
/// the set without regard to CASE, so a declared value in another case is planned rather than
/// refused.
///
/// The rows are the same departures from the set as above, plus every published value written
/// in another case.
#[tokio::test]
async fn the_planner_words_its_own_sentence_over_the_same_set() {
    let router = emulator();

    for (case, language) in OUTSIDE {
        // A declared value in another case is matched by this surface, so it is no longer a
        // value outside the set here; it is covered by the acceptance rows below.
        if PUBLISHED
            .iter()
            .any(|published| published.eq_ignore_ascii_case(language))
        {
            continue;
        }
        let case = format!("{case}, through GetPlan");
        let (status, body) = call(&router, "GetPlan", &request_for("GetPlan", language)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: GetPlan must refuse the language {language:?}, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case:?}: expected the operation's own InvalidInputException, got {} in \
             {body}",
            error_code(&body)
        );
        assert_eq!(
            body.get("Message").and_then(Value::as_str),
            Some(not_supported(language).as_str()),
            "case {case:?}: the planner names the value and no set, got {body}"
        );
    }

    for language in ["python", "Scala", "sql", "PYTHON"] {
        let (status, body) = call(&router, "GetPlan", &request_for("GetPlan", language)).await;
        assert_eq!(
            status, 400,
            "case {language:?}: the smallest plan states no destination, so it is refused for \
             that, got {status} with {body}"
        );
        assert_eq!(
            body.get("Message").and_then(Value::as_str),
            Some(PLAN_DESTINATION_REQUIRED),
            "case {language:?}: a language of the set in any case must reach the destination \
             requirement, got {body}"
        );
    }
}

/// The published set holds every value this crate's model declares: what a refusal states is a
/// superset of what the model publishes, never a different set.
#[test]
fn the_published_set_holds_every_language_the_model_declares() {
    for declared in MODEL_DECLARED {
        assert!(
            PUBLISHED.contains(&declared),
            "case {declared:?}: a language the model declares must be stated in the set, got \
             {PUBLISHED:?}"
        );
    }
}

/// And every value the model declares is served: the refusal above is the set, not the member.
#[tokio::test]
async fn every_language_the_model_declares_is_served() {
    let router = emulator();

    for language in MODEL_DECLARED {
        let answered = ok(&router, "CreateScript", &request_for("CreateScript", language)).await;
        let member = if language == "SCALA" {
            "ScalaCode"
        } else {
            "PythonScript"
        };
        assert!(
            answered.get(member).and_then(Value::as_str).is_some(),
            "case {language:?}: the code must come back in {member}, got {answered}"
        );
    }
}
