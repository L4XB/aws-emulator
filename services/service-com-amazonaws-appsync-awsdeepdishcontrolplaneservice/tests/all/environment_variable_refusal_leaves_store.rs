// SPDX-License-Identifier: CC0-1.0

//! What the STORE behind `PutGraphqlApiEnvironmentVariables` holds across a REFUSED write,
//! end to end over HTTP.
//!
//! `crate::environment_variable_map_reports` asserts the report a malformed
//! environmental-variable map is refused with, and that such a refusal stores nothing on an
//! API that held no list yet. This suite asserts the same rules' remaining half over a store
//! that already HOLDS one: a refused write is not a PARTIAL write, so the list the API
//! already held keeps being served by `GetGraphqlApiEnvironmentVariables` afterwards,
//! character for character — neither the map-KEY refusal path nor the map-VALUE one is
//! trusted with the store.
//!
//! The rows differ along which shape of the map they break (the key alphabet, each key
//! length bound, the value length bound), how many entries the map holds, where the offending
//! entry sits among the well-formed ones, and how far past the bound it is; the list already
//! held sits ON the published value bounds, with one value of exactly the maximum length and
//! one empty.
//!
//! The constants, the report builders and the call helpers are the report suite's
//! (`crate::environment_variable_map_reports`), so both suites read the model's bounds and
//! AWS's wording from one place.

use crate::environment_variable_map_reports::{
    api, key_report, pairs, put, served, stored, value_report, BAD_REQUEST, BAD_REQUEST_STATUS,
    KEY_MAX_LEN, KEY_MIN_LEN, VALUE_MAX_LEN,
};
use crate::error_contract::router;

/// Which shape of the map a row breaks, and so which report it is refused with.
#[derive(Debug, Clone, Copy)]
enum Broke {
    Key,
    Value,
}

/// One row: what it exercises, the map the request carries in the order it is sent, and the
/// shape of the map it breaks.
type Row<'a> = (&'a str, Vec<(String, String)>, Broke);

/// RULE: a write whose map breaks the declared key or value shape is refused with that
/// shape's whole requirement set at the map member, and leaves the list the API already
/// holds untouched.
#[tokio::test]
async fn a_refused_write_keeps_serving_the_list_the_api_already_held() {
    let router = router();
    let api_id = api(&router).await;

    let at_maximum = "v".repeat(VALUE_MAX_LEN);
    let held = pairs(&[("WIDE_VALUE", at_maximum.as_str()), ("BLANK_VALUE", "")]);
    let accepted = put(&router, &api_id, &held).await;
    assert_eq!(
        accepted.status, 200,
        "case \"the list already held\": expected the write inside the bounds to be served, got \
         {accepted:?}"
    );
    let expected_store = served(&held);
    assert_eq!(
        accepted.body["environmentVariables"], expected_store,
        "case \"the list already held\": expected the write to answer the list it stored"
    );

    let one_past = "v".repeat(VALUE_MAX_LEN + 1);
    let far_past = "v".repeat(VALUE_MAX_LEN * 4);
    let key_one_past = "K".repeat(KEY_MAX_LEN + 1);
    let key_one_short = "K".repeat(KEY_MIN_LEN - 1);
    let rows: Vec<Row<'_>> = vec![
        (
            "a key beginning with a digit, written last among well-formed ones",
            pairs(&[
                ("GREETING_TEXT", "hello from the api"),
                ("Tier2", "standard"),
                ("9LIVES", "nine"),
            ]),
            Broke::Key,
        ),
        (
            "a key one character under the declared length minimum",
            pairs(&[(key_one_short.as_str(), "one-character")]),
            Broke::Key,
        ),
        (
            "a key one character past the declared length maximum",
            pairs(&[(key_one_past.as_str(), "over")]),
            Broke::Key,
        ),
        (
            "a key outside the declared alphabet",
            pairs(&[("STAGE-LABEL", "beta"), ("GOOD", "yes")]),
            Broke::Key,
        ),
        (
            "a single value one character past the declared maximum",
            pairs(&[("WIDE_VALUE", one_past.as_str())]),
            Broke::Value,
        ),
        (
            "a value far past the declared maximum",
            pairs(&[("WIDE_VALUE", far_past.as_str())]),
            Broke::Value,
        ),
        (
            "an oversized value written before a well-formed entry",
            pairs(&[("ZEBRA", one_past.as_str()), ("BLANK_VALUE", "")]),
            Broke::Value,
        ),
    ];

    for (case, submitted, broke) in &rows {
        let answer = put(&router, &api_id, submitted).await;
        assert_eq!(
            (answer.status, answer.error_type.as_str()),
            (BAD_REQUEST_STATUS, BAD_REQUEST),
            "case {case:?}: expected the modelled refusal, got status {} / {:?}",
            answer.status,
            answer.error_type
        );
        let expected = match broke {
            Broke::Key => key_report(submitted),
            Broke::Value => value_report(submitted),
        };
        assert_eq!(
            answer.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message
        );
        assert_eq!(
            stored(&router, &api_id).await,
            expected_store,
            "case {case:?}: expected the refused write to leave the stored list untouched"
        );
    }
}
