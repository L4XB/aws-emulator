// SPDX-License-Identifier: CC0-1.0

//! The two sentences DataBrew words a schedule's CRON refusals with.
//!
//! The rule pinned here: a `CronExpression` DataBrew cannot run a schedule on is refused
//! with the modelled `ValidationException` (HTTP 400) in one of TWO classes — input that
//! is not written as a `cron(...)` expression at all is told the expected FORM and
//! nothing of the request, while input that IS written as one but whose fields DataBrew
//! cannot read is refused with the expression the request carried echoed back verbatim.
//! The rule belongs to the schedule's cron expression rather than to one operation, so
//! every operation that takes one states the same two sentences; the status and the
//! error code are asserted on every row too, so a message fix cannot quietly change
//! either.
//!
//! The field ranges the second class covers are the ones the Glue DataBrew Developer
//! Guide's "Cron expressions" page documents, which
//! `CreateScheduleRequest$CronExpression`'s doc links to
//! (<https://docs.aws.amazon.com/databrew/latest/dg/jobs.cron.html>): minutes 0-59,
//! hours 0-23, day-of-month 1-31, month 1-12, day-of-week 1-7, year 1970-2199.

use serde_json::json;

use crate::databrew_harness::{label, Emulator, Reply};

/// Which of the two sentences a refusal must carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wording {
    /// Not written as a cron expression: the expected form, naming nothing of the request.
    ExpectedForm,
    /// Written as a cron expression whose fields do not read: the expression, echoed.
    EchoesTheExpression,
}

/// The sentence a refusal of `expression` must carry under `wording`.
fn expected_message(wording: Wording, expression: &str) -> String {
    match wording {
        Wording::ExpectedForm => {
            "Invalid schedule cron expression. Expected format: Cron(CRON_EXPRESSION)".to_string()
        }
        Wording::EchoesTheExpression => format!("Invalid schedule cron expression: {expression}"),
    }
}

/// The expressions DataBrew refuses, each with the class its refusal falls in.
///
/// The rows differ along what the rule generalises over: whether the input carries the
/// `cron(...)` wrapper at all, and — within the wrapper — which field is unreadable and
/// how (count, range at each published bound, alias, wildcard, step, range order). None
/// of the wrapper-less rows names a field, and the echoing rows cover fields the issue
/// did not cite as well as the one it did.
fn refused_expressions() -> Vec<(&'static str, &'static str, Wording)> {
    vec![
        // Not a cron expression at all.
        ("a bare cron body", "0 12 * * ? *", Wording::ExpectedForm),
        ("a rate expression", "rate(1 hour)", Wording::ExpectedForm),
        ("free text", "every day at noon", Wording::ExpectedForm),
        ("an empty-looking value", " ", Wording::ExpectedForm),
        (
            "a cron( with no closing paren",
            "cron(0 12 * * ? *",
            Wording::ExpectedForm,
        ),
        (
            "a closing paren with no cron(",
            "0 12 * * ? *)",
            Wording::ExpectedForm,
        ),
        (
            "the wrapper spelled in another case",
            "CRON(0 12 * * ? *)",
            Wording::ExpectedForm,
        ),
        // Written as a cron expression whose fields do not read.
        (
            "minutes one past 59",
            "cron(60 12 * * ? *)",
            Wording::EchoesTheExpression,
        ),
        (
            "minutes far past 59",
            "cron(900 12 * * ? *)",
            Wording::EchoesTheExpression,
        ),
        (
            "hours one past 23",
            "cron(0 24 * * ? *)",
            Wording::EchoesTheExpression,
        ),
        (
            "day-of-month below 1",
            "cron(0 12 0 * ? *)",
            Wording::EchoesTheExpression,
        ),
        (
            "day-of-month past 31",
            "cron(0 12 32 * ? *)",
            Wording::EchoesTheExpression,
        ),
        (
            "a month past 12",
            "cron(0 12 * 13 ? *)",
            Wording::EchoesTheExpression,
        ),
        (
            "a day-of-week past 7",
            "cron(0 12 ? * 8 *)",
            Wording::EchoesTheExpression,
        ),
        (
            "a year one before 1970",
            "cron(0 12 * * ? 1969)",
            Wording::EchoesTheExpression,
        ),
        (
            "a year one past 2199",
            "cron(0 12 * * ? 2200)",
            Wording::EchoesTheExpression,
        ),
        (
            "five fields",
            "cron(0 12 * * ?)",
            Wording::EchoesTheExpression,
        ),
        ("no fields at all", "cron()", Wording::EchoesTheExpression),
        (
            "both day fields specified",
            "cron(0 12 1 * MON *)",
            Wording::EchoesTheExpression,
        ),
        (
            "an out-of-range value inside a list",
            "cron(0,60 12 * * ? *)",
            Wording::EchoesTheExpression,
        ),
        (
            "an out-of-range bound of a range",
            "cron(0-60 12 * * ? *)",
            Wording::EchoesTheExpression,
        ),
        (
            "an unknown day alias",
            "cron(0 12 ? * FUN *)",
            Wording::EchoesTheExpression,
        ),
        (
            "a zero step",
            "cron(0/0 12 * * ? *)",
            Wording::EchoesTheExpression,
        ),
    ]
}

/// `CreateSchedule`: `POST /schedules`.
async fn create_schedule(emulator: &Emulator, name: &str, cron_expression: &str) -> Reply {
    emulator
        .call(
            "POST",
            "/schedules",
            Some(json!({"Name": name, "CronExpression": cron_expression})),
        )
        .await
}

/// `UpdateSchedule`: `PUT /schedules/{Name}`.
async fn update_schedule(emulator: &Emulator, name: &str, cron_expression: &str) -> Reply {
    emulator
        .call(
            "PUT",
            &format!("/schedules/{}", label(name)),
            Some(json!({"CronExpression": cron_expression})),
        )
        .await
}

/// `DescribeSchedule`: `GET /schedules/{Name}`.
async fn describe_schedule(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .call("GET", &format!("/schedules/{}", label(name)), None)
        .await
}

/// Assert one refusal: the status, the error code and the sentence its class requires.
fn assert_refused(case: &str, expression: &str, wording: Wording, refused: &Reply) {
    assert_eq!(
        refused.status, 400,
        "case {case:?} ({expression}): expected 400, got {} {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_type.as_deref(),
        Some("ValidationException"),
        "case {case:?} ({expression}): expected ValidationException, got {:?}",
        refused.error_type
    );
    let expected = expected_message(wording, expression);
    assert_eq!(
        refused.error_message(),
        expected,
        "case {case:?} ({expression}): expected {expected:?}, got {:?}",
        refused.error_message()
    );
}

/// `CreateSchedule` words each class with its own sentence, and the refused create
/// stores nothing: the name it carried still resolves to no schedule.
#[tokio::test]
async fn a_create_words_each_cron_refusal_class_with_its_own_sentence() {
    let emulator = Emulator::new();
    for (index, (case, expression, wording)) in refused_expressions().into_iter().enumerate() {
        let name = format!("create-{index}");
        let refused = create_schedule(&emulator, &name, expression).await;
        assert_refused(case, expression, wording, &refused);

        let described = describe_schedule(&emulator, &name).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: the refused create must store nothing, got {} {:?}",
            described.status, described.body
        );
    }
}

/// The rule is the schedule's cron expression, not one operation's: `UpdateSchedule`
/// words the same two classes the same way, and the refused update leaves the stored
/// expression as it was.
#[tokio::test]
async fn an_update_words_each_cron_refusal_class_the_same_way() {
    let stored = "cron(0 12 * * ? *)";
    let emulator = Emulator::new();
    assert_eq!(
        create_schedule(&emulator, "nightly", stored).await.status,
        200,
        "the schedule the updates are measured against must be created"
    );

    for (case, expression, wording) in refused_expressions() {
        let refused = update_schedule(&emulator, "nightly", expression).await;
        assert_refused(case, expression, wording, &refused);

        assert_eq!(
            describe_schedule(&emulator, "nightly")
                .await
                .text("CronExpression"),
            stored,
            "case {case:?}: the refused update must leave the stored expression"
        );
    }
}

/// The echoed part is the request's value verbatim, whatever it holds: the message
/// template is the fixed text plus that value, so neither trimming nor re-spacing nor
/// casing is applied to it.
///
/// The rows are unreadable expressions whose text differs from the canonical spelling in
/// a way the echo must carry through: extra inner spacing, mixed-case aliases, a very
/// long but still modelled (`CronExpression` is `len 1..512`) value, and a value
/// carrying characters no cron field uses.
#[tokio::test]
async fn the_echoed_expression_is_the_requests_value_verbatim() {
    let long_field = "0,".repeat(100) + "60";
    let cases = [
        ("extra inner spacing", "cron(60   12 * * ? *)".to_string()),
        ("a mixed-case alias", "cron(0 12 * Moo ? *)".to_string()),
        (
            "a long list ending out of range",
            format!("cron({long_field} 12 * * ? *)"),
        ),
        (
            "characters no cron field uses",
            "cron(@daily & then some ?)".to_string(),
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, expression)) in cases.iter().enumerate() {
        assert!(
            expression.len() <= 512,
            "case {case:?}: the case's expression must stay inside the modelled length, got {}",
            expression.len()
        );
        let name = format!("verbatim-{index}");
        let refused = create_schedule(&emulator, &name, expression).await;
        assert_refused(case, expression, Wording::EchoesTheExpression, &refused);
    }
}

/// The refusal is of the expression, not of the name: the same name with a readable
/// expression is accepted right after, and the schedule reads back on the expression it
/// was given.
#[tokio::test]
async fn the_name_of_a_refused_create_is_free_for_a_readable_expression() {
    // One unreadable expression and the readable one at the same field's published
    // bound, so the pair differs only in whether the field reads.
    let pairs = [
        ("minutes", "cron(60 12 * * ? *)", "cron(59 12 * * ? *)"),
        ("hours", "cron(0 24 * * ? *)", "cron(0 23 * * ? *)"),
        ("day-of-month", "cron(0 12 32 * ? *)", "cron(0 12 31 * ? *)"),
        ("month", "cron(0 12 * 13 ? *)", "cron(0 12 * 12 ? *)"),
        ("day-of-week", "cron(0 12 ? * 8 *)", "cron(0 12 ? * 7 *)"),
        ("year", "cron(0 12 * * ? 2200)", "cron(0 12 * * ? 2199)"),
    ];

    let emulator = Emulator::new();
    for (field, refused_expression, accepted_expression) in pairs {
        let name = format!("{field}-bound");
        let refused = create_schedule(&emulator, &name, refused_expression).await;
        assert_refused(
            field,
            refused_expression,
            Wording::EchoesTheExpression,
            &refused,
        );
        assert_eq!(
            describe_schedule(&emulator, &name).await.status,
            404,
            "case {field:?}: the refused create must leave the name unheld"
        );

        let created = create_schedule(&emulator, &name, accepted_expression).await;
        assert_eq!(
            created.status, 200,
            "case {field:?} ({accepted_expression}): the readable expression must be accepted, got {} {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.text("Name"),
            name,
            "case {field:?}: CreateSchedule must echo the name it stored, got {:?}",
            created.body
        );
        let described = describe_schedule(&emulator, &name).await;
        assert_eq!(
            described.text("CronExpression"),
            accepted_expression,
            "case {field:?}: expected the stored CronExpression back, got {:?}",
            described.body["CronExpression"]
        );
    }
}

/// A `CronExpression` whose fields all read is accepted whatever form it takes, so the
/// refusals above are of unreadable expressions rather than of anything unusual.
#[tokio::test]
async fn a_readable_expression_is_accepted_in_every_documented_form() {
    // Source: the guide's wildcard table — `*`, `-`, `,`, `/`, `?`, `L`, `W`, `#`.
    let accepted = [
        ("every minute", "cron(* * * * ? *)"),
        ("a step from a value", "cron(0/5 * * * ? *)"),
        ("a list of hours", "cron(0 0,6,12,18 * * ? *)"),
        ("named months", "cron(0 12 1 JAN,JUL ? *)"),
        ("the last day of the month", "cron(0 12 L * ? *)"),
        ("the nearest weekday", "cron(0 12 1W * ? *)"),
        ("the second Monday", "cron(0 12 ? * MON#2 *)"),
        ("a range of years", "cron(0 12 * * ? 1970-2199)"),
    ];

    let emulator = Emulator::new();
    for (index, (case, expression)) in accepted.iter().enumerate() {
        let name = format!("accepted-{index}");
        let created = create_schedule(&emulator, &name, expression).await;
        assert_eq!(
            created.status, 200,
            "case {case:?} ({expression}): expected 200, got {} {:?}",
            created.status, created.body
        );
        assert_eq!(
            describe_schedule(&emulator, &name)
                .await
                .text("CronExpression"),
            *expression,
            "case {case:?}: expected the stored CronExpression back"
        );
    }
}

/// The two classes are distinguishable by the message alone, which is what a client
/// matching on it needs: no expression is answered by both sentences, and the echoing
/// sentence never carries the other's text.
#[tokio::test]
async fn the_two_sentences_never_collapse_into_one() {
    let emulator = Emulator::new();
    let mut seen: Vec<(Wording, String)> = Vec::new();
    for (index, (case, expression, wording)) in refused_expressions().into_iter().enumerate() {
        let name = format!("distinct-{index}");
        let message = create_schedule(&emulator, &name, expression)
            .await
            .error_message();
        assert_ne!(
            message,
            expected_message(
                match wording {
                    Wording::ExpectedForm => Wording::EchoesTheExpression,
                    Wording::EchoesTheExpression => Wording::ExpectedForm,
                },
                expression
            ),
            "case {case:?} ({expression}): the two refusal classes must not share a sentence"
        );
        seen.push((wording, message));
    }

    let form_sentences: Vec<&String> = seen
        .iter()
        .filter(|(wording, _)| *wording == Wording::ExpectedForm)
        .map(|(_, message)| message)
        .collect();
    assert!(
        form_sentences.windows(2).all(|pair| pair[0] == pair[1]),
        "every expression that is not a cron expression must get the one same sentence, got {form_sentences:?}"
    );
    for (wording, message) in &seen {
        if *wording == Wording::EchoesTheExpression {
            assert!(
                !message.contains("Expected format"),
                "an echoing refusal must not report the expected form as well, got {message:?}"
            );
        }
    }
}
