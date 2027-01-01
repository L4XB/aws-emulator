// SPDX-License-Identifier: CC0-1.0

//! What a constraint clause about a COLLECTION member, or about a map's KEYS, states — end to
//! end over HTTP through the router this service mounts in production.
//!
//! # The rules
//!
//! An AWS constraint-violation message quotes the offending value —
//! `1 validation error detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: <requirement>` — and where the member that broke its `@length` is a
//! COLLECTION, the value quoted is that collection, rendered the way a collection renders:
//! a list as `[<element>, <element>]` and an empty one as `[]`. It is never a count of what
//! the collection held: the message is the only place the server reports the rejected input
//! back, so a client (or an operator) reading it has to see the entries that were sent.
//!
//! A map's KEY is constrained exactly as any other leaf is, and a key outside its key shape's
//! declared set is refused at the MAP MEMBER, naming the whole set a key has to satisfy and
//! quoting no value: `Value at '<member path>' failed to satisfy constraint: Map keys must
//! satisfy constraint: [ … ]`. The second table below is that rule.
//!
//! Each is one rule about every member of its class, of every operation of this service, not
//! about one member of one operation, so the rows vary:
//!
//! * the operation (`CreateEnvironment`, `UpdateEnvironment`, `TagResource`, `UntagResource`)
//!   and the member, including one nested in a structure the input carries
//!   (`networkConfiguration.subnetIds`, `teams.addOrUpdate`) and one bound to the query string
//!   (`tagKeys`);
//! * which bound was broken — a minimum and a maximum of the member's own `@length`, and for a
//!   key its `@length` and its `@pattern`;
//! * the size submitted: empty, one short of the minimum, one past the maximum, and far
//!   past it.
//!
//! Every bound quoted below is the model's own
//! (`smithy_query(query="shape", shape="SubnetList,SecurityGroupList,TagKeyList,ConfigKey,TagKey,TeamNameString", model_path="services/service-com-amazonaws-mwaa-amazonmwaa/smithy-model/com-amazonaws-mwaa-amazonmwaa.json")`:
//! `SubnetList` is `@length(2, 2)`, `SecurityGroupList` `@length(1, 5)`, `TagKeyList`
//! `@length(max 50)`, `ConfigKey` `@length(1, 64)`, `TagKey` `@length(1, 128)` and
//! `TeamNameString` `@length(3, 50)`), and the legal neighbour of each row — a collection
//! inside its bounds, a key inside its set — is asserted not to be refused by the rule under
//! test, so the rows are the constraint biting rather than the request being refused for
//! something else.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A signed-looking request header so the router's `can_handle` resolves this service by its
/// SigV4 credential scope, the way an SDK request does. Signature verification is off in this
/// harness, so the signature value is never checked.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTEST/20260101/us-east-1/airflow/aws4_request, \
     SignedHeaders=host, Signature=0000";

/// The canonical emulator account id every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The region the `AUTHORIZATION` scope signs for.
const REGION: &str = "us-east-1";

/// One HTTP answer, reduced to what this suite asserts on.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "expected a JSON body, got {error}: {}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    /// The wire error code, which restJson1 carries in `__type`.
    fn error_code(&self) -> String {
        self.json()
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn message(&self) -> String {
        let body = self.json();
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// The emulator, assembled exactly as the router assembles it: one shared engine behind one
/// mounted service.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_mwaa_amazonmwaa::EmulatedService::new(Arc::clone(&engine)),
        );
        Self { router }
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serialisable body"))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "api.airflow.us-east-1.amazonaws.com")
            .header("authorization", AUTHORIZATION)
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            body: response.into_body().to_vec(),
        }
    }
}

/// Percent-encode the characters an ARN carries that are not legal in a single (non-greedy)
/// `@httpLabel` segment — exactly what an SDK does for `ResourceArn`.
fn encode_label(value: &str) -> String {
    value.replace(':', "%3A").replace('/', "%2F")
}

/// `count` subnet ids, each satisfying `SubnetId`'s own `^subnet-[a-zA-Z0-9\-._]+$`.
fn subnet_ids(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| format!("subnet-0a1b2c3d4e5f6071{index}"))
        .collect()
}

/// `count` security group ids, each satisfying `SecurityGroupId`'s own `^sg-[a-zA-Z0-9\-._]+$`.
fn security_group_ids(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| format!("sg-0a1b2c3d4e5f6071{index}"))
        .collect()
}

/// `count` tag keys, each satisfying `TagKey`'s own `@length(1, 128)` and grammar.
fn tag_keys(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("key{index}")).collect()
}

/// A create body whose every member satisfies its modelled constraints, with the two network
/// collections taken from the caller: the rows below vary exactly those two.
fn create_body(subnets: &[String], security_groups: &[String]) -> Value {
    json!({
        "ExecutionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/mwaa-execution"),
        "SourceBucketArn": "arn:aws:s3:::my-airflow-bucket",
        "DagS3Path": "dags",
        "NetworkConfiguration": {
            "SubnetIds": subnets,
            "SecurityGroupIds": security_groups,
        },
    })
}

/// The ARN of an environment of this emulator, in the form `EnvironmentArn` declares.
fn environment_arn(name: &str) -> String {
    format!("arn:aws:airflow:{REGION}:{ACCOUNT}:environment/{name}")
}

/// A list as a constraint clause quotes it: the elements in request order, in brackets.
fn quoted(elements: &[String]) -> String {
    format!("[{}]", elements.join(", "))
}

/// One row: a request whose collection member breaks its `@length`, and the clause the
/// refusal must state.
struct CollectionCase {
    label: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The lowerCamel member path the clause names.
    path: &'static str,
    /// The collection the request carried, as the clause must quote it.
    quoted: String,
    /// The requirement half of the clause — the bound the model declares.
    requirement: String,
}

fn collection_cases() -> Vec<CollectionCase> {
    let one_subnet = subnet_ids(1);
    let three_subnets = subnet_ids(3);
    let two_subnets = subnet_ids(2);
    let one_group = security_group_ids(1);
    let six_groups = security_group_ids(6);
    let many_keys = tag_keys(51);
    vec![
        // One short of `SubnetList`'s minimum of 2 — the collection has to be quoted even
        // when it holds a single element.
        CollectionCase {
            label: "CreateEnvironment.NetworkConfiguration.SubnetIds, one short",
            method: "PUT",
            uri: "/environments/SubnetsShort".to_string(),
            body: Some(create_body(&one_subnet, &one_group)),
            path: "networkConfiguration.subnetIds",
            quoted: quoted(&one_subnet),
            requirement: "Member must have length greater than or equal to 2".to_string(),
        },
        // EMPTY: the collection renders as the empty list rather than as a size of zero.
        CollectionCase {
            label: "CreateEnvironment.NetworkConfiguration.SubnetIds, empty",
            method: "PUT",
            uri: "/environments/SubnetsEmpty".to_string(),
            body: Some(create_body(&[], &one_group)),
            path: "networkConfiguration.subnetIds",
            quoted: "[]".to_string(),
            requirement: "Member must have length greater than or equal to 2".to_string(),
        },
        // One PAST that list's maximum of 2, which is the other bound of the same member.
        CollectionCase {
            label: "CreateEnvironment.NetworkConfiguration.SubnetIds, one past",
            method: "PUT",
            uri: "/environments/SubnetsLong".to_string(),
            body: Some(create_body(&three_subnets, &one_group)),
            path: "networkConfiguration.subnetIds",
            quoted: quoted(&three_subnets),
            requirement: "Member must have length less than or equal to 2".to_string(),
        },
        // A different collection of the same nested structure, past ITS maximum of 5.
        CollectionCase {
            label: "CreateEnvironment.NetworkConfiguration.SecurityGroupIds, one past",
            method: "PUT",
            uri: "/environments/GroupsLong".to_string(),
            body: Some(create_body(&two_subnets, &six_groups)),
            path: "networkConfiguration.securityGroupIds",
            quoted: quoted(&six_groups),
            requirement: "Member must have length less than or equal to 5".to_string(),
        },
        // ...and below its minimum of 1, which is the empty rendering of that other member.
        CollectionCase {
            label: "CreateEnvironment.NetworkConfiguration.SecurityGroupIds, empty",
            method: "PUT",
            uri: "/environments/GroupsEmpty".to_string(),
            body: Some(create_body(&two_subnets, &[])),
            path: "networkConfiguration.securityGroupIds",
            quoted: "[]".to_string(),
            requirement: "Member must have length greater than or equal to 1".to_string(),
        },
        // Another OPERATION, whose own nested structure carries the same list shape: the
        // constraint is checked before the environment is looked up, so no environment of
        // that name has to exist for the clause to be stated.
        CollectionCase {
            label: "UpdateEnvironment.NetworkConfiguration.SecurityGroupIds, one past",
            method: "PATCH",
            uri: "/environments/NoSuchEnvironment".to_string(),
            body: Some(json!({
                "NetworkConfiguration": { "SecurityGroupIds": six_groups },
            })),
            path: "networkConfiguration.securityGroupIds",
            quoted: quoted(&six_groups),
            requirement: "Member must have length less than or equal to 5".to_string(),
        },
        // A list bound to the QUERY STRING rather than to a body member, far past its
        // maximum of 50 — the member's position on the wire is not what decides the clause.
        CollectionCase {
            label: "UntagResource.tagKeys, far past",
            method: "DELETE",
            uri: format!(
                "/tags/{}?{}",
                encode_label(&environment_arn("Tagged")),
                many_keys
                    .iter()
                    .map(|key| format!("tagKeys={key}"))
                    .collect::<Vec<_>>()
                    .join("&")
            ),
            body: None,
            path: "tagKeys",
            quoted: quoted(&many_keys),
            requirement: "Member must have length less than or equal to 50".to_string(),
        },
    ]
}

#[tokio::test]
async fn a_collection_clause_quotes_the_collection_the_request_carried() {
    let harness = Harness::new();

    for case in collection_cases() {
        let label = case.label;
        let answer = harness.send(case.method, &case.uri, case.body).await;
        assert_eq!(
            answer.status, 400,
            "case {label:?}: a collection outside its @length must be refused with 400, got \
             {} {}",
            answer.status,
            answer.text()
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {label:?}: expected ValidationException, got {:?}",
            answer.error_code()
        );
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: {}",
            case.quoted, case.path, case.requirement
        );
        assert_eq!(
            answer.message(),
            expected,
            "case {label:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
        // The point of the rule, stated as its own assertion: the size the framework counted
        // is never what the clause quotes.
        assert!(
            !answer.message().contains(" items'"),
            "case {label:?}: the clause must quote the collection, not its size, got {:?}",
            answer.message()
        );
    }
}

#[tokio::test]
async fn a_collection_inside_its_bounds_is_served() {
    let harness = Harness::new();

    // The legal neighbour of the create rows: exactly two subnet ids and one security group,
    // which is what `SubnetList` and `SecurityGroupList` admit.
    let mut body = create_body(&subnet_ids(2), &security_group_ids(1));
    body.as_object_mut()
        .expect("the create body is an object")
        .insert("Tags".to_string(), json!({ "key0": "value" }));
    let created = harness
        .send("PUT", "/environments/LegalNeighbour", Some(body))
        .await;
    assert_eq!(
        created.status,
        200,
        "a create whose collections are inside their bounds must be served, got {} {}",
        created.status,
        created.text()
    );
    let arn = created
        .json()
        .get("Arn")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        arn.ends_with("environment/LegalNeighbour"),
        "the create must report the new environment's ARN, got {arn:?}"
    );

    // ...and the legal neighbour of the `tagKeys` row, against that same environment: a
    // selection inside `TagKeyList`'s maximum reaches the operation itself, which removes the
    // key the create stored.
    let untagged = harness
        .send(
            "DELETE",
            &format!("/tags/{}?tagKeys=key0", encode_label(&arn)),
            None,
        )
        .await;
    assert_eq!(
        untagged.status,
        200,
        "an untag whose selection is inside its bound must be served, got {} {}",
        untagged.status,
        untagged.text()
    );
    let listed = harness
        .send("GET", &format!("/tags/{}", encode_label(&arn)), None)
        .await;
    let remaining = listed.json().get("Tags").cloned().unwrap_or(Value::Null);
    assert!(
        remaining.get("key0").is_none(),
        "the removed key must not read back, got {remaining}"
    );
}

/// The clause a map whose KEYS are outside their shape's declared set is refused with: the
/// requirement set is stated in the order a clause lists it — the `@length` maximum, its
/// minimum, then the `@pattern` as this service advertises it (anchored at both ends in the
/// model, so quoted without the anchors).
fn map_key_clause(member: &str, min: i64, max: i64, advertised: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: Map \
         keys must satisfy constraint: [Member must have length less than or equal to {max}, \
         Member must have length greater than or equal to {min}, Member must satisfy regular \
         expression pattern: {advertised}]"
    )
}

/// `ConfigKey`'s expression as this service advertises it.
const CONFIG_KEY_EXPRESSION: &str = r"[a-z]+([a-z0-9._]*[a-z0-9_]+)?";

/// `TagKey`'s.
const TAG_KEY_EXPRESSION: &str = r"([\p{L}\p{Z}\p{N}_.:/=+\-@]*)";

/// `TeamNameString`'s.
const TEAM_NAME_EXPRESSION: &str = r"[a-zA-Z0-9][a-zA-Z0-9_-]*";

/// One team's settings, as `TeamConfig` declares them: both members are `@required`, so a row
/// that varies only the team NAME still carries them.
fn team_config() -> Value {
    json!({
        "SourceBucketArn": "arn:aws:s3:::my-airflow-bucket",
        "DagS3Path": "dags/team",
    })
}

/// A create body carrying `member` set to `value`, with every other member satisfying its own
/// constraints — so a row's refusal is about the member it varies.
fn create_body_with(member: &str, value: Value) -> Value {
    let mut body = create_body(&subnet_ids(2), &security_group_ids(1));
    body.as_object_mut()
        .expect("the create body is an object")
        .insert(member.to_string(), value);
    body
}

/// One row: a request whose map carries a key outside its shape's set, and the clause the
/// refusal must state.
struct MapKeyCase {
    label: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The whole message the refusal must carry.
    stated: String,
}

fn map_key_cases() -> Vec<MapKeyCase> {
    let over_long_option = "a".repeat(65);
    vec![
        // `ConfigKey`: a key outside its grammar — an upper-case letter.
        MapKeyCase {
            label: "CreateEnvironment.AirflowConfigurationOptions, outside the grammar",
            method: "PUT",
            uri: "/environments/OptionGrammar".to_string(),
            body: Some(create_body_with(
                "AirflowConfigurationOptions",
                json!({ "Core.Dags_Folder": "dags" }),
            )),
            stated: map_key_clause("airflowConfigurationOptions", 1, 64, CONFIG_KEY_EXPRESSION),
        },
        // ...and one past its `@length` maximum, which is the other half of the same set.
        MapKeyCase {
            label: "CreateEnvironment.AirflowConfigurationOptions, past the maximum",
            method: "PUT",
            uri: "/environments/OptionLength".to_string(),
            body: Some(create_body_with(
                "AirflowConfigurationOptions",
                json!({ over_long_option.clone(): "dags" }),
            )),
            stated: map_key_clause("airflowConfigurationOptions", 1, 64, CONFIG_KEY_EXPRESSION),
        },
        // `TagKey`, on the create that seeds the map.
        MapKeyCase {
            label: "CreateEnvironment.Tags, outside the grammar",
            method: "PUT",
            uri: "/environments/TagGrammar".to_string(),
            body: Some(create_body_with("Tags", json!({ "owner!": "data" }))),
            stated: map_key_clause("tags", 1, 128, TAG_KEY_EXPRESSION),
        },
        // `TeamNameString`: a team name one character short of its minimum.
        MapKeyCase {
            label: "CreateEnvironment.Teams, below the minimum",
            method: "PUT",
            uri: "/environments/TeamLength".to_string(),
            body: Some(create_body_with("Teams", json!({ "ab": team_config() }))),
            stated: map_key_clause("teams", 3, 50, TEAM_NAME_EXPRESSION),
        },
        // ...and one outside its grammar, at the member an UPDATE carries the map at — a map
        // nested inside the structure that carries the pair of team changes, and a constraint
        // of the REQUEST, so it is judged before the environment is looked up.
        // ...and the same shape, past its maximum, on the TAGGING surface, whose own map it is:
        // that surface resolves the environment it is addressed by BEFORE the map is measured,
        // so the row is sent at an environment the test below stores first.
        MapKeyCase {
            label: "TagResource.Tags, past the maximum",
            method: "POST",
            uri: format!("/tags/{}", encode_label(&environment_arn("Tagged"))),
            body: Some(json!({ "Tags": { "k".repeat(129): "data" } })),
            stated: map_key_clause("tags", 1, 128, TAG_KEY_EXPRESSION),
        },
        MapKeyCase {
            label: "UpdateEnvironment.Teams.AddOrUpdate, outside the grammar",
            method: "PATCH",
            uri: "/environments/NoSuchEnvironment".to_string(),
            body: Some(json!({
                "Teams": { "AddOrUpdate": { "-crew": team_config() } },
            })),
            stated: map_key_clause("teams.addOrUpdate", 3, 50, TEAM_NAME_EXPRESSION),
        },
    ]
}

#[tokio::test]
async fn a_map_key_outside_its_shapes_set_is_refused_at_the_map_member() {
    let harness = Harness::new();
    // The tagging row is addressed to a STORED environment: that surface resolves its
    // environment before the map is measured, so a row sent at an absent one would be the
    // lookup's 404 rather than the clause under test.
    let created = harness
        .send(
            "PUT",
            "/environments/Tagged",
            Some(create_body(&subnet_ids(2), &security_group_ids(1))),
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "the fixture create must succeed, got {} {}",
        created.status,
        created.text()
    );

    for case in map_key_cases() {
        let label = case.label;
        let answer = harness.send(case.method, &case.uri, case.body).await;
        assert_eq!(
            answer.status, 400,
            "case {label:?}: a key outside its shape's set must be refused with 400, got {} {}",
            answer.status,
            answer.text()
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {label:?}: expected ValidationException, got {:?}",
            answer.error_code()
        );
        assert_eq!(
            answer.message(),
            case.stated,
            "case {label:?}: expected {:?}, got {:?}",
            case.stated,
            answer.message()
        );
    }
}

#[tokio::test]
async fn a_map_whose_keys_are_inside_their_set_is_not_refused_by_that_rule() {
    let harness = Harness::new();

    // The legal neighbour of every row above: the same maps, keyed inside their shapes' sets.
    // Each must reach PAST the key check — a create is served, and the two rows addressed to a
    // resource that does not exist are answered by the lookup rather than by the key clause.
    let mut body = create_body_with(
        "AirflowConfigurationOptions",
        json!({ "core.dags_folder": "dags" }),
    );
    let members = body.as_object_mut().expect("the create body is an object");
    members.insert("Tags".to_string(), json!({ "owner": "data" }));
    let created = harness
        .send("PUT", "/environments/LegalKeys", Some(body)).await;
    assert_eq!(
        created.status,
        200,
        "a create whose map keys are inside their sets must be served, got {} {}",
        created.status,
        created.text()
    );

    for (case, method, uri, body) in [
        (
            "a team name inside its set",
            "PUT",
            "/environments/LegalTeamKey".to_string(),
            Some(create_body_with(
                "Teams",
                json!({ "analytics-crew": team_config() }),
            )),
        ),
        (
            "an added team name inside its set",
            "PATCH",
            "/environments/NoSuchEnvironment".to_string(),
            Some(json!({
                "Teams": { "AddOrUpdate": { "analytics-crew": team_config() } },
            })),
        ),
        (
            "a tag key inside its set",
            "POST",
            format!("/tags/{}", encode_label(&environment_arn("Tagged"))),
            Some(json!({ "Tags": { "owner": "data" } })),
        ),
    ] {
        let answer = harness.send(method, &uri, body).await;
        assert!(
            !answer.message().contains("Map keys must satisfy constraint"),
            "case {case:?}: the key check must not refuse this request, got {} {:?}",
            answer.status,
            answer.message()
        );
    }
}
