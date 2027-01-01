// SPDX-License-Identifier: CC0-1.0

//! What an explicit `Deny` in a domain's own access policy does to a signed data-plane
//! request whose principal a BROAD identity grant allows.
//!
//! RULE: within one account a request is served only when some policy in force allows the
//! action on the resource it addresses and NONE denies it, so an explicit `Deny` in the
//! resource's own resource-based policy refuses the request — `403`, with the sentence AWS
//! words such a refusal with — whatever the principal's identity-based policies allow, and a
//! `Deny` that does not reach the request leaves the identity grant deciding and the request
//! is served.
//!
//! The rows differ along every dimension the rule generalises over:
//!
//! * HOW the `Deny` names the action — exactly the one the request's method asks for, a list
//!   of actions, a wildcarded family, and every data-plane action at once;
//! * WHICH principal it names — the role by ARN, and every principal (`"*"`);
//! * WHAT resource it covers — every path of the domain, and one index of it, which is the
//!   row where the `Deny` does NOT reach the request;
//! * the METHOD the request carries, which is where the `es:ESHttp*` action comes from.
//!
//! Each row is judged on BOTH sides of the decision: what the attempt is answered, and what a
//! later read of the same document path reports — a write the `Deny` refused must leave
//! nothing behind. The second test pins the one CHANGE: with the identity grant untouched,
//! replacing the access policy with a plain `Allow` of the data-plane actions makes the
//! identical request serve and the document read back with its exact source, so the refusal is
//! attributable to the policy and to nothing else.
//!
//! Every case drives the real wire path — an HTTP request through the multi-service router
//! into the mounted service — and every data-plane request is sent to the address the control
//! plane PUBLISHED for the domain, dialled exactly as a client dials it. The harness comes
//! from [`super::domain_lifecycle`] and the session, grant and published-address helpers from
//! [`super::published_domain_address`], beside the refusal clauses
//! [`super::data_plane_iam_authorization`] reads; this suite adds no second copy of any of
//! them.

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Answer, Emulator, REGION};
use super::published_domain_address::{
    at_address, given_role_policy, given_session, published_endpoint, refusal_message, role_arn,
    session_arn,
};

/// The role whose broad identity grant every row's `Deny` has to win over, the session name
/// its credential carries and that credential's access key id.
const WRITER_ROLE: &str = "deny-rule-writer";
const WRITER_SESSION: &str = "writer";
const WRITER_KEY: &str = "ASIAEXAMPLEDENYRULE1";

/// The broad identity-based grant the role carries throughout: every data-plane action of
/// this service, on every path of every domain of this account.
fn broad_identity_grant() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": "es:ESHttp*",
            "Resource": format!("arn:aws:es:{REGION}:{}:domain/*", ::engine::emulator_account_id()),
        }],
    })
}

/// A domain's own ARN, which is what an access-policy statement scopes to its paths under.
fn domain_arn(domain: &str) -> String {
    format!(
        "arn:aws:es:{REGION}:{}:domain/{domain}",
        ::engine::emulator_account_id()
    )
}

/// One domain whose access policy carries an explicit `Deny`, the request made against it, and
/// the two answers the rule fixes.
struct DenyRow {
    case: &'static str,
    /// The domain this row's policy is attached to; each row needs its own, because the policy
    /// IS the input under test.
    domain: &'static str,
    /// The `Action` element of the `Deny` statement.
    deny_action: Value,
    /// What the `Deny` statement's `Resource` covers, as the suffix appended to the domain's
    /// own ARN.
    deny_resource: &'static str,
    /// Whether the `Deny` names every principal (`"*"`) rather than the role by its ARN.
    deny_every_principal: bool,
    method: &'static str,
    index: &'static str,
    document_id: &'static str,
    /// The `es:ESHttp*` action the method asks for, which a refusal's sentence names.
    action: &'static str,
    /// The status the attempt itself is answered with.
    attempted: u16,
    /// The status a later `GET` of the same document path answers.
    readback: u16,
}

/// The table: the `Deny`'s action element, the principal it names, the resource it covers and
/// the method the request carries all differ, so no answer below can come from a case keyed to
/// one shape of input.
fn deny_rows() -> Vec<DenyRow> {
    vec![
        DenyRow {
            case: "a deny of exactly the action the request's method asks for",
            domain: "deny-exact-write",
            deny_action: json!("es:ESHttpPut"),
            deny_resource: "/*",
            deny_every_principal: false,
            method: "PUT",
            index: "catalog",
            document_id: "blocked",
            action: "es:ESHttpPut",
            attempted: 403,
            readback: 404,
        },
        DenyRow {
            case: "a deny naming a list of actions, one of which the request asks for",
            domain: "deny-listed-actions",
            deny_action: json!(["es:ESHttpPost", "es:ESHttpDelete"]),
            deny_resource: "/*",
            deny_every_principal: false,
            method: "POST",
            index: "orders-2026",
            document_id: "order-42",
            action: "es:ESHttpPost",
            attempted: 403,
            readback: 404,
        },
        DenyRow {
            case: "a deny of a wildcarded action family covering the request's action",
            domain: "deny-action-family",
            deny_action: json!("es:ESHttpP*"),
            deny_resource: "/*",
            deny_every_principal: false,
            method: "PUT",
            index: "logs.app",
            document_id: "9f0c1e42",
            action: "es:ESHttpPut",
            attempted: 403,
            readback: 404,
        },
        DenyRow {
            case: "a deny of every data-plane action, which refuses the read as well",
            domain: "deny-every-action",
            deny_action: json!("es:ESHttp*"),
            deny_resource: "/*",
            deny_every_principal: false,
            method: "DELETE",
            index: "profiles",
            document_id: "user_7",
            action: "es:ESHttpDelete",
            attempted: 403,
            readback: 403,
        },
        DenyRow {
            case: "a deny naming every principal rather than the role by its ARN",
            domain: "deny-every-principal",
            deny_action: json!("es:ESHttpPut"),
            deny_resource: "/*",
            deny_every_principal: true,
            method: "PUT",
            index: "catalog",
            document_id: "anyone",
            action: "es:ESHttpPut",
            attempted: 403,
            readback: 404,
        },
        DenyRow {
            case: "a deny covering another index only, which leaves the identity grant deciding",
            domain: "deny-other-index",
            deny_action: json!("es:ESHttpPut"),
            deny_resource: "/ledger*",
            deny_every_principal: false,
            method: "PUT",
            index: "catalog",
            document_id: "served",
            action: "es:ESHttpPut",
            attempted: 201,
            readback: 200,
        },
    ]
}

/// The document every row writes, named after the row so no two rows can be confused for one
/// another.
fn row_document(row: &DenyRow) -> Value {
    json!({ "case": row.case, "v": 1 })
}

/// The access policy a row's domain carries: an `Allow` of the read action for the role, so a
/// refused write can be shown to have left nothing behind, and the row's own explicit `Deny`.
fn row_access_policy(row: &DenyRow) -> String {
    let arn = domain_arn(row.domain);
    let role = role_arn(WRITER_ROLE);
    let denied_principal = if row.deny_every_principal {
        json!("*")
    } else {
        json!(role)
    };
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Principal": { "AWS": role },
                "Action": "es:ESHttpGet",
                "Resource": format!("{arn}/*"),
            },
            {
                "Effect": "Deny",
                "Principal": { "AWS": denied_principal },
                "Action": row.deny_action.clone(),
                "Resource": format!("{arn}{}", row.deny_resource),
            },
        ],
    })
    .to_string()
}

/// An access policy that plainly ALLOWS the role every data-plane action on the domain —
/// nothing denied.
fn plain_allow_policy(domain: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": role_arn(WRITER_ROLE) },
            "Action": "es:ESHttp*",
            "Resource": format!("{}/*", domain_arn(domain)),
        }],
    })
    .to_string()
}

/// A `CreateDomain` body for `domain` carrying `policy` as its access policy.
fn create_body(domain: &str, policy: &str) -> Value {
    json!({
        "DomainName": domain,
        "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        "DomainEndpointOptions": { "EnforceHTTPS": true },
        "AccessPolicies": policy,
    })
}

/// Seed the session every request here signs as, and the broad identity grant its role
/// carries.
fn given_writer(emulator: &Emulator) {
    given_session(emulator, WRITER_ROLE, WRITER_SESSION, WRITER_KEY);
    given_role_policy(emulator, WRITER_ROLE, broad_identity_grant());
}

/// Assert `answered` is the refusal an explicit resource-policy `Deny` produces: `403` and
/// AWS's own sentence for that rule — the principal that signed, the action the request's
/// method asked for, and which of IAM's rules refused.
fn assert_resource_deny(answered: &Answer, action: &str, case: &str) {
    assert_eq!(
        answered.status, 403,
        "case {case:?}: expected HTTP 403 from the explicit deny, got {} with {:?}",
        answered.status, answered.body
    );
    let expected = format!(
        "User: {} is not authorized to perform: {action} with an explicit deny in a \
         resource-based policy",
        session_arn(WRITER_ROLE, WRITER_SESSION)
    );
    assert_eq!(
        refusal_message(answered),
        expected,
        "case {case:?}: expected AWS's own sentence for an explicit deny in a resource-based \
         policy, got {:?}",
        answered.body
    );
}

/// RULE: an explicit `Deny` in the domain's own access policy refuses a signed data-plane
/// request `403` however broadly the principal's identity policies allow it, and the write it
/// refused leaves nothing behind; a `Deny` that does not reach the request leaves the identity
/// grant deciding, and the request is served.
#[tokio::test]
async fn an_explicit_deny_in_the_access_policy_beats_the_identity_grant() {
    let emulator = Emulator::new();
    let rows = deny_rows();
    given_writer(&emulator);
    // Every domain is created before any is polled, so the provisioning the clock owes falls
    // due for all of them over one span rather than one span each.
    for row in &rows {
        let created = emulator.create(create_body(row.domain, &row_access_policy(row))).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
    }

    for row in &rows {
        let case = row.case;
        // The wait is for the CONDITION a client polls for — the domain reporting itself
        // created with nothing in flight — never for a stretch of time.
        settled_domain(&emulator, row.domain).await;
        let address = published_endpoint(&emulator, row.domain, case).await;
        let path = format!("/{}/_doc/{}", row.index, row.document_id);
        let body = (row.method != "DELETE").then(|| row_document(row));
        let answered = at_address(&emulator, &address, WRITER_KEY, row.method, &path, body).await;
        if row.attempted == 403 {
            assert_resource_deny(&answered, row.action, case);
        } else {
            assert_eq!(
                (answered.status, answered.body["result"].as_str()),
                (row.attempted, Some("created")),
                "case {case:?}: expected the request the deny does not reach to be indexed, got \
                 {} with {:?}",
                answered.status,
                answered.body
            );
        }

        // THE OTHER SIDE of the decision: what the document path holds afterwards. A write the
        // deny refused left nothing, and a deny that covers the read refuses that too.
        let read = at_address(&emulator, &address, WRITER_KEY, "GET", &path, None).await;
        assert_eq!(
            read.status, row.readback,
            "case {case:?}: expected HTTP {} reading the document path back, got {} with {:?}",
            row.readback, read.status, read.body
        );
        match row.readback {
            403 => assert_resource_deny(&read, "es:ESHttpGet", case),
            404 => assert_ne!(
                read.body["found"].as_bool(),
                Some(true),
                "case {case:?}: the refused write must have left no document, got {:?}",
                read.body
            ),
            _ => assert_eq!(
                (read.body["found"].as_bool(), &read.body["_source"]),
                (Some(true), &row_document(row)),
                "case {case:?}: expected the served write to read back as stored, got {:?}",
                read.body
            ),
        }
    }
}

/// RULE, from the other direction: the refusal is attributable to the explicit `Deny` and to
/// nothing else — with the identity grant untouched, replacing the access policy with a plain
/// `Allow` of the data-plane actions makes the identical request serve, and the document reads
/// back with its exact source.
#[tokio::test]
async fn replacing_the_deny_with_an_allow_serves_the_identical_request() {
    let emulator = Emulator::new();
    let domain = "deny-then-allow";
    given_writer(&emulator);
    let denied = DenyRow {
        case: "the write the access policy denies",
        domain,
        deny_action: json!("es:ESHttpPut"),
        deny_resource: "/*",
        deny_every_principal: false,
        method: "PUT",
        index: "catalog",
        document_id: "blocked",
        action: "es:ESHttpPut",
        attempted: 403,
        readback: 404,
    };
    let created = emulator
        .create(create_body(domain, &row_access_policy(&denied)))
        .await;
    assert_eq!(
        created.status, 200,
        "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
        denied.case, created.status, created.body
    );
    settled_domain(&emulator, domain).await;
    let address = published_endpoint(&emulator, domain, denied.case).await;
    let path = format!("/{}/_doc/{}", denied.index, denied.document_id);
    let document = row_document(&denied);

    let refused = at_address(
        &emulator,
        &address,
        WRITER_KEY,
        "PUT",
        &path,
        Some(document.clone()),
    )
    .await;
    assert_resource_deny(&refused, "es:ESHttpPut", denied.case);
    let absent = at_address(&emulator, &address, WRITER_KEY, "GET", &path, None).await;
    assert_eq!(
        absent.status, 404,
        "case {:?}: expected the denied write to have left no document, got {} with {:?}",
        denied.case, absent.status, absent.body
    );

    // THE ONE CHANGE: the access policy is replaced with a plain allow. The role's identity
    // grant, the domain and the request are untouched.
    let updated = emulator
        .update_config(domain, json!({ "AccessPolicies": plain_allow_policy(domain) }))
        .await;
    assert_eq!(
        updated.status, 200,
        "case \"the policy loosened\": expected 200 from UpdateDomainConfig, got {} with {:?}",
        updated.status, updated.body
    );
    let after = published_endpoint(&emulator, domain, "after the policy is loosened").await;
    assert_eq!(
        after, address,
        "case \"after the policy is loosened\": replacing an access policy must not move the \
         address the domain publishes, got {after:?}"
    );

    let served = at_address(
        &emulator,
        &after,
        WRITER_KEY,
        "PUT",
        &path,
        Some(document.clone()),
    )
    .await;
    assert_eq!(
        (served.status, served.body["result"].as_str()),
        (201, Some("created")),
        "case \"the identical write once the policy allows it\": expected the cluster to index \
         it, got {} with {:?}",
        served.status,
        served.body
    );
    let present = at_address(&emulator, &after, WRITER_KEY, "GET", &path, None).await;
    assert_eq!(
        (
            present.status,
            present.body["found"].as_bool(),
            &present.body["_source"]
        ),
        (200, Some(true), &document),
        "case \"the identical write once the policy allows it\": expected the document to read \
         back with its exact source, got {:?}",
        present.body
    );
}
