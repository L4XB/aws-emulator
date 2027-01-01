// SPDX-License-Identifier: CC0-1.0

//! Which CIDR a network migration definition admits, end to end over HTTP.
//!
//! THE RULE UNDER TEST: a `Cidr` member of this API is accepted when the value IS a CIDR
//! block — four dotted decimal octets of at most 255 and a prefix length inside the range the
//! model's own expression admits (16 through 28) — and the `@length` bounds the model declares
//! on it hold (9..18, `smithy_query(query="shape",shape="Cidr")`). The rest of that
//! expression is a documentation bound this wire does not apply: it admits 255 only in the
//! last octet and rejects an octet written with leading zeros, and the recorded wire SERVES
//! such a value, answering the created definition with the CIDR echoed back. Everything else
//! the expression says that the CIDR form also says is still applied, so a value that is no
//! CIDR at all, or one whose prefix length falls outside the admitted range, is still the
//! front end's `BadRequestException`.
//!
//! The rule is about the SHAPE, so it holds wherever a member targeting it travels: the three
//! CIDRs of a target network, in the create and in the update alike, and both CIDRs of a CIDR
//! mapping. The recorded case — an `outboundCidr` of 18 characters, the modelled length
//! maximum, whose octets the expression rejects — is one row of the accepted table.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and an accepted CIDR is read back
//! through `GetNetworkMigrationDefinition`: what the create echoed must be what a later read
//! reports.
//!
//! The harness (`Mgn`, `error_code`, the account constant) is the one
//! `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};

/// The modelled `http.uri` of `CreateNetworkMigrationDefinition`
/// (`smithy_query(query="operation",operation="CreateNetworkMigrationDefinition")`: POST
/// `/network-migration/CreateNetworkMigrationDefinition`, code 201), without the leading
/// slash the harness adds.
const CREATE: &str = "network-migration/CreateNetworkMigrationDefinition";

/// The modelled `http.uri` of `GetNetworkMigrationDefinition`, likewise (code 200).
const GET: &str = "network-migration/GetNetworkMigrationDefinition";

/// The modelled `http.uri` of `UpdateNetworkMigrationDefinition`, likewise (code 200).
const UPDATE: &str = "network-migration/UpdateNetworkMigrationDefinition";

/// The status a create answers (`@http(code: 201)`).
const CREATED: u16 = 201;

/// The code MGN's front end refuses a body that fails model validation with, and the status
/// it carries.
const BAD_REQUEST: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;

/// The strategy `cidrMappings` may be given with, as the member's own documentation states
/// ("CIDR mappings can be provided only when `vpcProvisioningStrategy` is set to
/// `USE_EXISTING`").
const USE_EXISTING: &str = "USE_EXISTING";

/// A `targetS3Configuration` as the model requires it.
fn target_s3() -> Value {
    json!({"s3Bucket": "migration-artifacts", "s3BucketOwner": EMULATOR_ACCOUNT})
}

/// A create request under `name` whose target network carries `network`.
fn definition_with(name: &str, network: Value) -> Value {
    json!({
        "name": name,
        "targetS3Configuration": target_s3(),
        "targetNetwork": network,
    })
}

/// CIDRs this API admits, one row per axis the rule generalises over: which half of the
/// expression the value breaks (an octet past its 254 ceiling, in each of the three leading
/// positions; an octet written with leading zeros), where the value sits in the `@length`
/// range, which prefix length it carries, and values the expression itself admits.
///
/// The bounds and the expression are the model's
/// (`smithy_query(query="shape",shape="Cidr")`: `@length` 9..18, prefix group `1[6-9]|2[0-8]`).
/// The shortest admitted prefix is 16, so the shortest value this API can take is
/// `0.0.0.0/16` at ten characters — one past the length minimum, which no admitted prefix
/// length can reach.
fn admitted_cidrs() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "the recorded case: every octet at 255, at the length maximum of 18",
            "255.255.255.255/28",
        ),
        ("a leading octet of 255", "255.0.0.1/16"),
        ("a second octet of 255", "10.255.0.0/20"),
        ("a third octet of 255", "10.0.255.0/24"),
        ("octets written with leading zeros, at the length maximum", "010.000.000.000/16"),
        ("the shortest value an admitted prefix length allows", "0.0.0.0/16"),
        ("a value the expression itself admits, at the shortest prefix", "10.0.0.0/16"),
        ("a value the expression itself admits, at the longest prefix", "10.0.0.0/28"),
        ("254 leading and 255 trailing, which the expression admits", "254.0.0.255/16"),
    ]
}

/// CIDRs this API refuses, one row per axis: a value that is no CIDR at all, each bound of the
/// admitted prefix range stepped past, an octet past what an octet holds, the wrong number of
/// octets, a missing or non-numeric prefix, and a value past the `@length` maximum.
fn refused_cidrs() -> Vec<(&'static str, &'static str)> {
    vec![
        ("not a CIDR at all", "not-a-cidr"),
        ("a prefix length of /15, one below the admitted range", "10.0.0.0/15"),
        ("a prefix length of /29, one above it", "10.0.0.0/29"),
        ("a prefix length far below the range", "10.0.0.0/8"),
        ("an octet past what an octet holds", "256.0.0.0/16"),
        ("three octets", "10.0.0/16"),
        ("five octets", "10.0.0.0.1/16"),
        ("no prefix at all", "255.0.0.0"),
        ("a prefix that is not a number", "10.0.0.0/ab"),
        ("past the modelled length maximum of 18", "255.255.255.2555/28"),
    ]
}

/// RULE: a CIDR block the modelled expression rejects on its narrower half is SERVED — the
/// create answers 201 with the value echoed back, and a later read of the same definition
/// reports it unchanged — at every member of a target network.
#[tokio::test]
async fn a_cidr_block_outside_the_expression_is_served_and_echoed() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    for (case, cidr) in admitted_cidrs() {
        for member in ["inboundCidr", "outboundCidr", "inspectionCidr"] {
            let name = format!("plan-{member}-{}", case.len());
            let request = definition_with(
                &name,
                json!({"topology": "ISOLATED_VPC", member: cidr}),
            );
            let (status, created) = mgn.call(CREATE, &request).await;
            assert_eq!(
                status, CREATED,
                "case {case:?} at {member}: expected {CREATED}, got {status} with {created:?}"
            );
            assert_eq!(
                created["targetNetwork"][member].as_str(),
                Some(cidr),
                "case {case:?} at {member}: the create must echo the submitted CIDR, got {:?}",
                created["targetNetwork"][member]
            );

            let id = created["networkMigrationDefinitionID"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?} at {member}: no id in {created:?}"));
            let (status, read) = mgn
                .call(GET, &json!({"networkMigrationDefinitionID": id}))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?} at {member}: the read expected 200, got {status} with {read:?}"
            );
            assert_eq!(
                read["targetNetwork"][member].as_str(),
                Some(cidr),
                "case {case:?} at {member}: the read must report the stored CIDR, got {:?}",
                read["targetNetwork"][member]
            );
        }
    }
}

/// RULE: the same holds for a CIDR MAPPING's two members, which target the same shape.
#[tokio::test]
async fn a_cidr_mapping_takes_the_same_blocks() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    for (case, cidr) in admitted_cidrs() {
        for member in ["originalCidr", "updatedCidr"] {
            let mut mapping = json!({"originalCidr": "10.0.0.0/16", "updatedCidr": "10.1.0.0/16"});
            mapping[member] = json!(cidr);
            let mut request = definition_with(
                &format!("mapping-{member}-{}", case.len()),
                json!({"topology": "HUB_AND_SPOKE"}),
            );
            request["vpcProvisioningStrategy"] = json!(USE_EXISTING);
            request["cidrMappings"] = json!([mapping]);

            let (status, created) = mgn.call(CREATE, &request).await;
            assert_eq!(
                status, CREATED,
                "case {case:?} at {member}: expected {CREATED}, got {status} with {created:?}"
            );
            assert_eq!(
                created["cidrMappings"][0][member].as_str(),
                Some(cidr),
                "case {case:?} at {member}: the create must echo the submitted CIDR, got {:?}",
                created["cidrMappings"][0][member]
            );
        }
    }
}

/// RULE: an UPDATE takes the same blocks, and the definition reads back under the value it
/// was updated to.
#[tokio::test]
async fn an_update_takes_the_same_blocks() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let (status, created) = mgn
        .call(
            CREATE,
            &definition_with("updated-plan", json!({"topology": "ISOLATED_VPC"})),
        )
        .await;
    assert_eq!(
        status, CREATED,
        "the definition to update expected {CREATED}, got {status} with {created:?}"
    );
    let id = created["networkMigrationDefinitionID"]
        .as_str()
        .unwrap_or_else(|| panic!("no id in {created:?}"))
        .to_string();

    for (case, cidr) in admitted_cidrs() {
        let request = json!({
            "networkMigrationDefinitionID": id,
            "targetNetwork": {"topology": "ISOLATED_VPC", "inboundCidr": cidr},
        });
        let (status, updated) = mgn.call(UPDATE, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the update expected 200, got {status} with {updated:?}"
        );
        assert_eq!(
            updated["targetNetwork"]["inboundCidr"].as_str(),
            Some(cidr),
            "case {case:?}: the update must report the submitted CIDR, got {:?}",
            updated["targetNetwork"]["inboundCidr"]
        );

        let (status, read) = mgn
            .call(GET, &json!({"networkMigrationDefinitionID": id}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read expected 200, got {status} with {read:?}"
        );
        assert_eq!(
            read["targetNetwork"]["inboundCidr"].as_str(),
            Some(cidr),
            "case {case:?}: the read must report the updated CIDR, got {:?}",
            read["targetNetwork"]["inboundCidr"]
        );
    }
}

/// RULE: a value that is not a CIDR block this API admits is still refused by the front end,
/// at every member targeting the shape and in the create and the update alike — and the
/// refused request creates nothing.
#[tokio::test]
async fn a_value_that_is_no_admitted_cidr_block_is_still_refused() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let (status, created) = mgn
        .call(
            CREATE,
            &definition_with("refusal-plan", json!({"topology": "ISOLATED_VPC"})),
        )
        .await;
    assert_eq!(
        status, CREATED,
        "the definition to update expected {CREATED}, got {status} with {created:?}"
    );
    let id = created["networkMigrationDefinitionID"]
        .as_str()
        .unwrap_or_else(|| panic!("no id in {created:?}"))
        .to_string();

    for (case, cidr) in refused_cidrs() {
        for member in ["inboundCidr", "outboundCidr", "inspectionCidr"] {
            let request = definition_with(
                &format!("refused-{member}"),
                json!({"topology": "ISOLATED_VPC", member: cidr}),
            );
            let (status, answer) = mgn.call(CREATE, &request).await;
            assert_eq!(
                (status, error_code(&answer)),
                (BAD_REQUEST_STATUS, BAD_REQUEST),
                "case {case:?} at {member}: expected {BAD_REQUEST_STATUS} {BAD_REQUEST}, got \
                 {status} with {answer:?}"
            );
        }

        let update = json!({
            "networkMigrationDefinitionID": id,
            "targetNetwork": {"topology": "ISOLATED_VPC", "inboundCidr": cidr},
        });
        let (status, answer) = mgn.call(UPDATE, &update).await;
        assert_eq!(
            (status, error_code(&answer)),
            (BAD_REQUEST_STATUS, BAD_REQUEST),
            "case {case:?} on the update: expected {BAD_REQUEST_STATUS} {BAD_REQUEST}, got \
             {status} with {answer:?}"
        );
    }

    // Nothing the refusals named was created: the one definition of this account is still the
    // one created above, under the CIDR it was created with.
    let (status, read) = mgn
        .call(GET, &json!({"networkMigrationDefinitionID": id}))
        .await;
    assert_eq!(
        status, 200,
        "the definition must still read back, got {status} with {read:?}"
    );
    assert_eq!(
        read["targetNetwork"]["inboundCidr"],
        Value::Null,
        "a refused update must not have stored an inboundCidr, got {:?}",
        read["targetNetwork"]["inboundCidr"]
    );
}

/// RULE: a request carrying an admitted CIDR BESIDE a requirement this service does apply is
/// refused — serving past the expression is the expression's exception and nothing wider.
#[tokio::test]
async fn an_admitted_cidr_beside_another_broken_requirement_is_refused() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    // (case, the request) — each carries a CIDR the expression rejects and the wire admits,
    // plus one other value outside the model.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a topology outside the modelled value set",
            definition_with(
                "beside-a-bad-topology",
                json!({"topology": "ISOLATED", "inboundCidr": "255.0.0.1/16"}),
            ),
        ),
        (
            "a name outside its pattern",
            definition_with(
                " beside-a-bad-name",
                json!({"topology": "ISOLATED_VPC", "inboundCidr": "255.0.0.1/16"}),
            ),
        ),
        (
            "another CIDR of the same network past the length maximum",
            definition_with(
                "beside-a-long-cidr",
                json!({
                    "topology": "ISOLATED_VPC",
                    "inboundCidr": "255.0.0.1/16",
                    "outboundCidr": "255.255.255.2555/28",
                }),
            ),
        ),
    ];

    for (case, request) in rows {
        let (status, answer) = mgn.call(CREATE, &request).await;
        assert_eq!(
            (status, error_code(&answer)),
            (BAD_REQUEST_STATUS, BAD_REQUEST),
            "case {case:?}: expected {BAD_REQUEST_STATUS} {BAD_REQUEST}, got {status} with \
             {answer:?}"
        );
    }
}
