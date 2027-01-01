// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ID an app instance identity's ARN carries: which values an
//! identity-typed member can be READ as an identity's ARN from, and what a value outside that
//! grammar is refused with.
//!
//! RULE under test: an `AppInstanceUser` is created under an id its caller supplies, and that
//! id is constrained where it is taken (`smithy_query(query="shape",shape="UserId",
//! model_path="services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/smithy-model/com-amazonaws-chimesdkidentity-chimeidentityservice.json")`:
//! length 1..64, pattern `^[A-Za-z0-9]([A-Za-z0-9\:\-\_\.\@]{0,62}[A-Za-z0-9])?$`). So the id
//! is part of what makes a value read as an identity's ARN at all: a value of the identity FORM
//! whose id is outside that grammar names no identity the family could ever hold, and is
//! refused as a value an identity-typed member cannot be read from — AWS's fixed sentence "An
//! invalid ARN was supplied for the input parameter." — beside the modelled
//! `BadRequestException` (400) at every such member, a write that ACTS on the identity the
//! member names and a read SCOPED to that identity alike: an ARN-typed member is read for the
//! KIND it addresses before anything about a resource is decided, so a value it cannot be read
//! from is a defect in the REQUEST.
//!
//! A value INSIDE the grammar DOES name an identity, so it is weighed against what the family
//! holds instead: an identity nothing registered is refused "An invalid app instance user ARN
//! was supplied for the input parameter." — a different refusal from an ARN the service cannot
//! read.
//!
//! Every case drives real HTTP through the production router, restJson1 both ways.

use crate::channel_membership::{Emulator, APP_INSTANCE, CREATOR, INSUFFICIENT_ACCESS};
use crate::channel_messaging::encode;

/// The `Message` a value an identity-typed member cannot be read from is refused with. Stated
/// here rather than read from the implementation: the sentence is what the service owes its
/// callers.
const INVALID_ARN: &str = "An invalid ARN was supplied for the input parameter.";
/// The `Message` an ARN that DOES name an identity, but one the family holds no registration
/// of, is refused with.
const INVALID_APP_INSTANCE_USER_ARN: &str =
    "An invalid app instance user ARN was supplied for the input parameter.";

/// The longest id an identity can be created under, and the length one past it — the published
/// bound of `UserId` and the first value outside it.
const MAX_IDENTITY_ID: usize = 64;

/// `CreateChannelBan`: a write that ACTS on the identity its `MemberArn` names.
async fn ban(emulator: &Emulator, channel: &str, member: &str) -> (u16, String, String) {
    let reply = emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{}/bans", encode(channel)),
            Some(&::serde_json::json!({ "MemberArn": member })),
        )
        .await;
    (
        reply.status,
        reply.error_code().to_string(),
        reply.error_message().to_string(),
    )
}

/// `DescribeChannelMembershipForAppInstanceUser`: a read SCOPED to the identity its
/// `AppInstanceUserArn` names.
async fn describe(emulator: &Emulator, channel: &str, user: &str) -> (u16, String, String) {
    let reply = emulator
        .call(
            CREATOR,
            "GET",
            &format!(
                "/channels/{}?scope=app-instance-user-membership&app-instance-user-arn={}",
                encode(channel),
                encode(user)
            ),
            None,
        )
        .await;
    (
        reply.status,
        reply.error_code().to_string(),
        reply.error_message().to_string(),
    )
}

#[tokio::test]
async fn an_identity_arn_is_read_only_where_its_id_is_one_an_identity_can_carry() {
    // (case, the id the ARN carries, whether the value reads as an identity's ARN)
    let rows: [(&str, String, bool); 10] = [
        ("one character, the published minimum", "a".to_string(), true),
        (
            "the published maximum length",
            "u".repeat(MAX_IDENTITY_ID),
            true,
        ),
        (
            "one character past the published maximum",
            "u".repeat(MAX_IDENTITY_ID + 1),
            false,
        ),
        (
            "far past the published maximum",
            "u".repeat(MAX_IDENTITY_ID * 8),
            false,
        ),
        (
            "every piece of the identifier punctuation, between alphanumerics",
            "a:b-c_d.e@f0".to_string(),
            true,
        ),
        ("punctuation at the front", "-alice".to_string(), false),
        ("punctuation at the end", "alice-".to_string(), false),
        ("a leading slash", "/alice".to_string(), false),
        ("a space inside", "ali ce".to_string(), false),
        ("a character outside ASCII", "alicé".to_string(), false),
    ];

    let emulator = Emulator::new();
    for (index, (case, id, reads_as_identity)) in rows.iter().enumerate() {
        let channel = emulator
            .channel(case, &format!("identity-id-{index}"), "UNRESTRICTED", "PUBLIC")
            .await;
        let value = format!("{APP_INSTANCE}/user/{id}");

        let acting = ban(&emulator, &channel, &value).await;
        let scoped = describe(&emulator, &channel, &value).await;
        if *reads_as_identity {
            // The value names an identity, so what refuses it is what the family HOLDS: no
            // registration for this one, and so no membership of the channel either.
            assert_eq!(
                acting,
                (
                    403,
                    "ForbiddenException".to_string(),
                    INVALID_APP_INSTANCE_USER_ARN.to_string()
                ),
                "case {case:?}: an id inside the grammar must be refused as an unregistered \
                 identity, got {acting:?}"
            );
            assert_eq!(
                scoped,
                (
                    403,
                    "ForbiddenException".to_string(),
                    INSUFFICIENT_ACCESS.to_string()
                ),
                "case {case:?}: an id inside the grammar must be refused as an identity with no \
                 membership, got {scoped:?}"
            );
            continue;
        }
        assert_eq!(
            acting,
            (
                400,
                "BadRequestException".to_string(),
                INVALID_ARN.to_string()
            ),
            "case {case:?}: an id outside the grammar must be refused on the input of the write \
             that acts on it, got {acting:?}"
        );
        assert_eq!(
            scoped,
            (
                400,
                "BadRequestException".to_string(),
                INVALID_ARN.to_string()
            ),
            "case {case:?}: an id outside the grammar must be refused on the input of the read \
             scoped to it, got {scoped:?}"
        );
    }
}

#[tokio::test]
async fn an_identity_the_family_registered_under_a_bounded_id_is_served() {
    // The ids a registered identity is created under, at both published bounds of `UserId` and
    // across its punctuation: each is registered the way Chime SDK Identity registers one, and
    // the channel then takes it as a member, so the grammar admits exactly the ids an identity
    // can exist under.
    let ids = [
        "a".to_string(),
        "u".repeat(MAX_IDENTITY_ID),
        "a:b-c_d.e@f0".to_string(),
    ];

    let emulator = Emulator::new();
    let channel = emulator
        .channel("registered ids", "identity-id-served", "UNRESTRICTED", "PUBLIC")
        .await;
    for (index, id) in ids.iter().enumerate() {
        let member = format!("{APP_INSTANCE}/user/{id}");
        emulator.publish_identity(&member);

        let added = emulator
            .add_member(CREATOR, &channel, &member, "DEFAULT")
            .await;
        assert_eq!(
            added.status, 201,
            "case {index}: an identity registered under {id:?} must be addable, got {} {:?}",
            added.status, added.body
        );
        let read = describe(&emulator, &channel, &member).await;
        assert_eq!(
            read.0, 200,
            "case {index}: the membership of {id:?} must read back, got {read:?}"
        );
    }
}
