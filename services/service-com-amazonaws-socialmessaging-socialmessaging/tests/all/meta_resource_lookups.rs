// SPDX-License-Identifier: CC0-1.0

//! The WhatsApp resources this service holds behind Meta — Flows, message templates,
//! business public keys, media objects and the business username of a phone number — end to
//! end over `restJson1`.
//!
//! RULE: every one of these operations RESOLVES the resource its request names against the
//! store before it answers. A name that resolves to nothing is refused 404
//! `ResourceNotFoundException` carrying the constant that lookup states — the `id`-scoped
//! Meta resources (the business account, and the Flow, template or media object held under
//! it) state one text, the phone-number-scoped ones another — and a name that resolves is
//! answered from the stored resource, so a create is what a read reports and a delete is
//! what a second delete misses.
//!
//! The rows span what the rule generalises over: which operation performs the lookup, which
//! FORM the id arrives in (the short form, the resource ARN, the shortest and longest the
//! modelled bound allows), whether the miss is on the account or on the resource under an
//! account that does exist, and — on the success side — the values each create can take.

use aws_smithy_types::base64;
use serde_json::{json, Value};
use service_com_amazonaws_socialmessaging_socialmessaging::state::{
    ComAmazonawsSocialmessagingSocialmessagingState as Store, MediaObject,
    INVALID_PARAMETERS_MESSAGE, TEMPLATE_STATUS_APPROVED, TEMPLATE_STATUS_PENDING,
    TRANSFER_ACTION_FORCE_TRANSFER, TRANSFER_ACTION_NONE, USERNAME_STATUS_APPROVED,
    USERNAME_STATUS_RESERVED,
};
use smithy_server_runtime::MultiServiceRouter;
use std::time::SystemTime;

use crate::harness::{
    call, emulator, emulator_with_engine, link, query_escape, rsa_public_key_pem, Answer,
    ACCOUNT_ID, INVALID_PARAMETERS_ERROR_TYPE,
};

/// The message the `id`-scoped lookups answer a miss with
/// (`ID_NOT_FOUND_FOR_ACCOUNT_MESSAGE` in `src/state.rs`).
const ID_NOT_FOUND: &str = "Id not found for account.";

/// The message the phone-number lookups answer a miss with
/// (`ORIGINATION_PHONE_NUMBER_NOT_FOUND_MESSAGE` in `src/state.rs`) — different text, so a
/// caller can tell which lookup failed.
const ORIGINATION_NOT_FOUND: &str = "Origination phone number id not found for account.";

/// A numeric value satisfying `MetaFlowId` / `MetaTemplateId` (`^[0-9]+$`, `len 1..100`)
/// that names no Flow and no template.
const UNKNOWN_NUMERIC_ID: &str = "123456789012";

/// An alphanumeric value satisfying `WhatsAppMediaId` (`^[A-Za-z0-9]+$`, `len 1..100`) that
/// names no media object.
const UNKNOWN_MEDIA_ID: &str = "abcDEF123";

/// A KMS key ARN satisfying `KmsKeyArn`'s pattern, for the rows that set a key held in KMS.
fn kms_key_arn() -> String {
    format!("arn:aws:kms:us-east-1:{ACCOUNT_ID}:key/1234abcd-12ab-34cd-56ef-1234567890ab")
}


async fn get_flow(router: &MultiServiceRouter, id: &str, flow_id: &str) -> Answer {
    let uri = format!(
        "/v1/whatsapp/flow?id={}&flowId={}",
        query_escape(id),
        query_escape(flow_id)
    );
    call(router, "GET", &uri, None).await
}

async fn create_flow(router: &MultiServiceRouter, body: Value) -> Answer {
    call(router, "POST", "/v1/whatsapp/flow/create", Some(body)).await
}

async fn create_template(router: &MultiServiceRouter, id: &str, definition: &str) -> Answer {
    call(
        router,
        "POST",
        "/v1/whatsapp/template/put",
        Some(json!({ "id": id, "templateDefinition": base64::encode(definition) })),
    )
    .await
}

async fn get_template(router: &MultiServiceRouter, query: &str) -> Answer {
    call(router, "GET", &format!("/v1/whatsapp/template{query}"), None).await
}

async fn get_public_key(router: &MultiServiceRouter, phone_number_id: &str) -> Answer {
    let uri = format!(
        "/v1/whatsapp/business-public-key?originationPhoneNumberId={}",
        query_escape(phone_number_id)
    );
    call(router, "GET", &uri, None).await
}

async fn put_public_key(router: &MultiServiceRouter, body: Value) -> Answer {
    call(router, "PUT", "/v1/whatsapp/business-public-key", Some(body)).await
}

async fn delete_media(router: &MultiServiceRouter, media_id: &str, phone_number_id: &str) -> Answer {
    let uri = format!(
        "/v1/whatsapp/media?mediaId={}&originationPhoneNumberId={}",
        query_escape(media_id),
        query_escape(phone_number_id)
    );
    call(router, "DELETE", &uri, None).await
}

/// `UpdateWhatsAppUsername`, with `transferAction` sent only when a row names one.
async fn adopt_username(
    router: &MultiServiceRouter,
    phone_number_id: &str,
    username: &str,
    transfer_action: Option<&str>,
) -> Answer {
    let mut body = json!({
        "originationPhoneNumberId": phone_number_id,
        "username": username,
    });
    if let Some(action) = transfer_action {
        body["transferAction"] = json!(action);
    }
    call(router, "POST", "/v1/whatsapp/username", Some(body)).await
}

/// `DeleteWhatsAppUsername`.
async fn delete_username(router: &MultiServiceRouter, phone_number_id: &str) -> Answer {
    let uri = format!(
        "/v1/whatsapp/username?originationPhoneNumberId={}",
        query_escape(phone_number_id)
    );
    call(router, "DELETE", &uri, None).await
}

/// `ListWhatsAppUsernameSuggestions`, as the list of usernames it offers.
async fn username_suggestions(router: &MultiServiceRouter, phone_number_id: &str) -> Answer {
    let uri = format!(
        "/v1/whatsapp/username/suggestions?originationPhoneNumberId={}",
        query_escape(phone_number_id)
    );
    call(router, "GET", &uri, None).await
}

/// The usernames one `ListWhatsAppUsernameSuggestions` answer offers.
fn offered(answer: &Answer) -> Vec<String> {
    answer
        .at("/metaUsernameSuggestions")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| entry.as_str().unwrap_or_default().to_string())
        .collect()
}

/// `GetLinkedWhatsAppBusinessAccountPhoneNumber`, which is what reports the username a
/// number holds.
async fn get_phone_number(router: &MultiServiceRouter, phone_number_id: &str) -> Answer {
    let uri = format!(
        "/v1/whatsapp/waba/phone/details?id={}",
        query_escape(phone_number_id)
    );
    call(router, "GET", &uri, None).await
}

/// The username the phone-number read reports for `phone_number_id`, and the status beside
/// it — `Null` for each member the read omits.
async fn reported_username(router: &MultiServiceRouter, phone_number_id: &str) -> (Value, Value) {
    let read = get_phone_number(router, phone_number_id).await;
    assert_eq!(
        read.status, 200,
        "reading {phone_number_id:?}: expected 200, got {} {:?}",
        read.status, read.body
    );
    (
        read.at("/phoneNumber/username").clone(),
        read.at("/phoneNumber/usernameStatus").clone(),
    )
}

/// The minted phone-number ids of every number registered under `id`, in registration
/// order, read back through the account read — the only way a caller learns them.
async fn phone_number_ids(router: &MultiServiceRouter, id: &str) -> Vec<String> {
    let uri = format!("/v1/whatsapp/waba/details?id={}", query_escape(id));
    let account = call(router, "GET", &uri, None).await;
    assert_eq!(
        account.status, 200,
        "setup: expected 200 from GetLinkedWhatsAppBusinessAccount, got {} {:?}",
        account.status, account.body
    );
    account
        .at("/account/phoneNumbers")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            entry["phoneNumberId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Assert one answer is the 400 `InvalidParametersException` this service words a
/// parameter it cannot accept with.
fn assert_invalid_parameters(case: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, answer.error_type.as_str()),
        (400, INVALID_PARAMETERS_ERROR_TYPE),
        "case {case}: expected 400 {INVALID_PARAMETERS_ERROR_TYPE:?}, got {} {:?} {:?}",
        answer.status,
        answer.error_type,
        answer.body
    );
    let actual = answer.message();
    assert_eq!(
        actual, INVALID_PARAMETERS_MESSAGE,
        "case {case}: expected the service's parameter refusal, got {actual:?}"
    );
}

/// The minted phone-number id of the first number registered under `id`, read back through
/// the account read — the only way a caller learns it.
async fn first_phone_number_id(router: &MultiServiceRouter, id: &str) -> String {
    let uri = format!("/v1/whatsapp/waba/details?id={}", query_escape(id));
    let account = call(router, "GET", &uri, None).await;
    assert_eq!(
        account.status, 200,
        "setup: expected 200 from GetLinkedWhatsAppBusinessAccount, got {} {:?}",
        account.status, account.body
    );
    account.string_at("/account/phoneNumbers/0/phoneNumberId")
}

/// Assert one answer is the 404 `ResourceNotFoundException` carrying `expected`.
fn assert_not_found(case: &str, answer: &Answer, expected: &str) {
    assert_eq!(
        (answer.status, answer.error_type.as_str()),
        (404, "ResourceNotFoundException"),
        "case {case}: expected 404 ResourceNotFoundException, got {} {:?} {:?}",
        answer.status,
        answer.error_type,
        answer.body
    );
    let actual = answer.message();
    assert_eq!(
        actual, expected,
        "case {case}: expected the message {expected:?}, got {actual:?}"
    );
}

/// RULE, the refusal half: each of these operations resolves the resource the request names
/// and refuses a miss with its own constant — whatever FORM the id arrived in, and whether
/// the account itself or only the resource under it is missing.
#[tokio::test]
async fn every_resource_lookup_refuses_a_miss_with_its_lookups_constant() {
    let router = emulator();
    // One account with one number exists, so a miss is a miss on the name the request
    // carried and not on an empty store.
    let linked = link(
        &router,
        "waba-55555555555555555555555555555555",
        &["meta-phone-1"],
    )
    .await;
    let phone_number_id = first_phone_number_id(&router, &linked).await;

    // Ids that name no resource: the short form, the ARN form, the shortest the `1..115`
    // bound allows and the longest.
    let unknown_wabas = [
        "waba-00000000000000000000000000000000".to_string(),
        format!("arn:aws:social-messaging:us-east-1:{ACCOUNT_ID}:waba/0000000000000000"),
        "waba-".to_string(),
        format!("waba-{}", "0".repeat(110)),
    ];
    let unknown_phones = [
        "phone-number-id-00000000000000000000000000000000".to_string(),
        format!("arn:aws:social-messaging:us-east-1:{ACCOUNT_ID}:phone-number-id/00000000"),
        "phone-number-id-".to_string(),
        format!("phone-number-id-{}", "0".repeat(99)),
    ];

    for waba in &unknown_wabas {
        let misses = [
            ("GetWhatsAppFlow", get_flow(&router, waba, UNKNOWN_NUMERIC_ID).await),
            (
                "CreateWhatsAppFlow",
                create_flow(
                    &router,
                    json!({
                        "id": waba,
                        "flowName": "sim-flow",
                        "categories": vec!["OTHER"; 9],
                    }),
                )
                .await,
            ),
            (
                "CreateWhatsAppMessageTemplate",
                create_template(&router, waba, r#"{"name":"x"}"#).await,
            ),
            (
                "GetWhatsAppMessageTemplate",
                get_template(
                    &router,
                    &format!(
                        "?id={}&metaTemplateId={}",
                        query_escape(waba),
                        UNKNOWN_NUMERIC_ID
                    ),
                )
                .await,
            ),
        ];
        for (operation, answer) in misses {
            assert_not_found(&format!("{operation} on {waba:?}"), &answer, ID_NOT_FOUND);
        }
    }

    // The same miss one level down: the account exists, the resource under it does not.
    let under_the_account = [
        (
            "GetWhatsAppFlow for an unknown flow",
            get_flow(&router, &linked, UNKNOWN_NUMERIC_ID).await,
        ),
        (
            "CreateWhatsAppFlow cloning an unknown flow",
            create_flow(
                &router,
                json!({
                    "id": linked,
                    "flowName": "cloned-from-nothing",
                    "categories": ["OTHER"],
                    "cloneFlowId": UNKNOWN_NUMERIC_ID,
                }),
            )
            .await,
        ),
        (
            "GetWhatsAppMessageTemplate for an unknown template id",
            get_template(
                &router,
                &format!(
                    "?id={}&metaTemplateId={}",
                    query_escape(&linked),
                    UNKNOWN_NUMERIC_ID
                ),
            )
            .await,
        ),
        (
            "GetWhatsAppMessageTemplate for an unknown template name",
            get_template(
                &router,
                &format!("?id={}&templateName=no-such-template", query_escape(&linked)),
            )
            .await,
        ),
        (
            "DeleteWhatsAppMessageMedia for an unknown media id",
            delete_media(&router, UNKNOWN_MEDIA_ID, &phone_number_id).await,
        ),
    ];
    for (case, answer) in under_the_account {
        assert_not_found(case, &answer, ID_NOT_FOUND);
    }

    for phone in &unknown_phones {
        let misses = [
            (
                "GetWhatsAppBusinessPublicKey",
                get_public_key(&router, phone).await,
            ),
            (
                "PutWhatsAppBusinessPublicKey with a KMS key",
                put_public_key(
                    &router,
                    json!({
                        "originationPhoneNumberId": phone,
                        "kmsKeyArn": kms_key_arn(),
                    }),
                )
                .await,
            ),
            (
                "PutWhatsAppBusinessPublicKey with a PEM",
                put_public_key(
                    &router,
                    json!({
                        "originationPhoneNumberId": phone,
                        "businessPublicKey": rsa_public_key_pem(2048),
                    }),
                )
                .await,
            ),
            (
                "DeleteWhatsAppMessageMedia",
                delete_media(&router, UNKNOWN_MEDIA_ID, phone).await,
            ),
        ];
        for (operation, answer) in misses {
            assert_not_found(
                &format!("{operation} on {phone:?}"),
                &answer,
                ORIGINATION_NOT_FOUND,
            );
        }
    }
}

/// RULE, the ordering half: the request's SYNTAX is judged before any resource is resolved,
/// so a malformed value is refused 400 whether or not the resource it names exists.
#[tokio::test]
async fn a_malformed_name_is_refused_before_the_lookup_runs() {
    let router = emulator();
    let linked = link(&router, "waba-66666666666666666666666666666666", &["meta-phone-1"]).await;

    let rows = [
        (
            "a non-numeric flowId on a linked account",
            get_flow(&router, &linked, "12ab").await,
        ),
        (
            "a non-numeric metaTemplateId on a linked account",
            get_template(
                &router,
                &format!("?id={}&metaTemplateId=12ab", query_escape(&linked)),
            )
            .await,
        ),
        (
            "a mediaId outside the alphanumeric set, with an unknown number",
            delete_media(&router, "bad id!", "phone-number-id-0000").await,
        ),
        (
            "a malformed kmsKeyArn, with an unknown number",
            put_public_key(
                &router,
                json!({
                    "originationPhoneNumberId": "phone-number-id-0000",
                    "kmsKeyArn": "arn:aws:s3:::a-bucket",
                }),
            )
            .await,
        ),
        (
            "ten categories, one past the modelled maximum",
            create_flow(
                &router,
                json!({
                    "id": linked,
                    "flowName": "too-many-categories",
                    "categories": vec!["OTHER"; 10],
                }),
            )
            .await,
        ),
    ];
    for (case, answer) in rows {
        assert_eq!(
            (answer.status, answer.error_type.as_str()),
            (400, "ValidationException"),
            "case {case}: expected 400 ValidationException, got {} {:?} {:?}",
            answer.status,
            answer.error_type,
            answer.body
        );
    }
}

/// RULE, the success half for Flows: a created Flow is read back as it was created — its
/// name, its categories, its status and the versions its definition declared.
///
/// The rows differ along what the create can state: how many categories (one, and the
/// modelled maximum of nine), whether a definition was handed in, whether the create asked
/// to publish, and whether an endpoint was named. `CreateWhatsAppFlow` documents the status
/// rule: "the Flow is created in DRAFT status. If `publish` is set to `true` and a valid
/// `flowJson` is provided, the Flow is published immediately."
#[tokio::test]
async fn a_created_flow_is_read_back_as_it_was_created() {
    let router = emulator();
    let linked = link(&router, "waba-77777777777777777777777777777777", &["meta-phone-1"]).await;
    let definition = r#"{"version":"7.3","data_api_version":"3.0","screens":[]}"#;

    // (case, body, expected status, expected jsonVersion, expected dataApiVersion)
    let rows = vec![
        (
            "one category, no definition",
            json!({ "id": linked, "flowName": "flow-a", "categories": ["SIGN_UP"] }),
            "DRAFT",
            Value::Null,
            Value::Null,
        ),
        (
            "nine categories, the modelled maximum",
            json!({
                "id": linked,
                "flowName": "flow-b",
                "categories": [
                    "SIGN_UP", "SIGN_IN", "APPOINTMENT_BOOKING", "LEAD_GENERATION",
                    "SHOPPING", "CONTACT_US", "CUSTOMER_SUPPORT", "SURVEY", "OTHER",
                ],
            }),
            "DRAFT",
            Value::Null,
            Value::Null,
        ),
        (
            "a definition, not published",
            json!({
                "id": linked,
                "flowName": "flow-c",
                "categories": ["OTHER"],
                "flowJson": base64::encode(definition),
            }),
            "DRAFT",
            json!("7.3"),
            json!("3.0"),
        ),
        (
            "a definition, published",
            json!({
                "id": linked,
                "flowName": "flow-d",
                "categories": ["OTHER"],
                "flowJson": base64::encode(definition),
                "publish": true,
                "endpointUri": "https://example.com/flow",
            }),
            "PUBLISHED",
            json!("7.3"),
            json!("3.0"),
        ),
        (
            "published asked for with no definition to publish",
            json!({
                "id": linked,
                "flowName": "flow-e",
                "categories": ["OTHER"],
                "publish": true,
            }),
            "DRAFT",
            Value::Null,
            Value::Null,
        ),
    ];

    let mut minted: Vec<String> = Vec::new();
    for (case, body, expected_status, json_version, data_api_version) in rows {
        let flow_name = body["flowName"].as_str().unwrap_or_default().to_string();
        let categories = body["categories"].clone();
        let endpoint_uri = body
            .get("endpointUri")
            .cloned()
            .unwrap_or(Value::Null);
        let created = create_flow(&router, body).await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected 200 from CreateWhatsAppFlow, got {} {:?}",
            created.status, created.body
        );
        let flow_id = created.string_at("/flowId");
        assert!(
            !flow_id.is_empty() && flow_id.bytes().all(|byte| byte.is_ascii_digit()),
            "case {case}: expected a numeric MetaFlowId, got {flow_id:?}"
        );
        assert!(
            !minted.contains(&flow_id),
            "case {case}: expected a Flow id of its own, got {flow_id:?} again"
        );
        minted.push(flow_id.clone());

        let read = get_flow(&router, &linked, &flow_id).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected 200 from GetWhatsAppFlow, got {} {:?}",
            read.status, read.body
        );
        let actual = (
            read.string_at("/flowId"),
            read.string_at("/flowName"),
            read.string_at("/flowStatus"),
            read.at("/categories").clone(),
            read.at("/jsonVersion").clone(),
            read.at("/dataApiVersion").clone(),
            read.at("/endpointUri").clone(),
            read.string_at("/whatsAppBusinessAccount/id"),
        );
        let expected = (
            flow_id.clone(),
            flow_name,
            expected_status.to_string(),
            categories,
            json_version,
            data_api_version,
            endpoint_uri,
            "waba-77777777777777777777777777777777".to_string(),
        );
        assert_eq!(
            actual, expected,
            "case {case}: expected the Flow as created, got {:?}",
            read.body
        );
    }

    // A clone takes the source's definition: the clone is publishable although this call
    // handed in no `flowJson` of its own.
    let source = minted
        .get(3)
        .cloned()
        .expect("the published Flow of the rows above");
    let cloned = create_flow(
        &router,
        json!({
            "id": linked,
            "flowName": "flow-cloned",
            "categories": ["OTHER"],
            "cloneFlowId": source,
            "publish": true,
        }),
    )
    .await;
    assert_eq!(
        cloned.status, 200,
        "case a clone of a Flow with a definition: expected 200, got {} {:?}",
        cloned.status, cloned.body
    );
    let clone_read = get_flow(&router, &linked, &cloned.string_at("/flowId")).await;
    assert_eq!(
        (
            clone_read.string_at("/flowStatus"),
            clone_read.string_at("/jsonVersion"),
            clone_read.string_at("/flowName"),
        ),
        (
            "PUBLISHED".to_string(),
            "7.3".to_string(),
            "flow-cloned".to_string()
        ),
        "case a clone of a Flow with a definition: expected the source's definition facts \
         under this call's name, got {:?}",
        clone_read.body
    );

    // "The name of the Flow. Must be unique within the WhatsApp Business Account."
    let duplicate = create_flow(
        &router,
        json!({ "id": linked, "flowName": "flow-a", "categories": ["OTHER"] }),
    )
    .await;
    assert_eq!(
        (duplicate.status, duplicate.error_type.as_str()),
        (400, INVALID_PARAMETERS_ERROR_TYPE),
        "case a name the account already holds a Flow under: expected 400 \
         {INVALID_PARAMETERS_ERROR_TYPE:?}, got {} {:?} {:?}",
        duplicate.status,
        duplicate.error_type,
        duplicate.body
    );

    // A Flow belongs to the account that created it: another account's Flow is a miss.
    let other = link(&router, "waba-88888888888888888888888888888888", &["meta-phone-2"]).await;
    let across = get_flow(&router, &other, &minted[0]).await;
    assert_not_found("another account's Flow", &across, ID_NOT_FOUND);
}

/// RULE, the success half for message templates: a submitted template is read back by the
/// id Meta assigned it and by the name its definition declared, with the definition the
/// create supplied.
///
/// The rows differ along what a definition can state (a name alone; a name, language and
/// category; a definition at the modelled `1..6000` maximum) and along how the read names
/// it (by id, by name, by name and language).
#[tokio::test]
async fn a_submitted_template_is_read_back_by_id_and_by_name() {
    let (router, engine) = emulator_with_engine();
    let linked = link(&router, "waba-99999999999999999999999999999999", &["meta-phone-1"]).await;

    // A definition exactly at `MetaTemplateDefinition`'s 6000-byte maximum.
    let padding = 6000 - r#"{"name":"at-the-bound","language":"en_US","body":""}"#.len();
    let at_bound = format!(
        r#"{{"name":"at-the-bound","language":"en_US","body":"{}"}}"#,
        "x".repeat(padding)
    );

    // (case, definition, expected category)
    let rows = vec![
        ("a name alone", r#"{"name":"name-only"}"#.to_string(), Value::Null),
        (
            "a name, language and category",
            r#"{"name":"greeting","language":"en_US","category":"UTILITY"}"#.to_string(),
            json!("UTILITY"),
        ),
        ("a definition at the modelled maximum", at_bound, Value::Null),
    ];

    for (case, definition, expected_category) in rows {
        let created = create_template(&router, &linked, &definition).await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected 200 from CreateWhatsAppMessageTemplate, got {} {:?}",
            created.status, created.body
        );
        let meta_template_id = created.string_at("/metaTemplateId");
        assert!(
            !meta_template_id.is_empty()
                && meta_template_id.bytes().all(|byte| byte.is_ascii_digit()),
            "case {case}: expected a numeric MetaTemplateId, got {meta_template_id:?}"
        );
        assert_eq!(
            (
                created.string_at("/templateStatus"),
                created.at("/category").clone()
            ),
            (TEMPLATE_STATUS_PENDING.to_string(), expected_category),
            "case {case}: expected a template submitted for review, got {:?}",
            created.body
        );

        let by_id = get_template(
            &router,
            &format!(
                "?id={}&metaTemplateId={}",
                query_escape(&linked),
                query_escape(&meta_template_id)
            ),
        )
        .await;
        assert_eq!(
            (by_id.status, by_id.string_at("/template")),
            (200, definition.clone()),
            "case {case}, read by id: expected the definition as created, got {} {:?}",
            by_id.status,
            by_id.body
        );

        // The same template, named the way a caller that kept no id names it.
        let name = serde_json::from_str::<Value>(&definition)
            .ok()
            .and_then(|parsed| parsed["name"].as_str().map(str::to_string))
            .expect("every row's definition declares a name");
        let by_name = get_template(
            &router,
            &format!(
                "?id={}&templateName={}",
                query_escape(&linked),
                query_escape(&name)
            ),
        )
        .await;
        assert_eq!(
            (by_name.status, by_name.string_at("/template")),
            (200, definition.clone()),
            "case {case}, read by name: expected the definition as created, got {} {:?}",
            by_name.status,
            by_name.body
        );

        // And named by the name and the language together, which is how Meta identifies a
        // template: the language the definition declared resolves it, another does not.
        let language = serde_json::from_str::<Value>(&definition)
            .ok()
            .and_then(|parsed| parsed["language"].as_str().map(str::to_string));
        if let Some(language) = language {
            let matched = get_template(
                &router,
                &format!(
                    "?id={}&templateName={}&templateLanguageCode={}",
                    query_escape(&linked),
                    query_escape(&name),
                    query_escape(&language)
                ),
            )
            .await;
            assert_eq!(
                (matched.status, matched.string_at("/template")),
                (200, definition.clone()),
                "case {case}, read by name and language: expected the definition as \
                 created, got {} {:?}",
                matched.status,
                matched.body
            );
            let mismatched = get_template(
                &router,
                &format!(
                    "?id={}&templateName={}&templateLanguageCode=fr",
                    query_escape(&linked),
                    query_escape(&name)
                ),
            )
            .await;
            assert_not_found(
                &format!("{case}, read under another language"),
                &mismatched,
                ID_NOT_FOUND,
            );
        }
    }

    // A read that names neither an id nor a name names no template at all.
    let unnamed = get_template(&router, &format!("?id={}", query_escape(&linked))).await;
    assert_eq!(
        (unnamed.status, unnamed.error_type.as_str()),
        (400, INVALID_PARAMETERS_ERROR_TYPE),
        "case a read naming neither an id nor a name: expected 400 \
         {INVALID_PARAMETERS_ERROR_TYPE:?}, got {} {:?} {:?}",
        unnamed.status,
        unnamed.error_type,
        unnamed.body
    );

    // A definition that defines no template is a parameter that is not valid.
    for (case, definition) in [
        ("a definition that is not JSON", "not json at all"),
        ("a JSON array rather than an object", r#"["name"]"#),
        ("an object declaring no name", r#"{"language":"en_US"}"#),
        ("an object whose name is empty", r#"{"name":""}"#),
    ] {
        let refused = create_template(&router, &linked, definition).await;
        assert_eq!(
            (refused.status, refused.error_type.as_str()),
            (400, INVALID_PARAMETERS_ERROR_TYPE),
            "case {case}: expected 400 {INVALID_PARAMETERS_ERROR_TYPE:?}, got {} {:?} {:?}",
            refused.status,
            refused.error_type,
            refused.body
        );
    }

    // The review a submitted template waits on falls due on the clock, not on a read: the
    // status is PENDING until the stored deadline and APPROVED from it on, for every
    // template the rows above submitted.
    let state = engine.state::<Store>();
    let store = state.lock();
    let account = store
        .linked_accounts
        .get(&linked)
        .expect("the account the rows above linked");
    assert_eq!(
        account.message_templates.len(),
        3,
        "expected the three templates the rows above submitted, got {}",
        account.message_templates.len()
    );
    for (meta_template_id, template) in &account.message_templates {
        assert_eq!(
            (
                template.status_at(template.created_at),
                template.status_at(template.review_due_at)
            ),
            (TEMPLATE_STATUS_PENDING, TEMPLATE_STATUS_APPROVED),
            "case template {meta_template_id}: expected the review to fall due on the \
             clock, got {:?} at submission and {:?} at the deadline",
            template.status_at(template.created_at),
            template.status_at(template.review_due_at)
        );
    }
}

/// RULE, the success half for the business public key: the key a write sets is the key the
/// read reports, a registered number nobody set a key for reports none, and the write is
/// `@idempotent` — the second write of a key leaves the same state.
///
/// The rows differ along how the key arrives (an X.509 RSA public key PEM, at two key
/// sizes, and the ARN of a KMS key holding the key instead) and along which number holds
/// it, since the key belongs to one number.
#[tokio::test]
async fn the_business_public_key_a_write_sets_is_the_key_the_read_reports() {
    let router = emulator();
    let linked = link(
        &router,
        "waba-12121212121212121212121212121212",
        &["meta-phone-1", "meta-phone-2"],
    )
    .await;
    let uri = format!("/v1/whatsapp/waba/details?id={}", query_escape(&linked));
    let account = call(&router, "GET", &uri, None).await;
    let numbers: Vec<String> = account
        .at("/account/phoneNumbers")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| entry["phoneNumberId"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        numbers.len(),
        2,
        "setup: expected the two registered numbers, got {numbers:?}"
    );

    // A registered number nobody set a key for reports neither member.
    for number in &numbers {
        let unset = get_public_key(&router, number).await;
        assert_eq!(
            (
                unset.status,
                unset.at("/businessPublicKey").clone(),
                unset.at("/businessPublicKeySignatureStatus").clone()
            ),
            (200, Value::Null, Value::Null),
            "case {number:?} with no key set: expected a 200 reporting no key, got {} {:?}",
            unset.status,
            unset.body
        );
    }

    // (case, body for the first number, expected PEM reported back)
    let rows = vec![
        (
            "a 2048-bit key",
            json!({
                "originationPhoneNumberId": numbers[0],
                "businessPublicKey": rsa_public_key_pem(2048),
            }),
            json!(rsa_public_key_pem(2048)),
        ),
        (
            "a 3072-bit key replacing it",
            json!({
                "originationPhoneNumberId": numbers[0],
                "businessPublicKey": rsa_public_key_pem(3072),
            }),
            json!(rsa_public_key_pem(3072)),
        ),
        (
            "a key held in KMS",
            json!({
                "originationPhoneNumberId": numbers[0],
                "kmsKeyArn": kms_key_arn(),
            }),
            Value::Null,
        ),
    ];
    for (case, body, expected_pem) in rows {
        let written = put_public_key(&router, body.clone()).await;
        assert_eq!(
            written.status, 200,
            "case {case}: expected 200 from PutWhatsAppBusinessPublicKey, got {} {:?}",
            written.status, written.body
        );
        // `@idempotent`: writing it again is the same state.
        let again = put_public_key(&router, body).await;
        assert_eq!(
            again.status, 200,
            "case {case}, written again: expected 200, got {} {:?}",
            again.status, again.body
        );
        let read = get_public_key(&router, &numbers[0]).await;
        assert_eq!(
            (
                read.status,
                read.at("/businessPublicKey").clone(),
                read.string_at("/businessPublicKeySignatureStatus")
            ),
            (200, expected_pem, "VALID".to_string()),
            "case {case}: expected the key the write set, got {} {:?}",
            read.status,
            read.body
        );
        // The key belongs to ONE number: the other number still has none.
        let sibling = get_public_key(&router, &numbers[1]).await;
        assert_eq!(
            (sibling.status, sibling.at("/businessPublicKey").clone()),
            (200, Value::Null),
            "case {case}: expected the sibling number to hold no key, got {} {:?}",
            sibling.status,
            sibling.body
        );
    }

    // The two ways of naming the key are mutually exclusive, and a write that names
    // neither names no key to set.
    for (case, body) in [
        (
            "both a PEM and a KMS key",
            json!({
                "originationPhoneNumberId": numbers[0],
                "businessPublicKey": rsa_public_key_pem(2048),
                "kmsKeyArn": kms_key_arn(),
            }),
        ),
        (
            "neither a PEM nor a KMS key",
            json!({ "originationPhoneNumberId": numbers[0] }),
        ),
    ] {
        let refused = put_public_key(&router, body).await;
        assert_eq!(
            (refused.status, refused.error_type.as_str()),
            (400, INVALID_PARAMETERS_ERROR_TYPE),
            "case {case}: expected 400 {INVALID_PARAMETERS_ERROR_TYPE:?}, got {} {:?} {:?}",
            refused.status,
            refused.error_type,
            refused.body
        );
    }
}

/// RULE, the success half for media: a delete removes the object the number holds and says
/// so, and the next delete of the same id is a miss — the answer comes from the store, so
/// it changes with it.
///
/// The media objects are placed in the store directly because the operation that uploads
/// one (`PostWhatsAppMessageMedia`) is still scaffolded; the rows differ along which number
/// holds the object and how many objects that number holds.
#[tokio::test]
async fn a_delete_removes_the_object_the_number_holds_and_the_next_delete_misses() {
    let (router, engine) = emulator_with_engine();
    let first = link(&router, "waba-13131313131313131313131313131313", &["meta-phone-1"]).await;
    let second = link(&router, "waba-14141414141414141414141414141414", &["meta-phone-2"]).await;
    let first_number = first_phone_number_id(&router, &first).await;
    let second_number = first_phone_number_id(&router, &second).await;

    // Two objects on one number and one on the other, so a delete has to pick the object
    // of the number the request named.
    let held = [
        (first_number.clone(), "mediaONE"),
        (first_number.clone(), "media2two"),
        (second_number.clone(), "OTHERmedia3"),
    ];
    {
        let state = engine.state::<Store>();
        let mut store = state.lock();
        for (number, media_id) in &held {
            store
                .phone_numbers
                .get_mut(number)
                .expect("a registered number")
                .media
                .insert(
                    (*media_id).to_string(),
                    MediaObject {
                        media_id: (*media_id).to_string(),
                        stored_at: SystemTime::now(),
                    },
                );
        }
    }

    for (number, media_id) in &held {
        let deleted = delete_media(&router, media_id, number).await;
        assert_eq!(
            (deleted.status, deleted.at("/success").clone()),
            (200, json!(true)),
            "case {media_id:?} on {number:?}: expected a 200 reporting the delete, got {} {:?}",
            deleted.status,
            deleted.body
        );
        let again = delete_media(&router, media_id, number).await;
        assert_not_found(
            &format!("{media_id:?} deleted twice"),
            &again,
            ID_NOT_FOUND,
        );
    }

    // And an object of ANOTHER number: the delete is scoped to the number the request
    // named, so this is a miss rather than a delete.
    {
        let state = engine.state::<Store>();
        let mut store = state.lock();
        store
            .phone_numbers
            .get_mut(&second_number)
            .expect("a registered number")
            .media
            .insert(
                "scopedMedia".to_string(),
                MediaObject {
                    media_id: "scopedMedia".to_string(),
                    stored_at: SystemTime::now(),
                },
            );
    }
    let across = delete_media(&router, "scopedMedia", &first_number).await;
    assert_not_found(
        "another number's media object",
        &across,
        ID_NOT_FOUND,
    );
    let owned = delete_media(&router, "scopedMedia", &second_number).await;
    assert_eq!(
        (owned.status, owned.at("/success").clone()),
        (200, json!(true)),
        "case the object's own number: expected a 200 reporting the delete, got {} {:?}",
        owned.status,
        owned.body
    );
}

/// RULE, applied to the business username of a phone number: the username a number adopts
/// is the username the phone-number read reports, with the status the adoption left it in,
/// and giving it up leaves the number reporting neither member.
///
/// The rows differ along the form of the username adopted — periods, underscores, digits,
/// capitals — since the rule is about the username being STORED, not about its spelling.
#[tokio::test]
async fn the_username_a_number_adopts_is_the_username_the_read_reports() {
    let (router, engine) = emulator_with_engine();
    let linked = link(&router, "Acme Corp", &["meta-phone-1"]).await;
    let number = first_phone_number_id(&router, &linked).await;

    // A registered number nobody adopted a username for reports neither member.
    assert_eq!(
        reported_username(&router, &number).await,
        (Value::Null, Value::Null),
        "a number holding no username reports neither member"
    );

    for case in ["acme.corp", "acme_corp", "acme24", "AcmeCorp"] {
        let adopted = adopt_username(&router, &number, case, None).await;
        assert_eq!(
            (adopted.status, adopted.string_at("/status")),
            (200, USERNAME_STATUS_RESERVED.to_string()),
            "case {case:?}: expected 200 and a username held for the number, got {} {:?}",
            adopted.status,
            adopted.body
        );

        let (reported, status) = reported_username(&router, &number).await;
        assert_eq!(
            reported,
            json!(case),
            "case {case:?}: expected the read to report the adopted username, got {reported:?}"
        );
        assert!(
            status == json!(USERNAME_STATUS_RESERVED) || status == json!(USERNAME_STATUS_APPROVED),
            "case {case:?}: expected one of the two documented statuses, got {status:?}"
        );

        // The move from held to visible is owed by the CLOCK, not by a read: the stored
        // record reports each status at its own instant, whether or not anybody calls.
        let transition = {
            let state = engine.state::<Store>();
            let store = state.lock();
            let held = store
                .phone_numbers
                .get(&number)
                .and_then(|record| record.username.as_ref())
                .expect("the number holds the username it just adopted")
                .clone();
            (
                held.status_at(held.adopted_at),
                held.status_at(held.approval_due_at),
            )
        };
        assert_eq!(
            transition,
            (USERNAME_STATUS_RESERVED, USERNAME_STATUS_APPROVED),
            "case {case:?}: expected the approval to fall due on the clock, got {transition:?}"
        );

        // And giving it up leaves the number reporting neither member again. `@idempotent`:
        // the second delete of a username the number no longer holds succeeds too.
        for attempt in ["the delete", "the delete repeated"] {
            let released = delete_username(&router, &number).await;
            assert_eq!(
                released.status, 200,
                "case {case:?} {attempt}: expected 200, got {} {:?}",
                released.status, released.body
            );
            assert_eq!(
                reported_username(&router, &number).await,
                (Value::Null, Value::Null),
                "case {case:?} {attempt}: expected neither member afterwards"
            );
        }
    }
}

/// RULE: a username is held by one phone number at a time, compared without regard to case;
/// a request for a username another number of the same business portfolio holds moves it
/// only when the request asked for the transfer, and a username held outside the portfolio
/// does not move at all.
///
/// The rows differ along who holds the username (the same number, another number of the same
/// portfolio, a number of another portfolio) and along the action the request names (absent,
/// the documented default, the documented transfer, a value the member does not document).
#[tokio::test]
async fn a_username_in_use_moves_only_on_a_transfer_inside_the_portfolio() {
    let router = emulator();
    let inside = link(&router, "Acme Corp", &["meta-phone-1", "meta-phone-2"]).await;
    let outside = link(&router, "Globex", &["meta-phone-3"]).await;
    let numbers = phone_number_ids(&router, &inside).await;
    let (first, second) = (numbers[0].clone(), numbers[1].clone());
    let other_portfolio = first_phone_number_id(&router, &outside).await;

    let adopted = adopt_username(&router, &first, "acme.corp", None).await;
    assert_eq!(
        adopted.status, 200,
        "setup: expected the first adoption to succeed, got {} {:?}",
        adopted.status, adopted.body
    );

    let refusals: [(&str, &str, &str, Option<&str>); 5] = [
        ("no action named", second.as_str(), "acme.corp", None),
        (
            "the documented default",
            second.as_str(),
            "acme.corp",
            Some(TRANSFER_ACTION_NONE),
        ),
        (
            "another casing of the same username",
            second.as_str(),
            "ACME.Corp",
            Some(TRANSFER_ACTION_NONE),
        ),
        (
            "a transfer asked for from another portfolio",
            other_portfolio.as_str(),
            "acme.corp",
            Some(TRANSFER_ACTION_FORCE_TRANSFER),
        ),
        (
            "an action the member does not document",
            second.as_str(),
            "acme.corp",
            Some("FORCE_TRANSFER"),
        ),
    ];
    for (case, number, username, action) in refusals {
        let refused = adopt_username(&router, number, username, action).await;
        assert_invalid_parameters(case, &refused);
        // The refusal left the username where it was, and gave the refused number none.
        let (held, _) = reported_username(&router, &first).await;
        assert_eq!(
            held,
            json!("acme.corp"),
            "case {case}: expected the username to stay with the number holding it, got {held:?}"
        );
        let (refused_holds, _) = reported_username(&router, number).await;
        assert_eq!(
            refused_holds, Value::Null,
            "case {case}: expected the refused number to hold no username, got \
             {refused_holds:?}"
        );
    }

    // A transfer asked for inside the portfolio moves it, and the number that held it is
    // left holding none.
    let moved = adopt_username(
        &router,
        &second,
        "ACME.Corp",
        Some(TRANSFER_ACTION_FORCE_TRANSFER),
    )
    .await;
    assert_eq!(
        (moved.status, moved.string_at("/status")),
        (200, USERNAME_STATUS_RESERVED.to_string()),
        "case a transfer inside the portfolio: expected 200 and a username held for the \
         number, got {} {:?}",
        moved.status,
        moved.body
    );
    assert_eq!(
        reported_username(&router, &first).await.0,
        Value::Null,
        "case a transfer inside the portfolio: expected the previous holder to hold none"
    );
    assert_eq!(
        reported_username(&router, &second).await.0,
        json!("ACME.Corp"),
        "case a transfer inside the portfolio: expected the new holder to report it"
    );

    // The holder adopting it again leaves it as it is, rather than refusing it as taken.
    let repeated = adopt_username(&router, &second, "acme.corp", None).await;
    assert_eq!(
        (repeated.status, repeated.string_at("/status")),
        (200, USERNAME_STATUS_RESERVED.to_string()),
        "case the holder adopts it again: expected 200 and the status it already has, got {} \
         {:?}",
        repeated.status,
        repeated.body
    );
    assert_eq!(
        reported_username(&router, &second).await.0,
        json!("ACME.Corp"),
        "case the holder adopts it again: expected the stored username to stand"
    );

    // A number holds ONE username: adopting another replaces it and frees the first.
    let replaced = adopt_username(&router, &second, "acme.eu", None).await;
    assert_eq!(
        replaced.status, 200,
        "case one number, one username: expected 200, got {} {:?}",
        replaced.status, replaced.body
    );
    assert_eq!(
        reported_username(&router, &second).await.0,
        json!("acme.eu"),
        "case one number, one username: expected the number to report the new one"
    );
    let freed = adopt_username(&router, &other_portfolio, "acme.corp", None).await;
    assert_eq!(
        freed.status, 200,
        "case another business claims the freed username: expected 200, got {} {:?}",
        freed.status, freed.body
    );
    assert_eq!(
        reported_username(&router, &other_portfolio).await.0,
        json!("acme.corp"),
        "case another business claims the freed username: expected it to report it"
    );
}

/// RULE: the update refuses a username no phone number can adopt, and the refusal leaves
/// the store exactly as it was found.
///
/// The rows name one broken rule each, over the rules the member documents beyond the
/// modelled length and alphabet.
#[tokio::test]
async fn the_username_update_refuses_a_username_that_cannot_be_adopted() {
    let router = emulator();
    let linked = link(&router, "Acme Corp", &["meta-phone-1"]).await;
    let number = first_phone_number_id(&router, &linked).await;

    let cases = [
        ("a domain suffix", "acme.com"),
        ("another domain suffix", "acme.org"),
        ("a leading period", ".acme"),
        ("a trailing period", "acme."),
        ("two consecutive periods", "ac..me"),
        ("the www lead", "www.acme"),
        ("no letter at all", "123456"),
    ];
    for (case, username) in cases {
        let refused = adopt_username(&router, &number, username, None).await;
        assert_invalid_parameters(&format!("{case} ({username:?})"), &refused);
        assert_eq!(
            reported_username(&router, &number).await,
            (Value::Null, Value::Null),
            "case {case} ({username:?}): expected the refusal to leave the number holding no \
             username"
        );
    }
}

/// RULE: the list offers the usernames reserved for the business portfolio the number
/// belongs to, less the ones a phone number already holds, and every username it offers is
/// one the update can adopt.
#[tokio::test]
async fn the_username_suggestions_are_the_portfolios_own_reservations() {
    let router = emulator();
    let inside = link(&router, "Acme Corp", &["meta-phone-1", "meta-phone-2"]).await;
    let outside = link(&router, "Globex", &["meta-phone-3"]).await;
    let numbers = phone_number_ids(&router, &inside).await;
    let other_portfolio = first_phone_number_id(&router, &outside).await;
    let reserved = vec![
        "acme.corp".to_string(),
        "acme_corp".to_string(),
        "acmecorp".to_string(),
    ];

    // Both numbers of one portfolio are offered that portfolio's reservations, and another
    // portfolio its own.
    for number in &numbers {
        let offer = username_suggestions(&router, number).await;
        assert_eq!(
            (offer.status, offered(&offer)),
            (200, reserved.clone()),
            "case the portfolio of {number:?}: expected its reservations, got {} {:?}",
            offer.status,
            offer.body
        );
    }
    let other = username_suggestions(&router, &other_portfolio).await;
    assert_eq!(
        offered(&other),
        vec!["globex".to_string()],
        "case another portfolio: expected its own reservation, got {:?}",
        other.body
    );

    // Every username offered is one the update accepts, which is what makes it a
    // suggestion; adopting one takes it out of the offer, and giving it up puts it back.
    for suggestion in &reserved {
        let adopted = adopt_username(&router, &numbers[0], suggestion, None).await;
        assert_eq!(
            adopted.status, 200,
            "case adopting the suggestion {suggestion:?}: expected 200, got {} {:?}",
            adopted.status, adopted.body
        );
        let left: Vec<String> = reserved
            .iter()
            .filter(|offer| offer != &suggestion)
            .cloned()
            .collect();
        let offer = username_suggestions(&router, &numbers[1]).await;
        assert_eq!(
            offered(&offer),
            left,
            "case adopting the suggestion {suggestion:?}: expected it to drop out of the \
             offer, got {:?}",
            offer.body
        );
    }
    let given_up = delete_username(&router, &numbers[0]).await;
    assert_eq!(
        given_up.status, 200,
        "case giving the adopted suggestion up: expected 200, got {} {:?}",
        given_up.status, given_up.body
    );
    let restored = username_suggestions(&router, &numbers[1]).await;
    assert_eq!(
        offered(&restored),
        reserved,
        "case giving the adopted suggestion up: expected the whole offer back, got {:?}",
        restored.body
    );

    // A portfolio no adoptable username can be derived from is offered the empty list the
    // output member documents.
    let undeducible = link(
        &router,
        "waba-01234567890123456789012345678901",
        &["meta-phone-4"],
    )
    .await;
    let number = first_phone_number_id(&router, &undeducible).await;
    let empty = username_suggestions(&router, &number).await;
    assert_eq!(
        (empty.status, offered(&empty)),
        (200, Vec::new()),
        "case a portfolio with no derivable username: expected the empty list, got {} {:?}",
        empty.status,
        empty.body
    );
}

/// RULE, the refusal half for the username operations: each resolves the number the request
/// names and refuses a miss with the phone-number lookup's own constant — whatever FORM the
/// id arrived in.
#[tokio::test]
async fn every_username_operation_refuses_a_number_this_account_has_not_registered() {
    let router = emulator();
    // One account with one number exists, so a miss is a miss on the name the request
    // carried and not on an empty store.
    let linked = link(&router, "Acme Corp", &["meta-phone-1"]).await;
    let registered = first_phone_number_id(&router, &linked).await;

    let unknown = [
        "phone-number-id-00000000000000000000000000000000".to_string(),
        format!("arn:aws:social-messaging:us-east-1:{ACCOUNT_ID}:phone-number-id/00000000"),
        "phone-number-id-".to_string(),
        format!("phone-number-id-{}", "0".repeat(99)),
    ];
    for reference in &unknown {
        let misses = [
            (
                "UpdateWhatsAppUsername",
                adopt_username(&router, reference, "acme.corp", None).await,
            ),
            (
                "DeleteWhatsAppUsername",
                delete_username(&router, reference).await,
            ),
            (
                "ListWhatsAppUsernameSuggestions",
                username_suggestions(&router, reference).await,
            ),
        ];
        for (operation, answer) in misses {
            assert_not_found(
                &format!("{operation} for {reference:?}"),
                &answer,
                ORIGINATION_NOT_FOUND,
            );
        }
    }

    // The registered number is still the one that resolves.
    let offer = username_suggestions(&router, &registered).await;
    assert_eq!(
        offer.status, 200,
        "the registered number must still resolve, got {} {:?}",
        offer.status, offer.body
    );
}
