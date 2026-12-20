// SPDX-License-Identifier: CC0-1.0

//! What a create that carries `Tags` has to be ALLOWED to do, driven end to end over
//! the same `MultiServiceRouter` the emulator serves from (the shared
//! `kafka_harness`), with the IAM role and the STS session written through those
//! services' own stores — as `iam:CreateRole`, `iam:PutRolePolicy` and
//! `sts:AssumeRole` write them.
//!
//! RULE under test: writing tags through a create is still a tag write, so a request
//! that carries a non-empty `Tags` map asks for this service's tagging action
//! (`kafka:TagResource`) BESIDE the action its own operation asks for — decided
//! before the request's own validation, over the kind of resource the create mints,
//! which has no id yet and is therefore named by the kind's wildcard ARN in the
//! Region the request was made in and the account this endpoint serves. A caller
//! whose identity-based documents do not allow that action is refused HTTP 403
//! `AccessDeniedException` carrying IAM's own sentence about it, and nothing is
//! created; the identical request carrying no tags, or an empty map, writes no tag,
//! asks for nothing extra and reaches the operation.
//!
//! The rows differ along what the rule generalises over: the OPERATION the tags
//! arrive at and so the KIND of resource being created (a cluster through either
//! create, a replicator, a channel, a VPC connection and an assessment), how many
//! tags the request carries and what their keys and values are (including the empty
//! map at the boundary), and which document is in force on the caller (one allowing
//! only the create, one allowing the tagging action too, and one that explicitly
//! denies it).

use serde_json::{json, Value};

use crate::kafka_harness::{
    given_assumed_role_session, given_role_inline_policy, pct, ClusterRequest, ConnectionRequest,
    Emulator, Reply, ACCOUNT, REGION,
};

/// The role the rows below sign as, the session's name, and the access key id that
/// session was minted for.
const ROLE: &str = "kafka-tag-on-create-caller";
const SESSION: &str = "tag-on-create-session";
const SESSION_KEY_ID: &str = "ASIATAGONCREATE00000";

/// The wire code and status an authorization refusal carries, spelled out here
/// rather than read from the service so a drift in its own constants fails this
/// suite.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The IAM action a tag write asks for — this service's namespace and the API name
/// of its tagging operation.
const TAG_ACTION: &str = "kafka:TagResource";

/// What Amazon MSK answers a `CreateReplicator` whose `KafkaClusters` list names one
/// Kafka cluster twice: the validation the recorded control reaches once
/// authorization is past, spelled out here so this suite pins the sentence rather
/// than reading it off the code under test.
const DUPLICATE_CLUSTERS_MESSAGE: &str = "Kafka cluster list contains duplicate cluster ARNs. \
                                          Please ensure all the cluster ARNs are unique.";

/// The sentence IAM refuses a request no readable document ALLOWS with: fixed text
/// around the principal that signed, the action asked for and the resource the
/// decision was taken over, closing by naming the action nothing granted.
fn no_grant_message(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

/// The sentence IAM refuses a request an identity-based document explicitly DENIES
/// with — the clause names that document, so a client learns that fixing the
/// resource's own policy will not help.
fn explicit_deny_message(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         with an explicit deny in an identity-based policy"
    )
}

/// The resource a tag-on-create decision is taken over for a resource of
/// `resource_type`: this service's ARN for that KIND in the suite's Region and
/// account, with the wildcard where the id the resource has not been given yet would
/// stand.
fn created_resource(resource_type: &str) -> String {
    format!("arn:aws:kafka:{REGION}:{ACCOUNT}:{resource_type}/*")
}

/// An identity-based document stating `effect` for each of `actions` on every
/// resource, in the shape `iam:PutRolePolicy` takes one.
fn identity_statement(effect: &str, actions: &[&str]) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": effect, "Action": actions, "Resource": "*" }],
    })
}

/// A document allowing `action` and nothing else.
fn allows_only(action: &str) -> Value {
    identity_statement("Allow", &[action])
}

/// A document allowing `action` and the tagging action both.
fn allows_with_tagging(action: &str) -> Value {
    identity_statement("Allow", &[action, TAG_ACTION])
}

/// A document allowing `action` while explicitly DENYING the tagging action.
fn allows_but_denies_tagging(action: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            { "Effect": "Allow", "Action": [action, TAG_ACTION], "Resource": "*" },
            { "Effect": "Deny", "Action": TAG_ACTION, "Resource": "*" },
        ],
    })
}

/// One create under test: the operation that answers it, the IAM action that
/// operation asks for, the resource type it mints, and where and with what body it
/// is called.
struct Create {
    operation: &'static str,
    action: &'static str,
    resource_type: &'static str,
    uri: String,
    /// The body WITHOUT tags: valid enough to reach the handler, since the rule is
    /// about a decision taken ahead of what the body then says.
    body: Value,
}

impl Create {
    /// The same body carrying `tags`.
    fn tagged(&self, tags: &Value) -> Value {
        let mut body = self.body.clone();
        body["tags"] = tags.clone();
        body
    }
}

/// A `CreateReplicator` body naming one Kafka cluster twice — the recorded control's
/// request, which authorization precedes and MSK's own validation then refuses.
fn replicator_body(name: &str, cluster_arn: &str, role_arn: &str) -> Value {
    let subnets = ["subnet-0a1b2c3d", "subnet-0a1b2c3e"];
    json!({
        "replicatorName": name,
        "serviceExecutionRoleArn": role_arn,
        "kafkaClusters": [
            { "amazonMskCluster": { "mskClusterArn": cluster_arn },
              "vpcConfig": { "subnetIds": subnets } },
            { "amazonMskCluster": { "mskClusterArn": cluster_arn },
              "vpcConfig": { "subnetIds": subnets } },
        ],
        "replicationInfoList": [{
            "sourceKafkaClusterArn": cluster_arn,
            "targetKafkaClusterArn": cluster_arn,
            "targetCompressionType": "NONE",
            "consumerGroupReplication": { "consumerGroupsToReplicate": [".*"] },
            "topicReplication": { "topicsToReplicate": [".*"] },
        }],
    })
}

/// A minimal `CreateChannel` body: the three required members, with one topic and an
/// S3 destination.
fn channel_body(name: &str, role_arn: &str) -> Value {
    json!({
        "channelName": name,
        "topicConfigurationList": [{
            "recordConverter": { "valueConverter": "JSON" },
            "topicArn": format!("arn:aws:kafka:{REGION}:{ACCOUNT}:topic/channels/orders"),
        }],
        "s3DestinationConfiguration": {
            "deadLetterQueueS3": { "bucketArn": "arn:aws:s3:::msk-tag-on-create-dlq" },
            "serviceExecutionRoleArn": role_arn,
            "storage": {
                "bucketArn": "arn:aws:s3:::msk-tag-on-create-records",
                "compressionType": "GZIP",
                "storageClass": "STANDARD",
            },
        },
    })
}

/// Every create of this service that accepts `Tags`, one row per kind of resource a
/// create mints — the whole class the rule covers.
fn creates(cluster_arn: &str, role_arn: &str) -> Vec<Create> {
    vec![
        Create {
            operation: "CreateReplicator",
            action: "kafka:CreateReplicator",
            resource_type: "replicator",
            uri: "/replication/v1/replicators".to_string(),
            body: replicator_body("tag-on-create-replicator", cluster_arn, role_arn),
        },
        Create {
            operation: "CreateCluster",
            action: "kafka:CreateCluster",
            resource_type: "cluster",
            uri: "/v1/clusters".to_string(),
            body: ClusterRequest::named("tag-on-create-v1").to_json(),
        },
        Create {
            operation: "CreateClusterV2",
            action: "kafka:CreateClusterV2",
            resource_type: "cluster",
            uri: "/api/v2/clusters".to_string(),
            body: json!({
                "clusterName": "tag-on-create-v2",
                "provisioned": {
                    "kafkaVersion": "3.9.x",
                    "numberOfBrokerNodes": 2,
                    "brokerNodeGroupInfo": {
                        "instanceType": "kafka.m5.large",
                        "clientSubnets": ["subnet-0a1b2c3d", "subnet-0a1b2c3e"],
                    },
                },
            }),
        },
        Create {
            operation: "CreateChannel",
            action: "kafka:CreateChannel",
            resource_type: "channel",
            uri: format!("/v1/clusters/{}/channels", pct(cluster_arn)),
            body: channel_body("tag-on-create-channel", role_arn),
        },
        Create {
            operation: "CreateVpcConnection",
            action: "kafka:CreateVpcConnection",
            resource_type: "vpc-connection",
            uri: "/v1/vpc-connection".to_string(),
            body: ConnectionRequest::to(cluster_arn).to_json(),
        },
        Create {
            operation: "CreateAssessment",
            action: "kafka:CreateAssessment",
            resource_type: "assessment",
            uri: format!("/v1/clusters/{}/assessments", pct(cluster_arn)),
            body: json!({ "assessmentType": "UPDATE_BROKER_TYPE" }),
        },
    ]
}

/// The tag maps a row submits, differing along how many tags the create carries and
/// what their keys and values are.
fn tag_sets() -> Vec<(&'static str, Value)> {
    vec![
        ("one tag", json!({ "sim2real": "tag-permission" })),
        (
            "three tags",
            json!({ "env": "prod", "owner": "platform", "tier": "gold" }),
        ),
        (
            "a unicode key and value",
            json!({ "\u{30bf}\u{30b0}": "\u{5024}\u{1f6f8}" }),
        ),
    ]
}

/// Assert `reply` is the authorization refusal carrying `message` as its whole
/// sentence, with the code and status the real service answers.
fn assert_refused(reply: &Reply, case: &str, message: &str) {
    assert_eq!(
        (reply.status, reply.error_code(), reply.error_message()),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED_CODE, message),
        "case {case}: expected the tagging refusal, got {} {}",
        reply.status,
        reply.body
    );
}

/// Assert `reply` is not a refusal of the TAGGING action: whatever the operation
/// then answered, the tag-on-create gate let the request through.
fn assert_not_refused_for_tagging(reply: &Reply, case: &str) {
    assert!(
        !reply.error_message().contains(TAG_ACTION),
        "case {case}: nothing withholds {TAG_ACTION} here, so the request must reach the \
         operation, got {} {}",
        reply.status,
        reply.body
    );
}

/// Make `call` as the session that signs the rows below.
async fn call_as_session(emulator: &Emulator, create: &Create, body: Value) -> Reply {
    emulator
        .call_as_in(SESSION_KEY_ID, REGION, "POST", &create.uri, Some(body))
        .await
}

/// RULE: a create carrying a non-empty `Tags` map is refused when the caller's
/// identity-based documents do not allow the tagging action — over every create of
/// this service that accepts tags, and whichever tag map the request carries — while
/// the identical untagged request, the identical request carrying an EMPTY map, and
/// the identical tagged request from a caller that also holds the tagging action all
/// reach the operation.
#[tokio::test]
async fn a_tagged_create_needs_the_tagging_action_and_an_untagged_one_does_not() {
    let emulator = Emulator::new();
    let principal = given_assumed_role_session(&emulator.engine, ROLE, SESSION, SESSION_KEY_ID);
    // A cluster this endpoint really holds, so the creates that act on one are past
    // their own target gate and only the tagging decision is left to answer. Created
    // as the account's own credential, which no identity policy bounds.
    let cluster = emulator
        .create_ok(&ClusterRequest::vpc_connection_target("tag-on-create-target"))
        .await;
    let role_arn = format!("arn:aws:iam::{ACCOUNT}:role/service-role/MskTagOnCreateRole");

    for create in creates(&cluster, &role_arn) {
        let resource = created_resource(create.resource_type);
        let refused = no_grant_message(&principal, TAG_ACTION, &resource);

        // The caller may create, and may not tag.
        given_role_inline_policy(&emulator.engine, ROLE, Some(&allows_only(create.action)));

        // The untagged control reaches the operation, whatever the operation then
        // answers about the body.
        let reply = call_as_session(&emulator, &create, create.body.clone()).await;
        assert_not_refused_for_tagging(&reply, &format!("no tags at all/{}", create.operation));

        // An EMPTY map writes no tag, so it asks for nothing extra either.
        let reply = call_as_session(&emulator, &create, create.tagged(&json!({}))).await;
        assert_not_refused_for_tagging(&reply, &format!("an empty tag map/{}", create.operation));

        for (tags_case, tags) in tag_sets() {
            let case = format!("{tags_case}/{}", create.operation);
            let reply = call_as_session(&emulator, &create, create.tagged(&tags)).await;
            assert_refused(&reply, &case, &refused);
        }

        // The twin document, allowing the tagging action as well: the identical
        // tagged request reaches the operation.
        given_role_inline_policy(
            &emulator.engine,
            ROLE,
            Some(&allows_with_tagging(create.action)),
        );
        for (tags_case, tags) in tag_sets() {
            let case = format!("{tags_case} with the tagging action/{}", create.operation);
            let reply = call_as_session(&emulator, &create, create.tagged(&tags)).await;
            assert_not_refused_for_tagging(&reply, &case);
        }

        // A document that allows the tagging action and explicitly denies it refuses
        // the same request, and names the document that refused it.
        given_role_inline_policy(
            &emulator.engine,
            ROLE,
            Some(&allows_but_denies_tagging(create.action)),
        );
        let reply = call_as_session(&emulator, &create, create.tagged(&json!({ "env": "prod" })))
            .await;
        assert_refused(
            &reply,
            &format!("an explicit deny of the tagging action/{}", create.operation),
            &explicit_deny_message(&principal, TAG_ACTION, &resource),
        );
    }

    given_role_inline_policy(&emulator.engine, ROLE, None);
}

/// RULE, end to end on the operation the recorded run was made against:
/// authorization precedes the operation's own validation, so the identical
/// `CreateReplicator` request is refused the tagging action when it carries tags and
/// is answered by MSK's own validation when it does not — and the refused request
/// registers no replicator.
#[tokio::test]
async fn authorization_of_the_tags_precedes_the_creates_own_validation() {
    let emulator = Emulator::new();
    let principal = given_assumed_role_session(&emulator.engine, ROLE, SESSION, SESSION_KEY_ID);
    let cluster = emulator
        .create_ok(&ClusterRequest::named("replicator-validation-target"))
        .await;
    let role_arn = format!("arn:aws:iam::{ACCOUNT}:role/service-role/MskTagOnCreateRole");
    let name = "validation-after-authorization";
    let body = replicator_body(name, &cluster, &role_arn);
    let uri = "/replication/v1/replicators";

    // A caller that may create a replicator and may not tag one.
    given_role_inline_policy(
        &emulator.engine,
        ROLE,
        Some(&allows_only("kafka:CreateReplicator")),
    );

    // Without tags: past authorization, and answered by the validation of the
    // duplicated cluster list.
    let untagged = emulator
        .call_as_in(SESSION_KEY_ID, REGION, "POST", uri, Some(body.clone()))
        .await;
    assert_eq!(
        (
            untagged.status,
            untagged.error_code(),
            untagged.error_message()
        ),
        (400, "BadRequestException", DUPLICATE_CLUSTERS_MESSAGE),
        "case \"the untagged control\": expected MSK's own validation, got {} {}",
        untagged.status,
        untagged.body
    );

    // The identical request carrying tags: refused before that validation is
    // reached, so the answer is about the tagging action rather than about the body.
    let mut tagged = body.clone();
    tagged["tags"] = json!({ "sim2real": "tag-permission" });
    let refused = emulator
        .call_as_in(SESSION_KEY_ID, REGION, "POST", uri, Some(tagged.clone()))
        .await;
    assert_refused(
        &refused,
        "the tagged request",
        &no_grant_message(
            &principal,
            TAG_ACTION,
            &created_resource("replicator"),
        ),
    );

    // Nothing was created: the Region holds no replicator under that name.
    let listed = emulator.call("GET", uri, None).await;
    assert_eq!(
        listed.status, 200,
        "a replicator listing must answer 200, got {} {}",
        listed.status, listed.body
    );
    let held: Vec<String> = listed
        .at("/replicators")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|replicator| {
            replicator
                .get("replicatorName")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
        .collect();
    assert!(
        !held.iter().any(|reported| reported == name),
        "case \"the tagged request\": a refused create must register no replicator, got {held:?}"
    );

    // The twin caller, holding the tagging action too, reaches the same validation
    // the untagged control did.
    given_role_inline_policy(
        &emulator.engine,
        ROLE,
        Some(&allows_with_tagging("kafka:CreateReplicator")),
    );
    let twin = emulator
        .call_as_in(SESSION_KEY_ID, REGION, "POST", uri, Some(tagged))
        .await;
    assert_eq!(
        (twin.status, twin.error_code(), twin.error_message()),
        (400, "BadRequestException", DUPLICATE_CLUSTERS_MESSAGE),
        "case \"the twin principal's tagged request\": expected MSK's own validation, got {} {}",
        twin.status,
        twin.body
    );

    given_role_inline_policy(&emulator.engine, ROLE, None);
}
