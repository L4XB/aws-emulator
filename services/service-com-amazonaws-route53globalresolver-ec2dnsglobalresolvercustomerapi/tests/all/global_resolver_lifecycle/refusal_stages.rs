// SPDX-License-Identifier: CC0-1.0

//! The STAGE a refused request is answered at, and the words each stage answers in, driven
//! end-to-end over this service's own `restJson1` wire through the parent suite's emulator.
//!
//! Four rules, each asserted over a table that spans the class rather than one recorded shape:
//!
//! 1. a body value the modelled member it is bound to cannot be READ from is refused by the
//!    protocol's own deserialization error — `SerializationException`, with the sentence under
//!    the capitalised `Message` member — and never as a constraint violation of a value that
//!    was read;
//! 2. a member that names a RESOURCE — by ARN, or as the hosted zone a hosted-zone association
//!    addresses — whose value cannot name one is refused by this service's field validation: the
//!    fixed sentence, the `FIELD_VALIDATION_FAILED` reason and a `fieldList` naming the member —
//!    and nothing of the value or of the expression;
//! 3. where one member broke its `@pattern` and another of its requirements, the expression is
//!    stated first and the other requirement behind it;
//! 4. a constraint broken by a collection's ELEMENTS is stated once at the collection member,
//!    quoting the collection the request sent and nesting the element shape's whole declared
//!    set;
//! 5. a SigV4 credential scope naming another Region than this single-Region endpoint serves is
//!    refused ahead of every one of those layers, in the one sentence AWS words that class with.

use serde_json::{json, Value};

use super::{Emulator, REGION};

/// The sentence AWS refuses a credential scoped to another Region with: fixed text, ending in
/// the full stop and the space AWS sends, and naming no Region at all.
const MISREGIONED_CREDENTIAL: &str = "Credential should be scoped to a valid region. ";

/// The one sentence this service states for a resource it cannot name from the value supplied.
/// Fixed text: it names neither the value nor the form the value had to take.
const UNUSABLE_RESOURCE: &str = "[GR-ERR03001] Unable to process request. Please verify the \
                                 resource ARN and your permissions.";

/// The error type a refusal of a value that never became a value at all carries: the layer that
/// READS a request, not the one that weighs what it read.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

impl Emulator {
    /// `AssociateHostedZone` for `hosted_zone_id`, carrying `body` verbatim.
    async fn associate_hosted_zone(&self, hosted_zone_id: &str, body: Value) -> super::Answer {
        self.call(
            "POST",
            &format!("/hosted-zone-associations/{hosted_zone_id}"),
            Some(body),
        )
        .await
    }

    /// `CreateCoreNetworkEndpoint`, carrying `body` verbatim.
    async fn create_core_network_endpoint(&self, body: Value) -> super::Answer {
        self.call("POST", "/core-network-endpoints", Some(body)).await
    }

    /// `BatchDeleteFirewallRule`, carrying `body` verbatim.
    async fn batch_delete_firewall_rule(&self, body: Value) -> super::Answer {
        self.call("POST", "/firewall-rules/batch-delete", Some(body))
            .await
    }
}

#[tokio::test]
async fn a_value_that_cannot_be_read_is_refused_by_the_deserialization_layer() {
    let emulator = Emulator::new();

    // Rows: the JSON classes a caller can send where the model declares another, over three
    // operations and over members modelled as a string, a list and a map — the classes and the
    // modelled types the sentence is built from.
    // (case, the request, the sentence the refusal states)
    let rows: Vec<(&str, Value, String, &str)> = vec![
        (
            "a number where the ARN member is a string",
            json!({ "resourceArn": 7, "name": "an-association" }),
            "/hosted-zone-associations/Z0000000000000000001".to_string(),
            "NUMBER_VALUE can not be converted to a String",
        ),
        (
            "a flag where the name member is a string",
            json!({
                "resourceArn": "arn:aws:route53globalresolver:us-east-2:000000000000:global-resolver/gr-1",
                "name": true
            }),
            "/hosted-zone-associations/Z0000000000000000001".to_string(),
            "BOOLEAN_VALUE can not be converted to a String",
        ),
        (
            "an object where the ARN member is a string",
            json!({ "resourceArn": { "arn": "a" }, "name": "an-association" }),
            "/hosted-zone-associations/Z0000000000000000001".to_string(),
            "OBJECT_VALUE can not be converted to a String",
        ),
        (
            "a string where the address list is a list",
            json!({
                "coreNetworkArn": "arn:aws:networkmanager::000000000000:core-network/core-network-0a1",
                "globalResolverId": "gr-1",
                "ipAddresses": "one-address"
            }),
            "/core-network-endpoints".to_string(),
            "STRING_VALUE can not be converted to a List",
        ),
        (
            "a list where the tag map is a map",
            json!({
                "resourceArn": "arn:aws:route53globalresolver:us-east-2:000000000000:global-resolver/gr-1",
                "tags": []
            }),
            "/tag-resource".to_string(),
            "ARRAY_VALUE can not be converted to a Map",
        ),
    ];

    for (case, body, path, sentence) in rows {
        let answer = emulator.call("POST", &path, Some(body)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} with {}",
            answer.status, answer.body
        );
        assert!(
            answer.error_type.contains(SERIALIZATION_EXCEPTION),
            "case {case:?}: expected a {SERIALIZATION_EXCEPTION}, got {:?} with {}",
            answer.error_type,
            answer.body
        );
        assert_eq!(
            answer.text("Message"),
            sentence,
            "case {case:?}: expected the deserializer's own sentence, got {}",
            answer.body
        );
        assert_eq!(
            answer.modelled_members(),
            vec!["Message".to_string()],
            "case {case:?}: expected the sentence alone, got {}",
            answer.body
        );
    }

    // A request whose values every member CAN be read from is not refused by this layer: the
    // value is weighed instead, and this one satisfies the model, so the operation answers.
    let served = emulator
        .create_resolver(json!({ "name": "reads-fine", "regions": [REGION] }))
        .await;
    assert_eq!(
        served.status, 200,
        "case {:?}: a readable request reaches the handler, got {} with {}",
        "a request every member reads", served.status, served.body
    );
}

#[tokio::test]
async fn a_resource_the_request_cannot_name_is_refused_by_field_validation() {
    let emulator = Emulator::new();

    // Rows: values outside the form `ResourceArn` declares, each failing it a different way —
    // a resource field opening with the slash the form forbids, a vendor field with a capital
    // in it, and an ARN missing a field altogether. Over both operations of the association
    // family, which carry the member in the body and in the path respectively.
    let unusable = [
        "arn:aws:route53globalresolver:us-east-2:000000000000:/global-resolver/gr-1",
        "arn:aws:Route53GlobalResolver:us-east-2:000000000000:global-resolver/gr-1",
        "arn:aws:route53globalresolver:us-east-2:global-resolver/gr-1",
    ];

    let well_formed_zone = "Z0000000000000000001";
    for value in unusable {
        for (operation, answer) in [
            (
                "AssociateHostedZone",
                emulator
                    .associate_hosted_zone(
                        well_formed_zone,
                        json!({ "resourceArn": value, "name": "an-association" }),
                    )
                    .await,
            ),
            (
                "DisassociateHostedZone",
                emulator
                    .call(
                        "DELETE",
                        &format!(
                            "/hosted-zone-associations/hosted-zone/{well_formed_zone}\
                             /resource-arn/{value}"
                        ),
                        None,
                    )
                    .await,
            ),
        ] {
            let case = format!("{operation} with {value:.40?}");
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected 400, got {} with {}",
                answer.status, answer.body
            );
            assert!(
                answer.error_type.contains("ValidationException"),
                "case {case:?}: expected a ValidationException, got {:?} with {}",
                answer.error_type,
                answer.body
            );
            assert_eq!(
                answer.text("message"),
                UNUSABLE_RESOURCE,
                "case {case:?}: expected this service's own field-validation sentence, got {}",
                answer.body
            );
            assert_eq!(
                answer.text("reason"),
                "FIELD_VALIDATION_FAILED",
                "case {case:?}: expected the field-validation reason, got {}",
                answer.body
            );
            assert_eq!(
                answer.member("fieldList"),
                &json!([{ "name": "resourceArn", "message": UNUSABLE_RESOURCE }]),
                "case {case:?}: expected one field-list entry naming the resource ARN, got {}",
                answer.body
            );
            // Nothing of the value and nothing of the expression reaches the caller.
            assert!(
                !answer.body.to_string().contains("[-.a-z0-9]")
                    && !answer.body.to_string().contains("validation error"),
                "case {case:?}: expected no constraint report, got {}",
                answer.body
            );
        }
    }

    // The hosted zone a hosted-zone association addresses is the OTHER resource this stage
    // answers for: a value outside the bounds its member declares names no hosted zone, so it
    // is refused with the same sentence, naming that member. Rows: the create, which carries
    // the id in its path and the ARN in its body, and the delete, which carries both in its
    // path; each with an id one past the 32 characters `HostedZoneId` admits.
    let well_formed_arn =
        format!("arn:aws:route53globalresolver:{REGION}:000000000000:global-resolver/gr-1");
    let over_length = "Z".repeat(33);
    for (case, answer) in [
        (
            "AssociateHostedZone with an over-length hosted zone id",
            emulator
                .associate_hosted_zone(
                    &over_length,
                    json!({ "resourceArn": well_formed_arn, "name": "an-association" }),
                )
                .await,
        ),
        (
            "DisassociateHostedZone with an over-length hosted zone id",
            emulator
                .call(
                    "DELETE",
                    &format!(
                        "/hosted-zone-associations/hosted-zone/{over_length}/resource-arn/{well_formed_arn}"
                    ),
                    None,
                )
                .await,
        ),
    ] {
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.text("message"),
            UNUSABLE_RESOURCE,
            "case {case:?}: expected this service's own field-validation sentence, got {}",
            answer.body
        );
        assert_eq!(
            answer.member("fieldList"),
            &json!([{ "name": "resourceArn", "message": UNUSABLE_RESOURCE }]),
            "case {case:?}: expected one field-list entry naming the resource ARN, got {}",
            answer.body
        );
    }

    // A value that IS of the modelled form passes this stage: it is the resource the handler
    // then resolves, which for an id this store does not hold is the modelled not-found.
    let well_formed = emulator
        .associate_hosted_zone(
            "Z0000000000000000001",
            json!({
                "resourceArn": format!(
                    "arn:aws:route53globalresolver:{REGION}:000000000000:global-resolver/gr-not-here"
                ),
                "name": "an-association"
            }),
        )
        .await;
    assert_ne!(
        well_formed.text("message"),
        UNUSABLE_RESOURCE,
        "case {:?}: a well-formed ARN reaches the handler, got {}",
        "a well-formed resourceArn", well_formed.body
    );

    // And the class is the ASSOCIATION's: an operation that names no hosted-zone association
    // keeps the framework's constraint report for its own ARN member, value and expression and
    // all, whichever way that value fails the form.
    for value in unusable {
        let answer = emulator
            .create_core_network_endpoint(json!({
                "coreNetworkArn": value,
                "globalResolverId": "gr-1",
                "ipAddresses": [{
                    "ipv4Address": "10.0.0.53",
                    "dnsLabel": "hub",
                    "regionScope": "ALL"
                }]
            }))
            .await;
        let case = format!("CreateCoreNetworkEndpoint with {value:.40?}");
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.text("message"),
            format!(
                "1 validation error detected: Value '{value}' at 'coreNetworkArn' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 arn:[-.a-z0-9]{{1,63}}:[-.a-z0-9]{{1,63}}:[-.a-z0-9]{{0,63}}:\
                 [-.a-z0-9]{{0,63}}:[^/].{{0,1023}}"
            ),
            "case {case:?}: expected the constraint report, got {}",
            answer.body
        );
    }
}

#[tokio::test]
async fn a_members_expression_is_reported_before_its_other_requirements() {
    let emulator = Emulator::new();

    // Rows: a batch entry whose id breaks BOTH its expression and its length floor, at
    // several positions of the request's own list — the position is the request's, the order
    // of the two clauses is this service's.
    for (case, rules, path) in [
        (
            "the only entry",
            json!([{ "firewallRuleId": "" }]),
            "firewallRules.1.member.firewallRuleId",
        ),
        (
            "the second of two entries",
            json!([{ "firewallRuleId": "rule-1" }, { "firewallRuleId": "" }]),
            "firewallRules.2.member.firewallRuleId",
        ),
    ] {
        let answer = emulator
            .batch_delete_firewall_rule(json!({ "firewallRules": rules }))
            .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.text("message"),
            format!(
                "2 validation errors detected: Value '' at '{path}' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: [-.a-zA-Z0-9]+; \
                 Value '' at '{path}' failed to satisfy constraint: Member must have length \
                 greater than or equal to 1"
            ),
            "case {case:?}: expected the expression clause first, got {:?}",
            answer.text("message")
        );
    }
}

#[tokio::test]
async fn an_elements_constraint_is_reported_at_the_collection_member() {
    let emulator = Emulator::new();

    // The element shape's whole declared set, as the model declares it: `Region` is a string
    // of `@length` 0..32 (`smithy_query(query="shape",shape="Region")`), stated maximum first.
    let region_set = "Member must satisfy constraint: [Member must have length less than or \
                      equal to 32, Member must have length greater than or equal to 0]";
    let too_long = "us-east-2-but-far-too-long-to-be-a-region";
    let also_too_long = "eu-west-1-but-also-much-too-long-for-one";

    // Rows: one over-length Region, two of them in one list — which is ONE validation error
    // about one member — and an over-length Region in the second address entry of the request,
    // so the position in the path is the request's own.
    // (case, the address entries, the member path, the collection the clause quotes)
    let rows: Vec<(&str, Value, &str, String)> = vec![
        (
            "one over-length Region",
            json!([{
                "ipv4Address": "10.0.0.53",
                "dnsLabel": "hub",
                "regionScope": "REGIONAL",
                "regions": [too_long]
            }]),
            "ipAddresses.1.member.regions",
            format!("[{too_long}]"),
        ),
        (
            "two over-length Regions in one list",
            json!([{
                "ipv4Address": "10.0.0.53",
                "dnsLabel": "hub",
                "regionScope": "REGIONAL",
                "regions": [too_long, also_too_long]
            }]),
            "ipAddresses.1.member.regions",
            format!("[{too_long}, {also_too_long}]"),
        ),
        (
            "an over-length Region in the second entry",
            json!([
                {
                    "ipv4Address": "10.0.0.53",
                    "dnsLabel": "hub",
                    "regionScope": "REGIONAL",
                    "regions": [REGION]
                },
                {
                    "ipv4Address": "10.0.0.54",
                    "dnsLabel": "spoke",
                    "regionScope": "REGIONAL",
                    "regions": [too_long]
                }
            ]),
            "ipAddresses.2.member.regions",
            format!("[{too_long}]"),
        ),
    ];

    for (case, ip_addresses, member, quoted) in rows {
        let answer = emulator
            .create_core_network_endpoint(json!({
                "coreNetworkArn":
                    "arn:aws:networkmanager::000000000000:core-network/core-network-0a1b2c3d4e5f6",
                "globalResolverId": "gr-not-in-this-store",
                "ipAddresses": ip_addresses
            }))
            .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.text("message"),
            format!(
                "1 validation error detected: Value '{quoted}' at '{member}' failed to satisfy \
                 constraint: {region_set}"
            ),
            "case {case:?}: expected the clause at the collection member, got {:?}",
            answer.text("message")
        );
    }

    // A Region the element shape's own bound admits is not refused by this stage at all: the
    // request reaches the handler, which answers for the resolver it names.
    let within = emulator
        .create_core_network_endpoint(json!({
            "coreNetworkArn":
                "arn:aws:networkmanager::000000000000:core-network/core-network-0a1b2c3d4e5f6",
            "globalResolverId": "gr-not-in-this-store",
            "ipAddresses": [{
                "ipv4Address": "10.0.0.53",
                "dnsLabel": "hub",
                "regionScope": "REGIONAL",
                "regions": [REGION]
            }]
        }))
        .await;
    assert_eq!(
        within.status, 404,
        "case {:?}: a Region inside the bound reaches the handler, got {} with {}",
        "a Region within the declared bound", within.status, within.body
    );
}

#[tokio::test]
async fn a_credential_scoped_to_another_region_is_refused_before_any_operation_runs() {
    let emulator = Emulator::new();
    let resolver = emulator
        .create_resolver(json!({ "name": "scoped-elsewhere", "regions": [REGION] }))
        .await;
    assert_eq!(
        resolver.status, 200,
        "case {:?}: setup must mint a resolver, got {} with {}",
        "scope setup", resolver.status, resolver.body
    );

    // Rows: the requests a misregioned scope arrives on, spanning what the rule generalises
    // over — a reporting operation, a read of a resource by id, a read of a resource the store
    // DOES hold, and a mutating one — each tried under several Regions, including another
    // partition's.
    // (case, method, path, body)
    let requests: Vec<(&str, &str, String, Option<Value>)> = vec![
        ("a list", "GET", "/global-resolver".to_string(), None),
        (
            "a read of an id the store does not hold",
            "GET",
            "/tokens/at-000000000009".to_string(),
            None,
        ),
        (
            "a read of a resolver the store holds",
            "GET",
            format!("/global-resolver/{}", resolver.text("id")),
            None,
        ),
        (
            "a create",
            "POST",
            "/global-resolver".to_string(),
            Some(json!({ "name": "from-elsewhere", "regions": [REGION] })),
        ),
    ];
    for (case, method, path, body) in &requests {
        for region in ["us-west-2", "us-east-1", "eu-west-1", "us-gov-west-1"] {
            let answer = emulator
                .call_signed_for(region, method, path, body.clone())
                .await;
            let case = format!("{case} scoped to {region}");
            assert_eq!(
                answer.status, 403,
                "case {case:?}: expected the 403 of a scope that addresses another endpoint, \
                 got {} with {}",
                answer.status, answer.body
            );
            assert!(
                answer.error_type.contains("InvalidSignatureException"),
                "case {case:?}: expected an InvalidSignatureException, got {:?} with {}",
                answer.error_type,
                answer.body
            );
            assert_eq!(
                answer.text("message"),
                MISREGIONED_CREDENTIAL,
                "case {case:?}: expected the fixed sentence, got {:?}",
                answer.text("message")
            );
        }
    }

    // The same requests scoped to the Region this endpoint serves reach their own answer: the
    // list is served, the token id the store does not hold is the modelled 404, the resolver it
    // holds is served, and the create mints one.
    for (case, method, path, body) in &requests {
        let answer = emulator
            .call_signed_for(REGION, method, path, body.clone())
            .await;
        assert_ne!(
            answer.status, 403,
            "case {case:?}: a scope naming this endpoint's Region reaches the operation, got {}",
            answer.body
        );
        assert_ne!(
            answer.text("message"),
            MISREGIONED_CREDENTIAL,
            "case {case:?}: expected no scope refusal, got {}",
            answer.body
        );
    }
}
