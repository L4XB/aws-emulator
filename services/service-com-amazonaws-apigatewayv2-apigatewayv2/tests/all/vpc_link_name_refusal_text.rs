// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for two facts about a VPC link `Name` that the sibling
//! [`super::vpc_link_name_refusal_wording`] does not read: what a STORED name keeps, and
//! what the collection reader reports after a refusal.
//!
//! Every test drives the real `restJson1` request path — `MultiServiceRouter::dispatch` over a
//! signed `http::Request` — so what is asserted is the wire behaviour a client sees, not a
//! handler called directly.
//!
//! The rules these cases assert:
//!
//! * **A name is stored character for character, whatever it encodes to and however long it
//!   is**: `Name` targets `StringWithLengthBetween1And128`, documented as "A string with a
//!   length between [1-128]" and carrying no `@length` trait, so the window is documentation
//!   and a name at it, and one past it, are both stored and reported back — characters, not
//!   bytes, being what the sentence talks about at all.
//! * **A refused write is invisible to `GetVpcLinks`**: the collection reader computes its
//!   answer from the links the account holds, so after a refusal it reports exactly what it
//!   reported before it, link for link and member for member, while an accepted create adds
//!   exactly the one link it minted.
//!
//! The rows vary what the rules generalise over: the script and the bytes-per-character of the
//! name (ASCII, two-byte, three-byte and four-byte characters), its length at and one past the
//! documented maximum, and which writer carries it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    MAX_VPC_LINK_NAME_LEN, VPC_LINK_NAME_NULL_OR_EMPTY_MESSAGE,
};

use crate::api_lifecycle::{as_str, call, emulator};
use crate::vpc_link_name_refusal_wording::assert_bad_request;

/// The VPC-links collection URI (`CreateVpcLink`'s and `GetVpcLinks`' modelled
/// `/v2/vpclinks`); one link hangs off it as `{VPC_LINKS}/{id}`, the URI `GetVpcLink` and
/// `UpdateVpcLink` share.
const VPC_LINKS: &str = "/v2/vpclinks";

/// The members of a listed link the CLOCK does not move, so two listings can be compared
/// member for member without racing the provisioning a create started. `VpcLinkStatus` and
/// `VpcLinkStatusMessage` are left out for exactly that reason; the sibling
/// `vpc_link_status_messages` suite owns them.
const STABLE_MEMBERS: [&str; 7] = [
    "vpcLinkId",
    "name",
    "subnetIds",
    "securityGroupIds",
    "tags",
    "createdDate",
    "vpcLinkVersion",
];

/// One name to send, built from a character and a length so a row says which script it is in
/// and how many BYTES that length encodes to.
struct Name {
    case: &'static str,
    character: char,
    characters: usize,
}

impl Name {
    /// The name itself.
    fn value(&self) -> String {
        std::iter::repeat_n(self.character, self.characters).collect()
    }

    /// How many bytes it encodes to, for a report that says why the row is interesting.
    fn bytes(&self) -> usize {
        self.value().len()
    }
}

/// The rows: each script at the documented maximum and one character past it. The characters
/// differ in how many bytes they encode to — one, two, three and four — so a window read off
/// the byte count would accept and refuse different rows than one read off the character
/// count.
fn names() -> Vec<Name> {
    let mut rows = Vec::new();
    for (case, character) in [
        ("an ASCII name", 'n'),
        ("a two-byte name", 'ü'),
        ("a three-byte name", '決'),
        ("a four-byte name", '🎉'),
    ] {
        rows.push(Name {
            case,
            character,
            characters: MAX_VPC_LINK_NAME_LEN,
        });
        rows.push(Name {
            case,
            character,
            characters: MAX_VPC_LINK_NAME_LEN + 1,
        });
    }
    rows
}

/// The links the account holds, as `GetVpcLinks` reports them, each cut down to the members
/// the clock does not move and ordered by id so two listings compare directly.
async fn listing(emulator: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let (status, body) = call(emulator, "GET", VPC_LINKS, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetVpcLinks, got {status} {body}"
    );
    let mut links: Vec<Value> = body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            let mut stable = serde_json::Map::new();
            for member in STABLE_MEMBERS {
                if let Some(value) = item.get(member) {
                    stable.insert(member.to_string(), value.clone());
                }
            }
            Value::Object(stable)
        })
        .collect();
    links.sort_by_key(|link| as_str(link, "vpcLinkId"));
    links
}

/// RULE: a name is STORED character for character at whatever length it carries — the window
/// the shape documents is no constraint — so each script's name is reported back as it was
/// sent, at the documented maximum and past it alike.
#[tokio::test]
async fn a_stored_name_is_the_one_sent_whatever_it_encodes_to() {
    let emulator = emulator();

    for row in names() {
        let name = row.value();
        let case = format!(
            "{} of {} character(s) in {} byte(s)",
            row.case,
            row.characters,
            row.bytes()
        );
        let create = json!({ "name": name, "subnetIds": ["subnet-0a1b2c3d"] });
        let (status, body) = call(&emulator, "POST", VPC_LINKS, Some(create)).await;

        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateVpcLink, got {status} {body}"
        );
        let vpc_link_id = as_str(&body, "vpcLinkId");
        let uri = format!("{VPC_LINKS}/{vpc_link_id}");

        // The accepted name is STORED, not echoed: the single-link reader answers it back.
        let (status, fetched) = call(&emulator, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetVpcLink, got {status} {fetched}"
        );
        assert_eq!(
            as_str(&fetched, "name"),
            name,
            "case {case:?}: expected the stored Name to be the one sent, got {fetched}"
        );

        // The patch that renames a link reads the member off the same shape, so the same
        // name is stored there and so is one a character longer.
        let (status, patched) = call(&emulator, "PATCH", &uri, Some(json!({ "name": name }))).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateVpcLink, got {status} {patched}"
        );
        let past_the_window: String =
            std::iter::repeat_n(row.character, row.characters + 1).collect();
        let (status, renamed) = call(
            &emulator,
            "PATCH",
            &uri,
            Some(json!({ "name": past_the_window })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case \"UpdateVpcLink one character past the maximum, {case}\": expected 200, got \
             {status} {renamed}"
        );
        assert_eq!(
            as_str(&renamed, "name"),
            past_the_window,
            "case \"UpdateVpcLink one character past the maximum, {case}\": expected the Name \
             the request carried, got {renamed}"
        );
    }
}

/// RULE: `GetVpcLinks` answers from the links the account holds, so a refused write leaves its
/// answer exactly as it was and an accepted create adds exactly the link it minted.
#[tokio::test]
async fn a_refused_write_is_invisible_to_the_collection_reader() {
    let emulator = emulator();

    // One link already exists, so an unchanged listing is a listing of something rather than
    // of nothing.
    let (status, created) = call(
        &emulator,
        "POST",
        VPC_LINKS,
        Some(json!({
            "name": "the-one-link",
            "subnetIds": ["subnet-0a1b2c3d", "subnet-00112233445566778"],
            "securityGroupIds": ["sg-0123456789abcdef0"],
            "tags": { "owner": "api-team" }
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from CreateVpcLink, got {status} {created}"
    );
    let uri = format!("{VPC_LINKS}/{}", as_str(&created, "vpcLinkId"));

    // The rows differ in which writer is refused and in whether the request addresses a link
    // the account holds; the refusal class is the one a VPC link name has, a name carrying
    // nothing.
    let refusals: [(&str, &str, &str, Value, &str); 2] = [
        (
            "a create whose name carries nothing",
            "POST",
            VPC_LINKS,
            json!({ "name": "", "subnetIds": ["subnet-0a1b2c3d"] }),
            VPC_LINK_NAME_NULL_OR_EMPTY_MESSAGE,
        ),
        (
            "a patch whose name carries nothing",
            "PATCH",
            &uri,
            json!({ "name": "" }),
            VPC_LINK_NAME_NULL_OR_EMPTY_MESSAGE,
        ),
    ];

    for (case, method, target, request, expected) in refusals {
        let before = listing(&emulator, case).await;
        let (status, body) = call(&emulator, method, target, Some(request)).await;
        assert_bad_request(case, status, &body, expected);
        let after = listing(&emulator, case).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused write to leave the collection as it was, got \
             {after:#?} against {before:#?}"
        );
    }

    // ... and an accepted create adds exactly the one link it minted, which the reader
    // reports with the members the create answered.
    let before = listing(&emulator, "an accepted create").await;
    let (status, minted) = call(
        &emulator,
        "POST",
        VPC_LINKS,
        Some(json!({ "name": "accepted", "subnetIds": ["subnet-0a1b2c3d"] })),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from CreateVpcLink, got {status} {minted}"
    );
    let after = listing(&emulator, "an accepted create").await;
    assert_eq!(
        after.len(),
        before.len() + 1,
        "case \"an accepted create\": expected one link more, got {after:#?} against {before:#?}"
    );
    let minted_id = as_str(&minted, "vpcLinkId");
    let listed = after
        .iter()
        .find(|link| as_str(link, "vpcLinkId") == minted_id)
        .unwrap_or_else(|| panic!("expected the minted link {minted_id:?} in {after:#?}"));
    for member in STABLE_MEMBERS {
        assert!(
            listed.get(member).is_some(),
            "case \"an accepted create\": expected the listing to carry the {member} of the \
             link it reports, got {listed:#?}"
        );
        assert_eq!(
            listed.get(member),
            minted.get(member),
            "case \"an accepted create\": expected the listing to report the {member} the \
             create answered, got {listed:#?}"
        );
    }
}
