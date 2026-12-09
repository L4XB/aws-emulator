// SPDX-License-Identifier: CC0-1.0

//! Which CONSTRAINT a `DeleteTable` whose `TableName` is spelled as a table ARN is refused for,
//! driven end to end over the wire, and that neither refusal touches the table.
//!
//! RULE under test: a table-naming member takes either a bare name or the table's ARN and is held
//! to the bound its SHAPE declares first (`smithy_query(query="operation",
//! operation="DeleteTable")` gives `TableName` targeting `TableArn`, `@required`, `@length`
//! 1..=1024, no pattern), so a value past 1024 characters is refused for the member's own bound;
//! a value INSIDE it that is a well-formed table ARN is then read as one, and a refusal states
//! only the clause(s) the value actually breaks — for a resource name of the characters a table
//! name admits and past its 255-character ceiling, the ceiling of the table name inside the ARN
//! and nothing else. Reporting the whole ARN-format enumeration for such a value names
//! constraints the value satisfies, and a well-formed ARN whose table segment is merely too long
//! is not the same defect as a value that is no table ARN at all
//! (`tests/all/table_arn_resource_name_refusals.rs` holds that half of the rule).
//!
//! The rows differ along the LADDER on one member — one character past the member's own bound,
//! and exactly on it with the name inside past the form's ceiling — and along how far past each
//! bound the value sits. Both refusals are read for the state they leave behind: the table is
//! still `ACTIVE`, and the delete by its REAL ARN is then served.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, emulator, error_code, message, ok, ACTIVE_DEADLINE, POLL_INTERVAL, REGION,
};
use crate::table_items::create_active_table;

/// The account every ARN this emulator mints carries, and so the account a caller spelling a
/// table's ARN by hand addresses.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The table the ladder is climbed against, so no refusal below is about an empty region.
const TABLE: &str = "arn-segment-ladder";

/// The longest value the MEMBER admits: the `@length` maximum of the shape it targets
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TableArn")`).
///
/// Stated once for the whole test target: `table_arn_resource_name_refusals` reads the same
/// bound from here, so the two suites cannot disagree about the member's own ceiling.
pub(crate) const MEMBER_CEILING: usize = 1024;

/// The ceiling a table NAME takes, which is the ceiling the name inside a table's ARN is held to
/// (the `CreateTable$TableName` doc's own 3..=255 bounds).
const NAME_CEILING: usize = 255;

/// The prefix of a well-formed table ARN of this endpoint, which every padded value below is
/// built on.
fn prefix() -> String {
    format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/")
}

/// A table ARN of this endpoint whose whole value is `length` characters, padded with a character
/// the table-name form admits.
fn arn_of_length(length: usize) -> String {
    let prefix = prefix();
    format!(
        "{prefix}{}",
        "t".repeat(length.saturating_sub(prefix.chars().count()))
    )
}

/// The whole message a refusal of this member states: the envelope, the member path the request
/// validator names it by, the value as the request spelled it, and the one constraint it broke.
fn refusal_message(value: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at 'tableName' failed to satisfy \
         constraint: {requirement}"
    )
}

/// Send a `DeleteTable` that must be refused, and answer its code and message.
async fn refused(router: &MultiServiceRouter, case: &str, table_name: &str) -> (String, String) {
    let (status, body) = call(router, "DeleteTable", json!({"TableName": table_name})).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body}"
    );
    (error_code(&body), message(&body))
}

#[tokio::test]
async fn an_over_long_arn_table_segment_states_only_the_clause_it_breaks() {
    let router = emulator();
    let created = create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    let minted = created["Table"]["TableArn"]
        .as_str()
        .unwrap_or_else(|| panic!("the created table reports its ARN, got {created}"))
        .to_string();

    // (case, the submitted value, the one requirement its refusal must state). The ladder: past
    // the member's own modelled bound, where that bound answers; and ON the bound, and inside it,
    // where the name carried by an otherwise well-formed table ARN is what breaks a rule.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "one character past the member's own bound",
            arn_of_length(MEMBER_CEILING + 1),
            format!("Member must have length less than or equal to {MEMBER_CEILING}"),
        ),
        (
            "far past the member's own bound",
            arn_of_length(MEMBER_CEILING * 2),
            format!("Member must have length less than or equal to {MEMBER_CEILING}"),
        ),
        (
            "exactly on the member's bound, with the table segment past the name's ceiling",
            arn_of_length(MEMBER_CEILING),
            format!("Table name of ARN must have length less than or equal to {NAME_CEILING}"),
        ),
        (
            "inside the member's bound, one character past the name's ceiling",
            format!("{}{}", prefix(), "t".repeat(NAME_CEILING + 1)),
            format!("Table name of ARN must have length less than or equal to {NAME_CEILING}"),
        ),
    ];

    for (case, value, requirement) in &rows {
        let expected = refusal_message(value, requirement);
        let (code, stated) = refused(&router, case, value).await;
        assert_eq!(
            (code.as_str(), stated.as_str()),
            ("ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {code} with {stated:?}"
        );
    }

    // Neither refusal touched the table: it is still ACTIVE under its own name.
    let described = ok(&router, "DescribeTable", json!({"TableName": TABLE})).await;
    assert_eq!(
        described["Table"]["TableStatus"],
        json!("ACTIVE"),
        "a refused delete leaves the table ACTIVE, got {described}"
    );

    // And the delete by the table's REAL ARN is served, which is what makes the refusals above
    // about the values that were sent.
    let deleted = ok(&router, "DeleteTable", json!({"TableName": &minted})).await;
    assert_eq!(
        deleted["TableDescription"]["TableName"],
        json!(TABLE),
        "the delete by ARN reports the table it names, got {deleted}"
    );

    // Once the deletion the clock owes is due, the table is gone — polled for, never waited out.
    let deadline = std::time::Instant::now() + ACTIVE_DEADLINE;
    let gone = loop {
        let (status, body) = call(&router, "DescribeTable", json!({"TableName": TABLE})).await;
        if status == 400 && error_code(&body) == "ResourceNotFoundException" {
            break body;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the deleted table must stop resolving, last answer {status} with {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    let stated = message(&gone);
    assert_eq!(
        stated,
        format!("Requested resource not found: Table: {TABLE} not found"),
        "the gone table is reported missing by name, got {stated:?}"
    );
}

#[tokio::test]
async fn a_table_arn_on_the_name_ceiling_is_still_served() {
    let router = emulator();

    // The bound from the INSIDE: a table whose name is exactly as long as the form admits is
    // created, and the delete by its ARN of that length is served rather than refused — so the
    // ceiling above is a rule about the value and not about long ARNs.
    let longest = "t".repeat(NAME_CEILING);
    create_active_table(&router, &longest, &[("pk", "HASH", "S")]).await;
    let by_arn: Value = json!({"TableName": format!("{}{longest}", prefix())});
    let deleted = ok(&router, "DeleteTable", by_arn).await;
    assert_eq!(
        deleted["TableDescription"]["TableName"],
        json!(longest),
        "a resource name on the ceiling addresses its table, got {deleted}"
    );
}
