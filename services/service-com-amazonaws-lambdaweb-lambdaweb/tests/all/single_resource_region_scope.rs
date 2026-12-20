// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH Region an operation that addresses ONE stored web
//! function acts in.
//!
//! A web function is a REGIONAL resource: the create mints its ARN in the Region the
//! call was signed for, and that Region is part of the resource's identity. So every
//! operation that addresses a single function — its readers, its writers, its deletes
//! and the operations on its sub-resources (revisions, endpoints, tags, the
//! resource-based policy) — resolves it among the functions of the Region THAT call
//! was signed for, and a function of another Region is reported absent. Where the
//! request addresses it by ARN, the Region and the 12-digit account the ARN itself
//! names are part of that identity too.
//!
//! The sibling suite `list_web_functions_region_scope` pins the same partition for the
//! operations that report on the account's functions as a SET; this one pins it for the
//! single-resource surface, which is where a cross-Region call would otherwise report,
//! mutate or DELETE a record the asking Region holds none of.
//!
//! Every assertion goes over the wire through the same [`Emulator`] harness the
//! `web_function_lifecycle` suite uses: a request is built, dispatched through the
//! production router, and only the HTTP status, the `x-amzn-errortype` header and the
//! JSON body are inspected. The tests are tables: the rows differ along which operation
//! carries the call, which Region signed it, the FORM the function was addressed by (the
//! bare name or the ARN) and, for the ARN form, which field of the ARN names another
//! resource (its Region, its account).

use serde_json::{json, Value};

use super::absent_function_message::absent_function_message;
use super::web_function_lifecycle::{
    build_config, expected_arn, percent_encoded, role_arn, Emulator, Reply,
};

/// The Region the suite's function is created in: the one its stored ARN names, and so
/// the only Region that holds it.
const HOME: &str = "us-east-1";

/// The Regions a call is signed for that are NOT the function's own. The rule
/// generalises over which Region signs the call, so the rows differ along the Region's
/// form: the usual two-word label, a three-word one, and a three-word label of another
/// partition.
const ELSEWHERE: [&str; 3] = ["eu-west-1", "ap-southeast-2", "us-gov-west-1"];

/// A 12-digit account id that is not the emulator's own, for the rows whose axis is the
/// ACCOUNT segment of an ARN (`resourceArn` is patterned `…:\d{12}:web-function/…`).
const ANOTHER_ACCOUNT: &str = "222233334444";

/// The function every table addresses.
const FUNCTION: &str = "scoped-fn";

/// Its one endpoint.
const ENDPOINT: &str = "prod";

/// The one tag it is created with: the key, and the value a reader has to report back.
const TAG_KEY: &str = "env";
const TAG_VALUE: &str = "prod";

/// A resource-based policy document the policy grammar accepts: the put judges the
/// document before it resolves the function, so a row whose axis is the Region has to
/// carry one the grammar admits.
fn well_formed_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": "111122223333" },
            "Action": "lambda:InvokeFunction",
        }],
    })
    .to_string()
}

/// The ARN of the web function `name` in `region` under `account` — the shape the
/// resource-policy and tag operations address a function by, with its account segment
/// free so a row can name another one.
fn arn_under(region: &str, account: &str, name: &str) -> String {
    format!("arn:aws:lambda:{region}:{account}:web-function/{name}")
}

/// What one seeded web function is addressed by, and what its sub-resources are.
struct Seeded {
    /// The function's own stored ARN, as the create reported it.
    arn: String,
    /// Its one revision.
    revision_id: String,
    /// The generation of its resource-based policy, which a put that went through
    /// would replace and a delete that went through would remove.
    policy_revision_id: String,
}

/// Create the web function `name` in `region` with one revision, one endpoint, one tag
/// and a resource-based policy, so every operation of the single-resource surface has a
/// resource of its own to address.
async fn seed(emulator: &Emulator, region: &str, name: &str) -> Seeded {
    let created = emulator
        .send(
            "PUT",
            "/web-functions",
            region,
            Some(json!({
                "functionName": name,
                "tags": { "env": TAG_VALUE },
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
                    "serviceConfig": { "executionRoleArn": role_arn(name) },
                },
                "endpointConfig": {
                    "endpointName": ENDPOINT,
                    "endpointType": "HomeRegion",
                    "authType": "IamAuth",
                },
            })),
        )
        .await;
    assert_eq!(
        created.status, 202,
        "case {name} in {region}: CreateWebFunction expected 202, got {} with {:?}",
        created.status, created.body
    );
    let arn = created.string("functionArn").unwrap_or_else(|| {
        panic!(
            "case {name} in {region}: the create reports a functionArn, got {:?}",
            created.body
        )
    });
    let revision_id = created
        .field("revision")
        .and_then(|revision| revision.get("revisionId"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!(
                "case {name} in {region}: the create reports its revision, got {:?}",
                created.body
            )
        });

    let attached = emulator
        .send(
            "PUT",
            &format!("/resource-policy/{}", percent_encoded(&arn)),
            region,
            Some(json!({ "Policy": well_formed_policy() })),
        )
        .await;
    assert_eq!(
        attached.status, 200,
        "case {name} in {region}: PutResourcePolicy expected 200, got {} with {:?}",
        attached.status, attached.body
    );
    let policy_revision_id = attached.string("RevisionId").unwrap_or_else(|| {
        panic!(
            "case {name} in {region}: the put reports a RevisionId, got {:?}",
            attached.body
        )
    });

    Seeded {
        arn,
        revision_id,
        policy_revision_id,
    }
}

/// One call that addresses a single stored resource of a web function.
struct Call {
    operation: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// What the service answers when the Region the call acts in holds no such
    /// function: the modelled 404 for every operation that has to RESOLVE one, and the
    /// idempotent 204 for `DeleteWebFunction`, whose end state — the named function is
    /// not to exist — a Region that never held it already satisfies.
    absent_status: u16,
}

/// Every operation that addresses the function by its `functionName` member, which
/// takes either the bare name or the function ARN, acting on the function `identifier`
/// names and on the revision `revision_id`.
fn calls_addressed_by_name_or_arn(identifier: &str, revision_id: &str) -> Vec<Call> {
    let id = percent_encoded(identifier);
    let revision = percent_encoded(revision_id);
    let revision_body = json!({
        "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
        "serviceConfig": { "executionRoleArn": role_arn(FUNCTION) },
    });
    vec![
        Call {
            operation: "GetWebFunction",
            method: "GET",
            path: format!("/web-functions/{id}"),
            body: None,
            absent_status: 404,
        },
        Call {
            operation: "ListWebFunctionRevisions",
            method: "POST",
            path: format!("/web-functions/{id}/list-revisions"),
            body: Some(json!({ "maxResults": 50 })),
            absent_status: 404,
        },
        Call {
            operation: "GetWebFunctionRevision",
            method: "GET",
            path: format!("/web-functions/{id}/revisions/{revision}"),
            body: None,
            absent_status: 404,
        },
        Call {
            operation: "ListWebFunctionEndpoints",
            method: "POST",
            path: format!("/web-functions/{id}/list-endpoints"),
            body: Some(json!({ "maxResults": 50 })),
            absent_status: 404,
        },
        Call {
            operation: "GetWebFunctionEndpoint",
            method: "GET",
            path: format!("/web-functions/{id}/endpoints/{ENDPOINT}"),
            body: None,
            absent_status: 404,
        },
        Call {
            operation: "CreateWebFunctionRevision",
            method: "POST",
            path: format!("/web-functions/{id}/revisions"),
            body: Some(revision_body),
            absent_status: 404,
        },
        Call {
            operation: "CreateWebFunctionEndpoint",
            method: "PUT",
            path: format!("/web-functions/{id}/endpoints"),
            body: Some(json!({
                "endpointName": "second",
                "endpointType": "HomeRegion",
                "authType": "IamAuth",
            })),
            absent_status: 404,
        },
        Call {
            operation: "UpdateWebFunctionEndpoint",
            method: "PATCH",
            path: format!("/web-functions/{id}/endpoints/{ENDPOINT}"),
            body: Some(json!({ "authType": "ApplicationManaged" })),
            absent_status: 404,
        },
        Call {
            operation: "DeleteWebFunctionRevision",
            method: "DELETE",
            path: format!("/web-functions/{id}/revisions/{revision}"),
            body: None,
            absent_status: 404,
        },
        Call {
            operation: "DeleteWebFunctionEndpoint",
            method: "DELETE",
            path: format!("/web-functions/{id}/endpoints/{ENDPOINT}"),
            body: None,
            absent_status: 404,
        },
        Call {
            operation: "DeleteWebFunction",
            method: "DELETE",
            path: format!("/web-functions/{id}"),
            body: None,
            absent_status: 204,
        },
    ]
}

/// Every operation that addresses the function by an ARN alone — its tags and its
/// resource-based policy, whose members are patterned `…:\d{12}:web-function/…` and so
/// admit no bare name.
fn calls_addressed_by_arn(arn: &str) -> Vec<Call> {
    let id = percent_encoded(arn);
    vec![
        Call {
            operation: "ListTags",
            method: "GET",
            path: format!("/tags/{id}"),
            body: None,
            absent_status: 404,
        },
        Call {
            operation: "TagResource",
            method: "POST",
            path: format!("/tags/{id}"),
            body: Some(json!({ "Tags": { "added-by-another-region": "1" } })),
            absent_status: 404,
        },
        Call {
            operation: "UntagResource",
            method: "DELETE",
            path: format!("/tags/{id}?tagKeys={TAG_KEY}"),
            body: None,
            absent_status: 404,
        },
        Call {
            operation: "GetResourcePolicy",
            method: "GET",
            path: format!("/resource-policy/{id}"),
            body: None,
            absent_status: 404,
        },
        Call {
            operation: "PutResourcePolicy",
            method: "PUT",
            path: format!("/resource-policy/{id}"),
            body: Some(json!({ "Policy": well_formed_policy() })),
            absent_status: 404,
        },
        Call {
            operation: "DeleteResourcePolicy",
            method: "DELETE",
            path: format!("/resource-policy/{id}"),
            body: None,
            absent_status: 404,
        },
    ]
}

/// Assert `reply` is what a call signed for `region` that reached no function of that
/// Region earns: the operation's own idempotent success where it has one, and otherwise
/// the modelled `ResourceNotFoundException` naming the function by its ARN.
fn assert_reached_nothing(case: &str, call: &Call, region: &str, identifier: &str, reply: &Reply) {
    assert_eq!(
        reply.status, call.absent_status,
        "case {case}: expected HTTP {}, got {} with {:?}",
        call.absent_status, reply.status, reply.body
    );
    if call.absent_status != 404 {
        assert_eq!(
            reply.error(),
            "",
            "case {case}: expected no error shape, got {:?}",
            reply.error()
        );
        return;
    }
    assert_eq!(
        reply.error(),
        "ResourceNotFoundException",
        "case {case}: expected ResourceNotFoundException, got {:?}",
        reply.body
    );
    let expected = absent_function_message(region, identifier);
    assert_eq!(
        reply.string("message").as_deref(),
        Some(expected.as_str()),
        "case {case}: expected the message {expected:?}, got {:?}",
        reply.body
    );
}

/// Assert the seeded function of `region` is exactly as [`seed`] left it: its ARN, its
/// one revision, its one endpoint with the authorization type it was created with, its
/// one tag and the generation of its resource-based policy.
///
/// This is what says a call that answered "no such function" really touched nothing,
/// rather than reporting an absence after a write.
async fn assert_intact(case: &str, emulator: &Emulator, region: &str, seeded: &Seeded) {
    let read = emulator
        .send("GET", &format!("/web-functions/{FUNCTION}"), region, None)
        .await;
    assert_eq!(
        read.status, 200,
        "case {case}: the function of {region} must survive, got {} with {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.string("functionArn").as_deref(),
        Some(seeded.arn.as_str()),
        "case {case}: expected the stored ARN {:?}, got {:?}",
        seeded.arn,
        read.body
    );

    let revisions = emulator
        .send(
            "POST",
            &format!("/web-functions/{FUNCTION}/list-revisions"),
            region,
            Some(json!({ "maxResults": 50 })),
        )
        .await;
    let listed: Vec<String> = revisions
        .field("revisions")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("revisionId").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        listed,
        vec![seeded.revision_id.clone()],
        "case {case}: expected the one seeded revision, got {listed:?}"
    );

    let endpoints = emulator
        .send(
            "POST",
            &format!("/web-functions/{FUNCTION}/list-endpoints"),
            region,
            Some(json!({ "maxResults": 50 })),
        )
        .await;
    let names: Vec<String> = endpoints
        .field("endpoints")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("endpointName").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        names,
        vec![ENDPOINT.to_string()],
        "case {case}: expected the one seeded endpoint, got {names:?}"
    );

    let endpoint = emulator
        .send(
            "GET",
            &format!("/web-functions/{FUNCTION}/endpoints/{ENDPOINT}"),
            region,
            None,
        )
        .await;
    assert_eq!(
        endpoint.string("authType").as_deref(),
        Some("IamAuth"),
        "case {case}: expected the authType the seed created, got {:?}",
        endpoint.body
    );

    let tags = emulator
        .send(
            "GET",
            &format!("/tags/{}", percent_encoded(&seeded.arn)),
            region,
            None,
        )
        .await;
    assert_eq!(
        tags.field("Tags"),
        Some(&json!({ TAG_KEY: TAG_VALUE })),
        "case {case}: expected the one seeded tag, got {:?}",
        tags.body
    );

    let policy = emulator
        .send(
            "GET",
            &format!("/resource-policy/{}", percent_encoded(&seeded.arn)),
            region,
            None,
        )
        .await;
    assert_eq!(
        policy.string("RevisionId").as_deref(),
        Some(seeded.policy_revision_id.as_str()),
        "case {case}: expected the policy generation the seed attached, got {:?}",
        policy.body
    );
}

#[tokio::test]
async fn a_call_signed_for_another_region_reaches_no_function_of_this_one() {
    // RULE: an operation that addresses one web function resolves it among the
    // functions of the Region the call was signed for, so a call signed for a Region
    // that holds no function of that name reaches none — it reports nothing of the
    // record another Region holds, and writes nothing to it.
    let emulator = Emulator::new();
    let seeded = seed(&emulator, HOME, FUNCTION).await;

    for region in ELSEWHERE {
        for (form, identifier) in [
            ("the name", FUNCTION.to_string()),
            ("the ARN", seeded.arn.clone()),
        ] {
            for call in calls_addressed_by_name_or_arn(&identifier, &seeded.revision_id) {
                let reply = emulator
                    .send(call.method, &call.path, region, call.body.clone())
                    .await;
                let case = format!(
                    "{}, signed for {region}, addressed by {form} ({identifier})",
                    call.operation
                );
                assert_reached_nothing(&case, &call, region, &identifier, &reply);
            }
        }
        for call in calls_addressed_by_arn(&seeded.arn) {
            let reply = emulator
                .send(call.method, &call.path, region, call.body.clone())
                .await;
            let case = format!(
                "{}, signed for {region}, addressed by the ARN ({})",
                call.operation, seeded.arn
            );
            assert_reached_nothing(&case, &call, region, &seeded.arn, &reply);
        }

        // After every call of that Region: the record its own Region holds is exactly
        // as it was, including the DELETE that answered its idempotent success.
        assert_intact(
            &format!("after the calls signed for {region}"),
            &emulator,
            HOME,
            &seeded,
        )
        .await;
    }
}

#[tokio::test]
async fn an_arn_naming_another_region_or_account_reaches_no_function() {
    // RULE: an ARN states the Region and the 12-digit account of the resource it names,
    // so both are part of the identity it addresses: an ARN naming another Region or
    // another account names no function the call can reach, whichever Region signed it.
    let emulator = Emulator::new();
    let seeded = seed(&emulator, HOME, FUNCTION).await;

    // The rows differ along which FIELD of the ARN names another resource: its Region
    // (three Region forms) and its account.
    let mut rows: Vec<(String, String)> = ELSEWHERE
        .iter()
        .map(|region| {
            (
                format!("an ARN naming the Region {region}"),
                expected_arn(region, FUNCTION),
            )
        })
        .collect();
    rows.push((
        "an ARN naming another account".to_string(),
        arn_under(HOME, ANOTHER_ACCOUNT, FUNCTION),
    ));

    for (row, identifier) in &rows {
        for call in calls_addressed_by_name_or_arn(identifier, &seeded.revision_id) {
            let reply = emulator
                .send(call.method, &call.path, HOME, call.body.clone())
                .await;
            let case = format!("{}, addressed by {row} ({identifier})", call.operation);
            assert_reached_nothing(&case, &call, HOME, identifier, &reply);
        }
        for call in calls_addressed_by_arn(identifier) {
            let reply = emulator
                .send(call.method, &call.path, HOME, call.body.clone())
                .await;
            let case = format!("{}, addressed by {row} ({identifier})", call.operation);
            assert_reached_nothing(&case, &call, HOME, identifier, &reply);
        }
        assert_intact(
            &format!("after the calls carrying {row}"),
            &emulator,
            HOME,
            &seeded,
        )
        .await;
    }

    // The control: the function's OWN ARN, signed for its own Region, reaches the
    // record — so the rows above are about the ARN's Region and account, not about
    // every ARN-addressed call failing.
    for (operation, method, path) in [
        (
            "GetWebFunction",
            "GET",
            format!("/web-functions/{}", percent_encoded(&seeded.arn)),
        ),
        (
            "ListTags",
            "GET",
            format!("/tags/{}", percent_encoded(&seeded.arn)),
        ),
        (
            "GetResourcePolicy",
            "GET",
            format!("/resource-policy/{}", percent_encoded(&seeded.arn)),
        ),
    ] {
        let reply = emulator.send(method, &path, HOME, None).await;
        assert_eq!(
            reply.status, 200,
            "case {operation} addressed by the function's own ARN: expected 200, got {} with {:?}",
            reply.status, reply.body
        );
    }
}

#[tokio::test]
async fn two_regions_hold_their_own_function_of_one_name() {
    // RULE: because the Region is part of a web function's identity, two Regions hold
    // their own function of one name, and each Region's single-resource operations act
    // on its own record — the ARN it reports, the revision it holds, the tags it
    // carries — so a delete in one Region leaves the other's record standing.
    let emulator = Emulator::new();
    let elsewhere = ELSEWHERE[0];
    let home = seed(&emulator, HOME, FUNCTION).await;
    let other = seed(&emulator, elsewhere, FUNCTION).await;

    // Each Region's function is its own record: their ARNs and their revisions differ.
    assert_ne!(
        home.arn, other.arn,
        "case two Regions: each function's ARN names its own Region, got {:?} twice",
        home.arn
    );
    assert_ne!(
        home.revision_id, other.revision_id,
        "case two Regions: each function holds its own revision, got {:?} twice",
        home.revision_id
    );

    // One tag per Region, so a reader that answered from the wrong record would report
    // the wrong value rather than the same one.
    for (region, seeded) in [(HOME, &home), (elsewhere, &other)] {
        let tagged = emulator
            .send(
                "POST",
                &format!("/tags/{}", percent_encoded(&seeded.arn)),
                region,
                Some(json!({ "Tags": { "owner": region } })),
            )
            .await;
        assert_eq!(
            tagged.status, 204,
            "case {region}: TagResource expected 204, got {} with {:?}",
            tagged.status, tagged.body
        );
    }

    for (region, seeded, foreign) in [(HOME, &home, &other), (elsewhere, &other, &home)] {
        let read = emulator
            .send("GET", &format!("/web-functions/{FUNCTION}"), region, None)
            .await;
        assert_eq!(
            read.string("functionArn").as_deref(),
            Some(seeded.arn.as_str()),
            "case {region}: expected this Region's own record, got {:?}",
            read.body
        );

        let own = emulator
            .send(
                "GET",
                &format!(
                    "/web-functions/{FUNCTION}/revisions/{}",
                    percent_encoded(&seeded.revision_id)
                ),
                region,
                None,
            )
            .await;
        assert_eq!(
            own.status, 200,
            "case {region}: its own revision expected 200, got {} with {:?}",
            own.status, own.body
        );

        // The other Region's revision belongs to the other Region's function, so this
        // one holds no revision of that id at all.
        let borrowed = emulator
            .send(
                "GET",
                &format!(
                    "/web-functions/{FUNCTION}/revisions/{}",
                    percent_encoded(&foreign.revision_id)
                ),
                region,
                None,
            )
            .await;
        assert_eq!(
            borrowed.status, 404,
            "case {region}: the other Region's revision expected 404, got {} with {:?}",
            borrowed.status, borrowed.body
        );

        let tags = emulator
            .send(
                "GET",
                &format!("/tags/{}", percent_encoded(&seeded.arn)),
                region,
                None,
            )
            .await;
        assert_eq!(
            tags.field("Tags"),
            Some(&json!({ TAG_KEY: TAG_VALUE, "owner": region })),
            "case {region}: expected this Region's own tags, got {:?}",
            tags.body
        );
    }

    // The delete acts in its own Region: the other Region's function of the same name
    // is untouched, and still reports its own ARN.
    let deleted = emulator
        .send(
            "DELETE",
            &format!("/web-functions/{FUNCTION}"),
            elsewhere,
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 204,
        "case delete in {elsewhere}: expected 204, got {} with {:?}",
        deleted.status, deleted.body
    );
    let gone = emulator
        .send(
            "GET",
            &format!("/web-functions/{FUNCTION}"),
            elsewhere,
            None,
        )
        .await;
    assert_eq!(
        gone.status, 404,
        "case delete in {elsewhere}: the deleted function expected 404, got {} with {:?}",
        gone.status, gone.body
    );
    let survivor = emulator
        .send("GET", &format!("/web-functions/{FUNCTION}"), HOME, None)
        .await;
    assert_eq!(
        survivor.string("functionArn").as_deref(),
        Some(home.arn.as_str()),
        "case delete in {elsewhere}: {HOME}'s function must survive with its own ARN, got {:?}",
        survivor.body
    );
}
