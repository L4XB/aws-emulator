// SPDX-License-Identifier: CC0-1.0

//! The shape of every identifier this service MINTS, end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rule under test: a resource this service creates that carries no caller-supplied
//! name is addressed by an identifier the service mints as the resource type's SHORT
//! prefix, a hyphen and [`MINTED_BODY_LENGTH`] lowercase hexadecimal characters drawn
//! fresh per creation — an opaque token, never the position of the resource in a
//! sequence — while the resource's ARN carries the resource type's own (often longer)
//! segment, so an id and its ARN's resource type stay distinct.
//!
//! The table below spans every resource this service mints an identifier for, not only
//! the protect configuration: the create operation, the id and ARN members, the id's
//! prefix and the ARN's resource segment, and the describe that reads the resource back.
//! One identifier is minted per resource CREATED, which is why a replayed `ClientToken`
//! is part of this suite too.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::collections::BTreeSet;
use std::sync::Arc;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use smithy_server_runtime::MultiServiceRouter;

/// The region these tests sign for, so the ARNs under assertion are not the default one.
const REGION: &str = "eu-central-1";

/// The account id every emulated ARN carries.
const ACCOUNT_ID: &str = emulator_server::EMULATOR_ACCOUNT_ID;

/// How many characters a minted identifier's body holds: the width End User Messaging SMS
/// and Voice writes the body of a minted identifier at, which the emulator mints through
/// `sms_voice::state::MINTED_ID_BODY_LENGTH`.
const MINTED_BODY_LENGTH: usize = sms_voice::state::MINTED_ID_BODY_LENGTH;

/// One emulator: the shared engine plus a router with only this service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests assert behaviour, not signatures; the emulator verifies signatures
        // itself and a service never checks them.
        router.set_request_authentication(false);
        router.register_service(sms_voice::EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and answer `(http status, parsed JSON body)`.
    async fn call(&self, operation: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("PinpointSMSVoiceV2.{operation}"))
            // The SigV4 credential scope is what routes the request to this service and
            // what names the region its ARNs carry.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation and require HTTP 200, reporting the body when it is not.
    async fn ok(&self, operation: &str, body: serde_json::Value) -> serde_json::Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }
}

/// A string member of a response body.
fn member(body: &serde_json::Value, name: &str) -> String {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {name} in {body}"))
        .to_string()
}

/// One resource this service mints an identifier for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Minted {
    /// What this row is called in every assertion message.
    case: &'static str,
    /// The operation that creates one.
    create: &'static str,
    /// The output member the minted identifier travels in.
    id_member: &'static str,
    /// The output member the derived ARN travels in.
    arn_member: &'static str,
    /// The SHORT type prefix the identifier carries.
    prefix: &'static str,
    /// The resource-type segment the ARN carries, which is not always the id's prefix.
    arn_resource: &'static str,
    /// The read that reports a stored one, and the list member that selects by id.
    describe: &'static str,
    /// The input member of `describe` that selects by identifier.
    selection: &'static str,
    /// The output member of `describe` that holds the selected records.
    reported: &'static str,
}

/// Every resource this service mints an identifier for. The id prefix and ARN segment of
/// each are the ones its own create builds; the protect configuration is the row where the
/// two differ most (`protect` against `protect-configuration`).
const MINTED: &[Minted] = &[
    Minted {
        case: "a protect configuration",
        create: "CreateProtectConfiguration",
        id_member: "ProtectConfigurationId",
        arn_member: "ProtectConfigurationArn",
        prefix: "protect",
        arn_resource: "protect-configuration",
        describe: "DescribeProtectConfigurations",
        selection: "ProtectConfigurationIds",
        reported: "ProtectConfigurations",
    },
    Minted {
        case: "a leased phone number",
        create: "RequestPhoneNumber",
        id_member: "PhoneNumberId",
        arn_member: "PhoneNumberArn",
        prefix: "phone",
        arn_resource: "phone-number",
        describe: "DescribePhoneNumbers",
        selection: "PhoneNumberIds",
        reported: "PhoneNumbers",
    },
    Minted {
        case: "a registration",
        create: "CreateRegistration",
        id_member: "RegistrationId",
        arn_member: "RegistrationArn",
        prefix: "registration",
        arn_resource: "registration",
        describe: "DescribeRegistrations",
        selection: "RegistrationIds",
        reported: "Registrations",
    },
    Minted {
        case: "a registration attachment",
        create: "CreateRegistrationAttachment",
        id_member: "RegistrationAttachmentId",
        arn_member: "RegistrationAttachmentArn",
        prefix: "attachment",
        arn_resource: "registration-attachment",
        describe: "DescribeRegistrationAttachments",
        selection: "RegistrationAttachmentIds",
        reported: "RegistrationAttachments",
    },
    Minted {
        case: "an RCS agent",
        create: "CreateRcsAgent",
        id_member: "RcsAgentId",
        arn_member: "RcsAgentArn",
        prefix: "rcsagent",
        arn_resource: "rcs-agent",
        describe: "DescribeRcsAgents",
        selection: "RcsAgentIds",
        reported: "RcsAgents",
    },
];

/// The smallest create request each row's operation accepts, plus a unique `ClientToken`
/// so repeated creates of one row are separate requests rather than idempotent replays.
fn create_request(row: &Minted, attempt: usize) -> serde_json::Value {
    let mut request = match row.create {
        // `RegistrationType` is `^[A-Za-z0-9_]+$`; this emulator serves no
        // `DescribeRegistrationTypeDefinitions`, so the create takes a declared type.
        "CreateRegistration" => serde_json::json!({"RegistrationType": "US_TOLL_FREE_REGISTRATION"}),
        "CreateRegistrationAttachment" => {
            serde_json::json!({"AttachmentUrl": "https://example.invalid/evidence.pdf"})
        }
        "RequestPhoneNumber" => serde_json::json!({
            "IsoCountryCode": "US",
            "MessageType": "TRANSACTIONAL",
            "NumberCapabilities": ["SMS"],
            "NumberType": "SIMULATOR",
        }),
        // `CreateProtectConfiguration` and `CreateRcsAgent` both take only the flag.
        _ => serde_json::json!({"DeletionProtectionEnabled": false}),
    };
    request
        .as_object_mut()
        .expect("the create request is a JSON object")
        .insert(
            "ClientToken".to_string(),
            serde_json::Value::String(format!("{}-{attempt}", row.prefix)),
        );
    request
}

/// The hexadecimal body of `id` when it has the shape the rule requires for `prefix`:
/// that prefix, a hyphen, and [`MINTED_BODY_LENGTH`] LOWERCASE hexadecimal characters.
fn minted_body<'a>(id: &'a str, prefix: &str) -> Option<&'a str> {
    let body = id.strip_prefix(prefix)?.strip_prefix('-')?;
    let hexadecimal = body.len() == MINTED_BODY_LENGTH
        && body.chars().all(|digit| matches!(digit, '0'..='9' | 'a'..='f'));
    hexadecimal.then_some(body)
}

/// Whether `id` is within the modelled identifier shape every one of these members
/// declares: `len 1..64`, `^[A-Za-z0-9_-]+$`
/// (`smithy_query(query="shape",shape="ProtectConfigurationId")`).
fn within_modelled_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == '_' || letter == '-')
}

/// How many of each row's resources one pass creates: enough that "the next id is the
/// previous one plus one" would show up as an adjacent pair.
const CREATES_PER_ROW: usize = 3;

#[tokio::test]
async fn every_minted_identifier_is_its_short_type_prefix_and_a_drawn_hex_body() {
    let emulator = Emulator::new();
    // Every body minted in this pass, to show no two of them repeat across the resources
    // of one account.
    let mut bodies: BTreeSet<String> = BTreeSet::new();

    for row in MINTED {
        let mut drawn: Vec<u128> = Vec::new();
        for attempt in 0..CREATES_PER_ROW {
            let created = emulator
                .ok(row.create, create_request(row, attempt))
                .await;
            let id = member(&created, row.id_member);
            let arn = member(&created, row.arn_member);

            let body = minted_body(&id, row.prefix).unwrap_or_else(|| {
                panic!(
                    "case {:?} (create {attempt}): expected {} of the form {}-<{MINTED_BODY_LENGTH} lowercase hex>, got {id:?}",
                    row.case, row.id_member, row.prefix
                )
            });
            assert!(
                within_modelled_id(&id),
                "case {:?} (create {attempt}): {} must stay within the modelled identifier shape, got {id:?}",
                row.case,
                row.id_member
            );
            // The id's own prefix is the SHORT word: a client splitting an id off an ARN
            // must not find the ARN's resource type repeated inside the id.
            if row.arn_resource != row.prefix {
                assert!(
                    !id.starts_with(&format!("{}-", row.arn_resource)),
                    "case {:?} (create {attempt}): {} must not carry the ARN resource type {:?} as its prefix, got {id:?}",
                    row.case,
                    row.id_member,
                    row.arn_resource
                );
            }
            assert_eq!(
                arn,
                format!(
                    "arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:{}/{id}",
                    row.arn_resource
                ),
                "case {:?} (create {attempt}): expected the ARN to carry the resource type {:?} and the minted id, got {arn:?}",
                row.case,
                row.arn_resource
            );

            // The resource is really there: the describe reads back the same identity.
            let described = emulator
                .ok(
                    row.describe,
                    serde_json::json!({ row.selection: [id.clone()] }),
                )
                .await;
            let records = described
                .get(row.reported)
                .and_then(serde_json::Value::as_array)
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?} (create {attempt}): expected {} in {described}",
                        row.case, row.reported
                    )
                });
            assert_eq!(
                records.len(),
                1,
                "case {:?} (create {attempt}): expected exactly the created resource, got {described}",
                row.case
            );
            assert_eq!(
                (
                    member(&records[0], row.id_member),
                    member(&records[0], row.arn_member)
                ),
                (id.clone(), arn.clone()),
                "case {:?} (create {attempt}): the stored record must report the minted id and ARN, got {described}",
                row.case
            );

            assert!(
                bodies.insert(body.to_string()),
                "case {:?} (create {attempt}): the body {body:?} was already minted for another resource",
                row.case
            );
            drawn.push(
                u128::from_str_radix(body, 16)
                    .expect("a 32-character hexadecimal body is a 128-bit value"),
            );
        }

        // A drawn body is not a counter: no two of one row's creates land on adjacent
        // values. Two independent 128-bit draws are adjacent with probability ~2^-126.
        for pair in drawn.windows(2) {
            let (first, second) = (pair[0], pair[1]);
            assert_ne!(
                second,
                first.wrapping_add(1),
                "case {:?}: a minted id body must be drawn, not counted, got {first:#034x} then {second:#034x}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn a_replayed_client_token_mints_no_second_identifier() {
    // An identifier is minted once per resource CREATED: a token replayed with the same
    // request answers the resource that token already created, and a token replayed with a
    // DIFFERENT request is refused and mints nothing — so the account's identifiers stay
    // one per resource whatever a retrying client does.
    for row in MINTED {
        let emulator = Emulator::new();
        let request = create_request(row, 0);
        let first = emulator.ok(row.create, request.clone()).await;
        let replayed = emulator.ok(row.create, request.clone()).await;
        assert_eq!(
            member(&replayed, row.id_member),
            member(&first, row.id_member),
            "case {:?}: a replayed token must answer the resource it already created",
            row.case
        );

        // The SAME token with one more member named is a different request.
        let mut different = request.clone();
        different
            .as_object_mut()
            .expect("the create request is a JSON object")
            .insert(
                "Tags".to_string(),
                serde_json::json!([{"Key": "variant", "Value": "second"}]),
            );
        let (status, refused) = emulator.call(row.create, different).await;
        assert_eq!(
            (status, refused.get("Message").and_then(serde_json::Value::as_str)),
            (400, Some("Token used for different request")),
            "case {:?}: a token reused for another request must be refused, got {refused}",
            row.case
        );

        // The refusal created nothing: the account still holds exactly the first resource.
        let listed = emulator.ok(row.describe, serde_json::json!({})).await;
        let records = listed
            .get(row.reported)
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("case {:?}: expected {} in {listed}", row.case, row.reported));
        assert_eq!(
            records
                .iter()
                .map(|record| member(record, row.id_member))
                .collect::<Vec<String>>(),
            vec![member(&first, row.id_member)],
            "case {:?}: the refused create must leave exactly the first resource, got {listed}",
            row.case
        );
    }
}

#[tokio::test]
async fn two_separate_emulator_states_do_not_mint_the_same_identifier() {
    // Guessability across runs: an id drawn from entropy cannot be reproduced by a second
    // account that creates its first resource of the same type.
    for row in MINTED {
        let first = Emulator::new();
        let second = Emulator::new();
        let one = member(
            &first.ok(row.create, create_request(row, 0)).await,
            row.id_member,
        );
        let other = member(
            &second.ok(row.create, create_request(row, 0)).await,
            row.id_member,
        );
        assert_ne!(
            one, other,
            "case {:?}: two separately-started states must not mint the same {}",
            row.case, row.id_member
        );
    }
}

#[tokio::test]
async fn an_accepted_send_mints_a_drawn_message_id() {
    let emulator = Emulator::new();
    // `MessageId` is `len 1..64, ^[A-Za-z0-9_:/-]+$`
    // (`smithy_query(query="shape",shape="MessageId")`) and carries no type prefix, so the
    // whole id is the drawn body.
    let send = serde_json::json!({
        "DestinationPhoneNumber": "+14255550123",
        "MessageBody": "a drawn id, please",
    });
    let mut drawn: Vec<u128> = Vec::new();
    for attempt in 0..CREATES_PER_ROW {
        let sent = emulator.ok("SendTextMessage", send.clone()).await;
        let message_id = member(&sent, "MessageId");
        assert_eq!(
            message_id.len(),
            MINTED_BODY_LENGTH,
            "send {attempt}: expected a {MINTED_BODY_LENGTH}-character MessageId, got {message_id:?}"
        );
        let value = u128::from_str_radix(&message_id, 16).unwrap_or_else(|_| {
            panic!("send {attempt}: expected a lowercase hexadecimal MessageId, got {message_id:?}")
        });
        assert_eq!(
            message_id,
            message_id.to_lowercase(),
            "send {attempt}: expected a LOWERCASE hexadecimal MessageId, got {message_id:?}"
        );
        drawn.push(value);
    }
    for pair in drawn.windows(2) {
        let (first, second) = (pair[0], pair[1]);
        assert_ne!(
            second,
            first.wrapping_add(1),
            "a MessageId must be drawn, not counted, got {first:#034x} then {second:#034x}"
        );
    }
}
