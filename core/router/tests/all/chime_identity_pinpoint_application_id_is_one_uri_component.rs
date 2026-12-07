// SPDX-License-Identifier: CC0-1.0

//! The Amazon PINPOINT APPLICATION ID a register's `ResourceArn` carries reaches Pinpoint's
//! application reader as ONE URI component.
//!
//! RULE: caller text this service puts in a URI travels as the single component it occupies —
//! escaped, so no character of the value can end that component — and the answer it gets back
//! is therefore an answer about the value the request named. The `ResourceArn` of a register
//! admits any characters after the first in its resource field (`ChimeArn`, pattern
//! `^arn:[a-z0-9-\.]{1,63}:…:[^/].{0,1023}$`,
//! `smithy_query(query="operation",operation="RegisterAppInstanceUserEndpoint")`), so the
//! application id it carries can carry `/`, `?`, `#`, `%`, a space or a byte outside ASCII;
//! each of those is part of the ID, not of the request's shape. The consequence this suite
//! pins: a register whose `ResourceArn` names an application id Pinpoint holds no application
//! under is refused the modelled `ForbiddenException` (HTTP 403, `Code` `Forbidden`, the fixed
//! sentence) and registers nothing, EVEN WHEN some prefix of that id — or some decoding of it
//! — is an application Pinpoint does hold, and a register naming an application Pinpoint holds
//! is served 201 with an `ACTIVE` endpoint.
//!
//! The rows differ along the character the id carries that would otherwise end the path
//! component: the query separator, a further path separator, a leading separator, the fragment
//! separator, a space, a control byte, a percent escape that spells a held id, and a non-ASCII
//! character — each driven over an id Pinpoint HOLDS (where an unescaped hop would ask about
//! the held prefix and serve the register) and over an id of the minted form it never created
//! (where an unescaped hop would ask about no route at all, or about nothing, and serve the
//! register).
//!
//! The applications are Pinpoint's own: every held id below is one Pinpoint's `CreateApp`
//! minted on the SAME engine that serves Chime SDK Identity, and every refusal is grounded in
//! what Pinpoint answered through `GetApp` (`GET /v1/apps/{ApplicationId}`,
//! `NotFoundException` at 404). The `ResourceArn`-resolution rule itself, and the inputs that
//! address no application at all, are pinned by
//! `chime_identity_endpoint_resolves_its_pinpoint_application`; this suite reuses that suite's
//! harness.

use service_com_amazonaws_chimesdkidentity_chimeidentityservice::state::UNAUTHORIZED_ACTION_MESSAGE;

use crate::chime_identity_endpoint_resolves_its_pinpoint_application::{
    app_instance_user, create_application, endpoint_state, pinpoint_arn, register,
    registered_endpoint_ids, router, ENDPOINT_TYPES,
};

/// How one case bends an application id: the suffix (or wrapper) that carries the character
/// which would end the path component if the id travelled unescaped.
struct Bend {
    /// What the case is about, for the assertion message.
    case: &'static str,
    /// The id the `ResourceArn` names, built from the id Pinpoint holds (or from one of the
    /// minted form it never created).
    bend: fn(&str) -> String,
}

/// Every way a value can end the path component it is meant to occupy, as a bend of the id.
///
/// The percent-escape row is the sharpest: it spells the base id itself, so an id that travels
/// unescaped is DECODED back into an id Pinpoint may well hold, while the id the ARN names is
/// the escape text.
const BENDS: &[Bend] = &[
    Bend {
        case: "a query separator after the id",
        bend: |base| format!("{base}?x"),
    },
    Bend {
        case: "a further path separator after the id",
        bend: |base| format!("{base}/x"),
    },
    Bend {
        case: "a path separator before the id",
        bend: |base| format!("/{base}"),
    },
    Bend {
        case: "a fragment separator after the id",
        bend: |base| format!("{base}#f"),
    },
    Bend {
        case: "a space inside the id",
        bend: |base| format!("{base} y"),
    },
    Bend {
        case: "a tab inside the id",
        bend: |base| format!("{base}\tz"),
    },
    Bend {
        case: "a percent escape that spells the id",
        bend: percent_escaped_tail,
    },
    Bend {
        case: "a character outside ASCII after the id",
        bend: |base| format!("{base}\u{e9}"),
    },
    Bend {
        case: "a query that names the id again",
        bend: |base| format!("{base}?ApplicationId={base}"),
    },
];

/// `base` with its LAST character written as the percent escape of that character: a different
/// id, which percent-DECODES back to `base`.
fn percent_escaped_tail(base: &str) -> String {
    let split = base.len().saturating_sub(1);
    let (head, tail) = base.split_at(split);
    match tail.as_bytes().first() {
        Some(byte) => format!("{head}%{byte:02X}"),
        None => format!("{head}%41"),
    }
}

/// An application id of the 32-hexadecimal-character form Pinpoint mints, from `seed`, for an
/// application nothing ever created.
fn never_minted(seed: u128) -> String {
    format!("{seed:032x}")
}

/// RULE: a register is refused unless Pinpoint answers it holds an application under the id the
/// `ResourceArn` NAMES, whatever characters that id carries — a prefix of it, or a decoding of
/// it, being an application Pinpoint holds changes nothing, and nothing is registered.
#[tokio::test]
async fn a_bent_application_id_is_asked_about_as_itself() {
    let router = router();
    let user = app_instance_user(&router, "component-owner").await;
    let held = create_application(&router, "component-held").await;
    let absent = never_minted(0x9ec7);

    // The control: the id Pinpoint holds, exactly as it minted it, is served and ACTIVE — so a
    // refusal below is about the bend and not about the harness.
    let served = register(
        &router,
        &user,
        "component-control",
        ENDPOINT_TYPES[0],
        &pinpoint_arn(&held),
    )
    .await;
    assert_eq!(
        served.status, 201,
        "case \"the held application id itself\": expected the register to be served 201, got \
         {} {:?}",
        served.status, served.body
    );
    let served_id = served.string("EndpointId").to_string();
    let state = endpoint_state(&router, &user, &served_id).await;
    assert_eq!(
        (state.0.as_str(), state.1.as_deref()),
        ("ACTIVE", None),
        "case \"the held application id itself\": an endpoint whose application resolves is \
         ACTIVE with no reason, got {state:?}"
    );

    // Each bend over each base: the id Pinpoint holds, and one of the minted form it never
    // created. Neither names an application Pinpoint holds once bent, so both are refused.
    let bases: [(&str, &str); 2] = [
        ("an application Pinpoint holds", held.as_str()),
        (
            "an application of the minted form that was never created",
            absent.as_str(),
        ),
    ];
    for (base_row, (base_case, base)) in bases.iter().enumerate() {
        for (bend_row, bend) in BENDS.iter().enumerate() {
            let application_id = (bend.bend)(base);
            assert_ne!(
                application_id.as_str(), *base,
                "case {:?}: the bend must name a different application id than {base:?}",
                bend.case
            );
            let case = format!("{} / {base_case}", bend.case);
            // `ClientRequestToken` is `^[-_a-zA-Z0-9]*$`, so the row indexes name the token.
            let token = format!("component-{base_row}-{bend_row}");
            let answer = register(
                &router,
                &user,
                &token,
                ENDPOINT_TYPES[bend_row % ENDPOINT_TYPES.len()],
                &pinpoint_arn(&application_id),
            )
            .await;
            assert_eq!(
                (answer.status, answer.error_code().as_str(), answer.string("Code")),
                (403, "ForbiddenException", "Forbidden"),
                "case {case:?}: expected the modelled 403 refusal for the id {application_id:?}, \
                 got {} {:?}",
                answer.status,
                answer.body
            );
            assert_eq!(
                answer.message(),
                UNAUTHORIZED_ACTION_MESSAGE,
                "case {case:?}: expected the fixed refusal sentence, got {:?}",
                answer.body
            );
        }
    }

    // Nothing a bent id addressed was registered: the user holds exactly the one endpoint the
    // control minted.
    let listed = registered_endpoint_ids(&router, &user).await;
    assert_eq!(
        listed,
        vec![served_id.clone()],
        "expected the refused registers to leave the user holding only {served_id:?}, got \
         {listed:?}"
    );
}

/// RULE, from the other side: two application ids that differ only by an escape are two
/// DIFFERENT ids, so the one Pinpoint holds is served and the other is refused — the register's
/// answer follows the id the `ResourceArn` names and not the bytes a reader might decode it to.
#[tokio::test]
async fn ids_that_differ_only_by_an_escape_are_two_applications() {
    let router = router();
    let user = app_instance_user(&router, "escape-owner").await;

    // Two applications Pinpoint minted, so each row below is driven against a store that holds
    // an application under the base id and none under its escaped spelling.
    for (row, label) in ["escape-first", "escape-second"].into_iter().enumerate() {
        let held = create_application(&router, label).await;
        let escaped = percent_escaped_tail(&held);

        let served = register(
            &router,
            &user,
            &format!("escape-held-{row}"),
            ENDPOINT_TYPES[row % ENDPOINT_TYPES.len()],
            &pinpoint_arn(&held),
        )
        .await;
        assert_eq!(
            served.status, 201,
            "case \"{label}: the id Pinpoint minted\": expected the register to be served 201, \
             got {} {:?}",
            served.status, served.body
        );

        let refused = register(
            &router,
            &user,
            &format!("escape-written-{row}"),
            ENDPOINT_TYPES[row % ENDPOINT_TYPES.len()],
            &pinpoint_arn(&escaped),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (403, "ForbiddenException"),
            "case \"{label}: the escaped spelling {escaped:?}\": expected the modelled 403 \
             refusal, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.message(),
            UNAUTHORIZED_ACTION_MESSAGE,
            "case \"{label}: the escaped spelling {escaped:?}\": expected the fixed refusal \
             sentence, got {:?}",
            refused.body
        );
    }
}
