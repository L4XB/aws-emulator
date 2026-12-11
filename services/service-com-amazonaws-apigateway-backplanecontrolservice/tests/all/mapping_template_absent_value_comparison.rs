// SPDX-License-Identifier: CC0-1.0

//! What a deployed method's mapping template renders when its condition compares a value the
//! call does not carry, end to end over the wire.
//!
//! RULE: an integration response's `responseTemplates` are "a map of Velocity templates that
//! are applied on the request payload" (`Integration$requestTemplates` states the same of the
//! request direction), and that language compares two values that are THERE: a reference
//! naming no value is the `null` of its value model, and a relational operator with one on
//! either side performs no comparison at all. So `==` and `!=` over such a pair BOTH decide
//! false — the inequality is not the negation of the equality when neither was performed — and
//! a condition written over a member the document may not carry takes its ELSE branch. That is
//! what lets a template tell a member that is there from one that is not: the common form
//! `#if($input.path('$.X') != "")`, which a client maps a batch answer's rows through to tell
//! the ones carrying an id from the ones carrying only an error.
//!
//! The rows differ along what the rule generalises over: HOW the operand comes to name no
//! value (a member an element of a list does not carry, a member carried with no value, a
//! position past the end of a list, a member of a document bound by a `#set`), WHICH side of
//! the comparison it is written on, WHICH of the two operators compares it, and — against each
//! of those — the same reference on a document that DOES carry the member, which is compared as
//! it always was.
//!
//! The `MOCK` integration is what carries the rows, through the crate's one harness for a
//! template read over the wire ([`crate::mapping_template_map_views::assert_rows`]): its
//! rendered request template IS the document the response template reads, so one method states
//! both the answer a template maps and the template that maps it. The renderer is the same for
//! a template on either side of the integration, so the request direction is pinned by the
//! module's own unit rows rather than by a second deployment here.

use crate::mapping_template_map_views::{assert_rows, Row};

/// A batch answer whose one row was REFUSED: it carries the error members and no id at all,
/// which is the shape a partial-failure answer gives for an entry nothing ingested.
const REFUSED: &str = r#"{"statusCode":200,"FailedEntryCount":1,
                          "Entries":[{"ErrorCode":"Refused","ErrorMessage":"Detail is malformed."}]}"#;

/// The same answer for a row that WAS ingested: the id is there and the error members are not.
const ACCEPTED: &str = r#"{"statusCode":200,"FailedEntryCount":0,
                          "Entries":[{"EventId":"e-1"}]}"#;

/// A batch carrying one row of each, in the order the request's rows were written.
const MIXED: &str = r#"{"statusCode":200,"FailedEntryCount":1,
                        "Entries":[{"ErrorCode":"Refused"},{"EventId":"e-2"}]}"#;

/// A batch whose row carries the member with NO VALUE, which names as little as a member a
/// document does not carry at all.
const EMPTIED: &str = r#"{"statusCode":200,"FailedEntryCount":1,
                          "Entries":[{"EventId":null,"ErrorCode":"Refused"}]}"#;

/// The template the recorded form of this rule is written with: one member of the answer's
/// first row tested against the empty string.
const HAS_ID: &str =
    r#"{"hasId":#if($input.path('$.Entries[0].EventId') != "")true#{else}false#end}"#;

const ROWS: &[Row] = &[
    Row {
        case: "the member a refused row does not carry, which is compared by neither operator",
        path_part: "refused",
        answered: REFUSED,
        template: HAS_ID,
        query: "",
        status: 200,
        body: r#"{"hasId":false}"#,
    },
    Row {
        case: "the same template over a row that does carry the member",
        path_part: "accepted",
        answered: ACCEPTED,
        template: HAS_ID,
        query: "",
        status: 200,
        body: r#"{"hasId":true}"#,
    },
    Row {
        case: "both rows of one batch, each tested by the same comparison",
        path_part: "mixed",
        answered: MIXED,
        template: "{\"first\":#if($input.path('$.Entries[0].EventId') != \"\")true#{else}false#end,\
                   \"second\":#if($input.path('$.Entries[1].EventId') != \"\")true#{else}false#end}",
        query: "",
        status: 200,
        body: r#"{"first":false,"second":true}"#,
    },
    Row {
        case: "the EQUALITY spelling over that same absent member, which is not performed either",
        path_part: "equality",
        answered: REFUSED,
        template: r#"{"empty":#if($input.path('$.Entries[0].EventId') == "")true#{else}false#end}"#,
        query: "",
        status: 200,
        body: r#"{"empty":false}"#,
    },
    Row {
        case: "the equality spelling over a member that IS there, which is performed",
        path_part: "equated",
        answered: ACCEPTED,
        template: r#"{"minted":#if($input.path('$.Entries[0].EventId') == "e-1")true#{else}false#end}"#,
        query: "",
        status: 200,
        body: r#"{"minted":true}"#,
    },
    Row {
        case: "a member the document carries with no value",
        path_part: "emptied",
        answered: EMPTIED,
        template: HAS_ID,
        query: "",
        status: 200,
        body: r#"{"hasId":false}"#,
    },
    Row {
        case: "a position past the end of the list the document carries",
        path_part: "past-the-end",
        answered: REFUSED,
        template: r#"{"hasRow":#if($input.path('$.Entries[7]') != "")true#{else}false#end}"#,
        query: "",
        status: 200,
        body: r#"{"hasRow":false}"#,
    },
    Row {
        case: "the absent operand written on the LEFT of the comparison",
        path_part: "left",
        answered: REFUSED,
        template: r#"{"hasId":#if("" != $input.path('$.Entries[0].EventId'))true#{else}false#end}"#,
        query: "",
        status: 200,
        body: r#"{"hasId":false}"#,
    },
    Row {
        case: "the member read off a document bound by a #set, which names no value either",
        path_part: "bound",
        answered: REFUSED,
        template: "#set($root = $input.path('$'))\
                   {\"hasId\":#if($root.Entries[0].EventId != \"\")true#{else}false#end,\
                   \"code\":\"$root.Entries[0].ErrorCode\"}",
        query: "",
        status: 200,
        body: r#"{"hasId":false,"code":"Refused"}"#,
    },
    Row {
        case: "the member the refused row DOES carry, compared against the value it holds",
        path_part: "code",
        answered: REFUSED,
        template: r#"{"refused":#if($input.path('$.Entries[0].ErrorCode') != "")true#{else}false#end}"#,
        query: "",
        status: 200,
        body: r#"{"refused":true}"#,
    },
];

/// RULE: see the module docs — a comparison whose operand names no value of the call decides
/// false whichever of the two operators is written, and one over a value the call carries is
/// compared as it always was.
#[tokio::test]
async fn a_comparison_over_a_value_the_answer_does_not_carry_takes_the_else_branch() {
    assert_rows("mapping-template-absent-value-comparison", ROWS).await;
}
