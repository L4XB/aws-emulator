// SPDX-License-Identifier: CC0-1.0

//! Unit-level pins under the Voice Connector slice: the wire form every date-time member of
//! this model is carried in, the minted-id rule, and the pagination-token codec.
//!
//! These sit beside the end-to-end suite in `voice_connector_lifecycle.rs` and pin the
//! three rules that suite can only observe indirectly, so a regression names the rule it
//! broke rather than one HTTP body that changed.

use aws_smithy_schema::serde::SerializableStruct;
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::protocol::ServerProtocol;
use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::Value;
use service_com_amazonaws_chimesdkvoice_chimesdktelephonyservice::ops::types::{
    GetPhoneNumberOutput, GetVoiceConnectorGroupOutput, GetVoiceConnectorOutput,
    GetVoiceProfileOutput, PhoneNumber, PhoneNumberAssociation, VoiceConnector,
    VoiceConnectorGroup, VoiceProfile,
};
use service_com_amazonaws_chimesdkvoice_chimesdktelephonyservice::state::{
    decode_page_token, encode_page_token, ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState,
};
use service_common::date_time_json::DateTimeRestJson;

/// One shape, serialized by the codec this service serves, as JSON.
fn codec_body(case: &str, value: &dyn SerializableStruct, schema: &Schema) -> Value {
    // The protocol `src/service.rs` hands the modelled sequence through
    // `Service::override_protocol`.
    let protocol = DateTimeRestJson::new();
    let answered = protocol
        .serialize_output(value, schema, "ProbeScratch", 200)
        .unwrap_or_else(|error| panic!("case {case:?}: the codec must serialize it ({error})"));
    let bytes = answered
        .body()
        .bytes()
        .expect("the codec answers an in-memory body")
        .to_vec();
    serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the codec must answer JSON ({error}): {:?}",
            String::from_utf8_lossy(&bytes)
        )
    })
}

/// The JSON value a pointer names, or `Value::Null`.
fn at(body: &Value, pointer: &str) -> Value {
    body.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// RULE: a timestamp member whose model declares `@timestampFormat("date-time")` is carried
/// on the JSON wire as an RFC 3339 / ISO-8601 date-time STRING, never as the epoch-seconds
/// number `restJson1` defaults to.
///
/// In this model that is EVERY timestamp member: all of them target `Iso8601Timestamp`,
/// which carries the trait (`smithy_query(query="shape", shape="Iso8601Timestamp")`). The
/// rows differ along what the rule generalises over — the shape that owns the member, the
/// member itself, whether it sits at the top of the answer or inside a nested list element,
/// and whether the instant falls on the second — and come from
/// `smithy_query(query="shape", shape="VoiceConnector,PhoneNumber,PhoneNumberAssociation,
/// VoiceProfile,VoiceConnectorGroup")`.
#[test]
fn every_date_time_member_is_carried_as_an_iso8601_string() {
    let on_second = DateTime::from_secs(1_730_419_200);
    let off_second = DateTime::from_secs_f64(1_730_419_200.25);

    let connector = GetVoiceConnectorOutput {
        voice_connector: Some(VoiceConnector {
            voice_connector_id: Some("abcdefghijklmnopqrstu".to_string()),
            created_timestamp: Some(on_second),
            updated_timestamp: Some(off_second),
            ..VoiceConnector::default()
        }),
    };
    let phone_number = GetPhoneNumberOutput {
        phone_number: Some(PhoneNumber {
            phone_number_id: Some("+12065550100".to_string()),
            created_timestamp: Some(off_second),
            updated_timestamp: Some(on_second),
            deletion_timestamp: Some(off_second),
            associations: Some(vec![PhoneNumberAssociation {
                value: Some("abcdefghijklmnopqrstu".to_string()),
                name: Some("VoiceConnectorId".to_string()),
                associated_timestamp: Some(on_second),
            }]),
            ..PhoneNumber::default()
        }),
    };
    let profile = GetVoiceProfileOutput {
        voice_profile: Some(VoiceProfile {
            voice_profile_id: Some("voice-profile-1".to_string()),
            created_timestamp: Some(on_second),
            updated_timestamp: Some(off_second),
            expiration_timestamp: Some(on_second),
            ..VoiceProfile::default()
        }),
    };
    let group = GetVoiceConnectorGroupOutput {
        voice_connector_group: Some(VoiceConnectorGroup {
            voice_connector_group_id: Some("voice-connector-group-1".to_string()),
            created_timestamp: Some(off_second),
            updated_timestamp: Some(on_second),
            ..VoiceConnectorGroup::default()
        }),
    };

    let rows: [(&str, &dyn SerializableStruct, &Schema, &[&str]); 4] = [
        (
            "GetVoiceConnector/VoiceConnector",
            &connector,
            &GetVoiceConnectorOutput::SCHEMA,
            &[
                "/VoiceConnector/CreatedTimestamp",
                "/VoiceConnector/UpdatedTimestamp",
            ],
        ),
        (
            "GetPhoneNumber/PhoneNumber",
            &phone_number,
            &GetPhoneNumberOutput::SCHEMA,
            &[
                "/PhoneNumber/CreatedTimestamp",
                "/PhoneNumber/UpdatedTimestamp",
                "/PhoneNumber/DeletionTimestamp",
                "/PhoneNumber/Associations/0/AssociatedTimestamp",
            ],
        ),
        (
            "GetVoiceProfile/VoiceProfile",
            &profile,
            &GetVoiceProfileOutput::SCHEMA,
            &[
                "/VoiceProfile/CreatedTimestamp",
                "/VoiceProfile/UpdatedTimestamp",
                "/VoiceProfile/ExpirationTimestamp",
            ],
        ),
        (
            "GetVoiceConnectorGroup/VoiceConnectorGroup",
            &group,
            &GetVoiceConnectorGroupOutput::SCHEMA,
            &[
                "/VoiceConnectorGroup/CreatedTimestamp",
                "/VoiceConnectorGroup/UpdatedTimestamp",
            ],
        ),
    ];

    for (case, value, schema, pointers) in rows {
        let body = codec_body(case, value, schema);
        for pointer in pointers {
            let carried = at(&body, pointer);
            let text = carried.as_str().unwrap_or_else(|| {
                panic!("case {case:?}: {pointer} must be a date-time string, got {carried}")
            });
            let parsed = DateTime::from_str(text, Format::DateTime);
            assert!(
                parsed.is_ok(),
                "case {case:?}: {pointer} {text:?} must parse as ISO-8601, got {:?}",
                parsed.err()
            );
        }
    }
}

/// The shape's member list is what the codec walks, so its size and each member's
/// name/index must match the model's `VoiceConnector` structure.
#[test]
fn the_shape_declares_every_modelled_member_in_order() {
    // Source: `smithy_query(query="shape", shape="VoiceConnector")`.
    let expected = [
        "VoiceConnectorId",
        "AwsRegion",
        "Name",
        "OutboundHostName",
        "RequireEncryption",
        "CreatedTimestamp",
        "UpdatedTimestamp",
        "VoiceConnectorArn",
        "IntegrationType",
        "NetworkType",
    ];
    let members = VoiceConnector::SCHEMA.members();
    assert_eq!(
        members.len(),
        expected.len(),
        "case \"member count\": expected {} members, got {}",
        expected.len(),
        members.len()
    );
    for (index, name) in expected.iter().enumerate() {
        let member = members[index];
        assert_eq!(
            member.member_name(),
            Some(*name),
            "case {name:?}: expected member {index} to be {name:?}, got {:?}",
            member.member_name()
        );
        assert_eq!(
            member.member_index(),
            Some(index),
            "case {name:?}: expected member index {index}, got {:?}",
            member.member_index()
        );
    }
}

/// RULE: every minted `VoiceConnectorId` satisfies the modelled id pattern and no two
/// mints collide.
#[test]
fn minted_ids_are_distinct_and_match_the_modelled_pattern() {
    let mut state = ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState::default();
    let mut seen = std::collections::BTreeSet::new();
    for n in 0..500 {
        let id = state.mint_voice_connector_id();
        // `^([a-z0-9]{21,22}|<uuid>)$`, short alternative.
        assert!(
            matches!(id.len(), 21 | 22)
                && id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
            "case \"mint {n}\": expected an id matching ^[a-z0-9]{{21,22}}$, got {id:?}"
        );
        assert!(
            seen.insert(id.clone()),
            "case \"mint {n}\": expected a fresh id, got the repeated {id:?}"
        );
    }
}

/// RULE: a `NextToken` is opaque but exactly reversible — a token this service issued
/// decodes to the position it was issued for, and anything else is rejected rather than
/// read as a position.
#[test]
fn the_page_token_codec_round_trips_and_rejects_foreign_tokens() {
    // Rows differ along length, character class and internal punctuation.
    for id in [
        "a",
        "abcdef0123456789abcde",
        "abcdef0123456789abcdef",
        "0a1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d",
        "has:a:colon",
        "",
    ] {
        let token = encode_page_token(id);
        assert_ne!(
            token, id,
            "case {id:?}: the token must be opaque, not the id itself"
        );
        assert_eq!(
            decode_page_token(&token).as_deref(),
            Some(id),
            "case {id:?}: expected the token to decode back to the id, got {:?}",
            decode_page_token(&token)
        );
    }

    for foreign in [
        "",
        "not-a-token",
        "zz",
        // Valid hex, but not a payload this service tagged.
        "6465616462656566",
    ] {
        assert_eq!(
            decode_page_token(foreign),
            None,
            "case {foreign:?}: expected a foreign token to be rejected, got {:?}",
            decode_page_token(foreign)
        );
    }
}
