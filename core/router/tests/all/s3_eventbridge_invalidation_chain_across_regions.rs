// SPDX-License-Identifier: CC0-1.0

//! The S3 `Object Created` -> EventBridge -> Lambda -> `CreateInvalidation` chain driven in a
//! Region the caller chooses, with every step of its provisioning POLLED to the settled state a
//! client waits for before it goes on.
//!
//! RULE: every hop of a published event is decided from the state the DECIDING service holds at
//! the instant the event is published, and from nothing else — not from which Region those records
//! were written in, and not from which member of the envelope the rule scopes itself by: the
//! bucket's `EventBridgeConfiguration` ("enables delivery of events to Amazon EventBridge",
//! `NotificationConfiguration$EventBridgeConfiguration`), the rule's own `EventPattern` against
//! the published envelope (whose `resources` lists the bucket's ARN and whose
//! `detail.bucket.name` is the bucket's name), the target function's resource-based policy ("for
//! Lambda functions … EventBridge relies on resource-based policies", `PutTargets`) and the
//! identity policy in force on the execution role. And each step of the provisioning that chain
//! needs SETTLES on its own, after a bounded span and with nothing retried by the caller: a
//! created distribution reaches `Deployed` ("when the status is `Deployed`, the distribution's
//! information is fully propagated to all CloudFront edge locations",
//! `smithy_query(query="shape",shape="Distribution")`), a created function reaches `Active`
//! (`FunctionConfiguration$State`, where `GetFunctionConfiguration` reports it), and a bucket's
//! notification configuration, an IAM role with its attached and inline policies, a rule and its
//! targets are in force as soon as their own call is answered — so a client that polls any of
//! them converges rather than spending its budget on it.
//!
//! Only a cross-service suite can state this: the object and the notification configuration are
//! Amazon S3's, the pattern match and the handover EventBridge's, the resource-based policy, the
//! handler and its runtime Lambda's, the execution role with its attached managed policy and its
//! inline policy IAM's, the one-resource estate that archives the handler CloudFormation's, and
//! the distribution and its invalidation CloudFront's — CloudFront and IAM being global, their
//! calls are addressed and signed for the one Region they are served in whatever Region the rest
//! of the chain lives in, which is the arrangement every AWS SDK puts a caller in.
//!
//! [`super::s3_eventbridge_invalidation_chain_wired_by_api_calls`] and
//! [`super::s3_object_created_invalidation_chain_on_a_started_emulator`] drive this chain in ONE
//! Region, with every rule scoped by `resources`, and neither waits on the states a client polls
//! for; so neither can say whether the chain holds in a Region other than the one CloudFront is
//! addressed in, whether a rule scoped by the bucket's name INSIDE the detail carries the same
//! weight, or whether each step of the provisioning settles at all without the caller retrying
//! it. This suite is the one that states those three.
//!
//! The rows differ along what the rule generalises over: the Region the chain is provisioned and
//! driven in, WHICH member of the envelope the rule is scoped to the bucket by, WHICH hop is
//! broken and then repaired — the target function's resource-based policy (no statement at all)
//! and the rule's `EventPattern` (scoped to another bucket) — and, with them, the form of the
//! written key, which is what the invalidated path is made of. Each row carries its own control:
//! the key written while the fault stood, which the repair must not invalidate.
//!
//! Each row's function comes from a one-resource estate, because `core/router/Cargo.toml` is a
//! pinned path and this test target can take no archive writer of its own — a template's
//! `Code.ZipFile` is the only way a suite here turns handler SOURCE into a deployment package
//! this emulator can run. Its `Role` is the literal ARN of the role IAM minted above, so nothing
//! about the role, its policies, the rule, the target or the invoke grant is declared.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::lambda_handler_invalidates_its_distribution::{build_router, API_VERSION};
use crate::query_wire::{element, elements, form_encode};

/// IAM's and CloudFormation's own API versions, which every form body below states.
const IAM_VERSION: &str = "2010-05-08";
const CFN_VERSION: &str = "2010-05-15";

/// The `StackStatus` a deployed estate has to reach.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// Where Lambda's function routes are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The S3 document namespace a notification configuration, a tag set and a bucket's own Region are
/// written in.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// CloudFront's control-plane host, and the Region its calls are signed for: the service is
/// global, so every SDK addresses it at one endpoint whatever Region the caller is configured for.
/// IAM is global in the same way.
const CLOUDFRONT_HOST: &str = "cloudfront.amazonaws.com";
const GLOBAL_REGION: &str = "us-east-1";

/// The `source` and `detail-type` of the event a write into an EventBridge-enabled bucket
/// publishes, which is what every row's rule matches on.
const S3_SOURCE: &str = "aws.s3";
const OBJECT_CREATED: &str = "Object Created";

/// The service principal EventBridge hands a function target over as, and the action a grant for
/// it has to name.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const INVOKE_ACTION: &str = "lambda:InvokeFunction";

/// The action the handler's own submission performs, which the execution role has to allow.
const INVALIDATE_ACTION: &str = "cloudfront:CreateInvalidation";

/// AWS's own managed execution-role policy for a function, attached to every role here the way a
/// client attaches it: the call is part of the provisioning this suite pins, and what it grants is
/// not what any row turns on.
const BASIC_EXECUTION: &str = "arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole";

/// The account every emulated ARN carries, which the role's inline policy names the distribution
/// of.
const ACCOUNT: &str = "000000000000";

/// The two `Status` values an invalidation is reported under: the transient one a batch that has
/// not finished carries, and the terminal one the model's own documentation names.
const IN_PROGRESS: &str = "InProgress";
const COMPLETED: &str = "Completed";

/// The terminal `Status` a distribution's propagation reaches, and the `State` a created function
/// reaches — the two a client polls for before it goes on.
const DEPLOYED: &str = "Deployed";
const ACTIVE: &str = "Active";

/// The name of the inline policy every role here carries.
const ROLE_POLICY: &str = "invalidate-the-distribution";

/// The trust policy every role here carries: the service that assumes an execution role.
const LAMBDA_TRUST: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                            \"Principal\":{\"Service\":\"lambda.amazonaws.com\"},\
                            \"Action\":\"sts:AssumeRole\"}]}";

/// How long the chain's observable end is waited for, how long each step of the provisioning is
/// given to settle, how long the half that must observe NOTHING keeps looking, and how often any
/// of them looks again.
///
/// Generous: no row measures a deadline, only the outcome. The quiet window rests on the re-check
/// at the end of each row as well — an invalidation that arrived late would be found by it — so
/// neither half of a row depends on how fast this host runs.
const DELIVERY_BUDGET: Duration = Duration::from_secs(60);
const SETTLE_BUDGET: Duration = Duration::from_secs(60);
const QUIET_BUDGET: Duration = Duration::from_secs(5);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The bucket a row's broken pattern is scoped to: one no bucket of this suite has, so the pattern
/// names a resource no event published here can carry.
const ANOTHER_BUCKET: &str = "cross-region-invalidation-some-other-bucket";

/// The handler every function here runs: it reads the written key out of the event it was handed
/// and submits an invalidation for the path it makes of it, through the AWS SDK the managed
/// runtime supplies. The event's own `id` is the batch's `CallerReference`, so the invalidation a
/// row reads back is the one the event it published drove.
const INVALIDATING_HANDLER: &str = r#"
import boto3

DISTRIBUTION = "__DISTRIBUTION__"


def lambda_handler(event, context):
    key = event["detail"]["object"]["key"]
    client = boto3.client("cloudfront")
    submitted = client.create_invalidation(
        DistributionId=DISTRIBUTION,
        InvalidationBatch={
            "Paths": {"Quantity": 1, "Items": ["/" + key]},
            "CallerReference": event["id"],
        },
    )
    return {"invalidation": submitted["Invalidation"]["Id"]}
"#;

/// The ARN of a bucket, which is what an `aws.s3` event's envelope lists under `resources`.
fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// A SigV4 `Authorization` whose credential scope names `region` and `service`, which is what
/// routes the request and which Region the emulator serves it in. The signature itself is never
/// checked here.
fn authorization(region: &str, service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// One request against a service's own endpoint host, answered with its status and body text.
///
/// `addressed` is the triple (the Region the call is signed for, the signing name that routes it,
/// the endpoint host it states), which is what an SDK configured for a Region sends.
async fn call(
    router: &MultiServiceRouter,
    addressed: (&str, &str, &str),
    method: &str,
    path: &str,
    content_type: &str,
    body: Vec<u8>,
) -> (u16, String) {
    let (region, signing_name, host) = addressed;
    let request = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("authorization", authorization(region, signing_name))
        .header("content-type", content_type)
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// One form-wire (`awsQuery`) call, addressed as [`call`] is.
async fn form_call(
    router: &MultiServiceRouter,
    addressed: (&str, &str, &str),
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    call(
        router,
        addressed,
        "POST",
        "/",
        "application/x-www-form-urlencoded",
        body.into_bytes(),
    )
    .await
}

/// One Amazon S3 REST call in `region`, path-style as the emulator serves it.
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: &str,
) -> (u16, String) {
    let host = format!("s3.{region}.amazonaws.com");
    call(
        router,
        (region, "s3", &host),
        method,
        path,
        "application/xml",
        body.as_bytes().to_vec(),
    )
    .await
}

/// One CloudFront control-plane call: the service is global, so it is addressed at its one
/// endpoint and signed for the Region that endpoint is in.
async fn cloudfront(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &str,
) -> (u16, String) {
    call(
        router,
        (GLOBAL_REGION, "cloudfront", CLOUDFRONT_HOST),
        method,
        path,
        "application/xml",
        body.as_bytes().to_vec(),
    )
    .await
}

/// One IAM call: IAM is global too, so it is addressed and signed exactly as an SDK configured for
/// any Region addresses it.
async fn iam(router: &MultiServiceRouter, action: &str, members: &[(&str, &str)]) -> (u16, String) {
    form_call(
        router,
        (GLOBAL_REGION, "iam", "iam.amazonaws.com"),
        IAM_VERSION,
        action,
        members,
    )
    .await
}

/// One CloudFormation call in `region` — the Region the estate's resources are created in.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let host = format!("cloudformation.{region}.amazonaws.com");
    form_call(
        router,
        (region, "cloudformation", &host),
        CFN_VERSION,
        action,
        members,
    )
    .await
}

/// One Lambda `restJson1` call in `region`, answered with the status and the body as JSON.
async fn lambda(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = match &body {
        Some(body) => body.to_string().into_bytes(),
        None => Vec::new(),
    };
    let host = format!("lambda.{region}.amazonaws.com");
    let (status, text) = call(
        router,
        (region, "lambda", &host),
        method,
        uri,
        "application/json",
        payload,
    )
    .await;
    let parsed = serde_json::from_str(&text).unwrap_or(Value::String(text));
    (status, parsed)
}

/// One EventBridge call (`awsJson1_1`, `AWSEvents.<Operation>`) in `region` that must answer 200,
/// parsed.
async fn events(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let host = format!("events.{region}.amazonaws.com");
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("authorization", authorization(region, "events"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).into_owned();
    assert_eq!(
        status, 200,
        "case {case:?}: EventBridge {operation} must answer 200, got {status} with {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// `CreateBucket` in `region`, the tag set a client labels it with, and the
/// `PUT /<bucket>?notification` that enables EventBridge delivery for it.
async fn create_event_bridge_bucket(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    bucket: &str,
) {
    // A create outside the Region CloudFront and IAM are addressed in states its Region in the
    // body, which is the form every SDK sends for one ("if you want to create a bucket in a
    // specific Region … send the create request with a `LocationConstraint`", `CreateBucket`).
    let configuration = if region == GLOBAL_REGION {
        String::new()
    } else {
        format!(
            "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\">\
             <LocationConstraint>{region}</LocationConstraint>\
             </CreateBucketConfiguration>"
        )
    };
    let (status, body) = s3(router, region, "PUT", &format!("/{bucket}"), &configuration).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateBucket({bucket:?}) in {region} must succeed, got {status} with \
         {body}"
    );
    let tagging = format!(
        "<Tagging xmlns=\"{S3_XMLNS}\"><TagSet>\
         <Tag><Key>purpose</Key><Value>edge-origin</Value></Tag>\
         </TagSet></Tagging>"
    );
    let (status, body) = s3(router, region, "PUT", &format!("/{bucket}?tagging"), &tagging).await;
    assert_eq!(
        status, 204,
        "case {case:?}: PutBucketTagging({bucket:?}) must succeed, got {status} with {body}"
    );
    let notification = format!(
        "<NotificationConfiguration xmlns=\"{S3_XMLNS}\">\
         <EventBridgeConfiguration></EventBridgeConfiguration>\
         </NotificationConfiguration>"
    );
    let (status, body) = s3(
        router,
        region,
        "PUT",
        &format!("/{bucket}?notification"),
        &notification,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutBucketNotificationConfiguration({bucket:?}) must succeed, got {status} \
         with {body}"
    );
    // The configuration is in force as soon as that call is answered, which is what the read-back
    // reports — nothing here waits for it.
    let (status, read) = s3(router, region, "GET", &format!("/{bucket}?notification"), "").await;
    assert!(
        status == 200 && read.contains("<EventBridgeConfiguration"),
        "case {case:?}: the read-back must report the EventBridgeConfiguration at once, got \
         {status} with {read}"
    );
}

/// `cloudfront:CreateDistribution` over `bucket` as a plain S3 origin, answering its id.
async fn create_distribution(router: &MultiServiceRouter, region: &str, bucket: &str) -> String {
    let body = format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>cross-region-invalidation-{bucket}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items><Origin>\
         <Id>origin-bucket</Id>\
         <DomainName>{bucket}.s3.{region}.amazonaws.com</DomainName>\
         <S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>origin-bucket</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <ForwardedValues><QueryString>false</QueryString>\
         <Cookies><Forward>none</Forward></Cookies></ForwardedValues>\
         <MinTTL>0</MinTTL>\
         </DefaultCacheBehavior>\
         <Comment>the distribution an object write invalidates</Comment>\
         <Enabled>true</Enabled>\
         </DistributionConfig>"
    );
    let (status, created) =
        cloudfront(router, "POST", &format!("/{API_VERSION}/distribution"), &body).await;
    assert_eq!(
        status, 201,
        "setup: CreateDistribution must succeed, got {status} with {created}"
    );
    let id = element(&created, "Id");
    assert!(
        !id.is_empty(),
        "setup: the created distribution reports no Id: {created}"
    );
    id
}

/// Wait until `GetDistribution` reports `distribution` `Deployed` — the terminal status a client
/// polls for before it goes on. The propagation's span is CloudFront's own, so nothing here sleeps
/// a fixed span on its behalf.
async fn wait_until_deployed(router: &MultiServiceRouter, case: &str, distribution: &str) {
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let (status, read) = cloudfront(
            router,
            "GET",
            &format!("/{API_VERSION}/distribution/{distribution}"),
            "",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetDistribution({distribution}) must answer 200, got {status} with \
             {read}"
        );
        let reported = element(&read, "Status");
        if reported == DEPLOYED {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the distribution {distribution} must reach {DEPLOYED}, last reported \
             {reported:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The document a role's inline policy carries to let the handler submit an invalidation of
/// `distribution` — a distribution's ARN carrying no Region, CloudFront being global.
fn invalidation_policy(distribution: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [INVALIDATE_ACTION],
            "Resource": format!("arn:aws:cloudfront::{ACCOUNT}:distribution/{distribution}"),
        }],
    })
    .to_string()
}

/// The execution role, provisioned the way a client provisions one: `CreateRole` with the trust
/// policy, `AttachRolePolicy` for AWS's managed execution-role policy, and `PutRolePolicy` for the
/// invalidation grant. Answers the ARN IAM minted, read off IAM's own answer.
async fn create_execution_role(
    router: &MultiServiceRouter,
    case: &str,
    role: &str,
    distribution: &str,
) -> String {
    let (status, body) = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", role),
            ("AssumeRolePolicyDocument", LAMBDA_TRUST),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role:?}) must answer 200, got {status} with {body}"
    );
    let arn = element(&body, "Arn");
    assert!(
        !arn.is_empty(),
        "case {case:?}: CreateRole({role:?}) reports no Arn: {body}"
    );
    let (status, body) = iam(
        router,
        "AttachRolePolicy",
        &[("RoleName", role), ("PolicyArn", BASIC_EXECUTION)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AttachRolePolicy({role:?}) must answer 200, got {status} with {body}"
    );
    let (status, body) = iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", role),
            ("PolicyName", ROLE_POLICY),
            ("PolicyDocument", &invalidation_policy(distribution)),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy({role:?}) must answer 200, got {status} with {body}"
    );
    arn
}

/// The one-resource estate that turns the handler SOURCE into a deployment package this emulator
/// can run, running as the role IAM minted above — named by its literal ARN, so nothing about the
/// role is declared.
fn function_estate(function: &str, role_arn: &str, distribution: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Invalidator": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": function,
                    "Runtime": "python3.12",
                    "Handler": "index.lambda_handler",
                    "Role": role_arn,
                    "Timeout": 30,
                    "Code": {
                        "ZipFile": INVALIDATING_HANDLER.replace("__DISTRIBUTION__", distribution),
                    },
                },
            },
        },
    })
    .to_string()
}

/// Deploy `template` as `stack` in `region` and wait for `CREATE_COMPLETE`.
async fn deployed(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    stack: &str,
    template: &str,
) {
    let (status, body) = cloudformation(
        router,
        region,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack({stack:?}) must be accepted, got {status} with {body}"
    );
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let (status, described) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks({stack:?}) must answer 200, got {status} with \
             {described}"
        );
        let reported = element(&described, "StackStatus");
        if reported == CREATE_COMPLETE {
            return;
        }
        assert!(
            Instant::now() < deadline && !reported.ends_with("_FAILED"),
            "case {case:?}: the estate {stack:?} must reach {CREATE_COMPLETE}, last reported \
             {reported:?} with {described}"
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Wait until `GetFunctionConfiguration` reports `function` `Active`, which is where a client
/// polls for a created function's readiness, and answer the ARN Lambda holds for it — read back
/// from the service rather than built here. The activation's span is Lambda's own, so nothing here
/// sleeps a fixed span on its behalf.
async fn active_function_arn(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    function: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let (status, read) = lambda(
            router,
            region,
            "GET",
            &format!("{FUNCTIONS_URI}/{function}/configuration"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetFunctionConfiguration({function:?}) must answer 200, got {status} \
             with {read}"
        );
        if read["State"].as_str() == Some(ACTIVE) {
            return read["FunctionArn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the active function reports no ARN: {read}")
                })
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the function {function:?} must reach {ACTIVE}, last reported {read}"
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// `lambda:AddPermission` for the EventBridge service principal, scoped by `SourceArn` to the
/// deliveries of `rule_arn` — the statement a rule's handover to a function target needs.
async fn grant_events_invoke(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    granted: (&str, &str),
) {
    let (function, rule_arn) = granted;
    let (status, body) = lambda(
        router,
        region,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/policy"),
        Some(json!({
            "StatementId": "AllowEventBridgeInvoke",
            "Action": INVOKE_ACTION,
            "Principal": EVENTS_PRINCIPAL,
            "SourceArn": rule_arn,
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: AddPermission({function:?}) must answer 201, got {status} with {body}"
    );
}

/// Every invalidation CloudFront holds for `distribution`, as the paths its batch named and the
/// status it reports, keyed by the batch's own `CallerReference` — read through the service's own
/// `ListInvalidations` and `GetInvalidation`, which is where an invalidation has to exist.
async fn invalidations(
    router: &MultiServiceRouter,
    distribution: &str,
) -> BTreeMap<String, (Vec<String>, String)> {
    let (status, listed) = cloudfront(
        router,
        "GET",
        &format!("/{API_VERSION}/distribution/{distribution}/invalidation"),
        "",
    )
    .await;
    assert_eq!(
        status, 200,
        "ListInvalidations({distribution}) must answer 200, got {status} with {listed}"
    );
    let mut held = BTreeMap::new();
    for id in elements(&listed, "Id") {
        let (status, read) = cloudfront(
            router,
            "GET",
            &format!("/{API_VERSION}/distribution/{distribution}/invalidation/{id}"),
            "",
        )
        .await;
        assert_eq!(
            status, 200,
            "GetInvalidation({id}) must answer 200, got {status} with {read}"
        );
        held.insert(
            element(&read, "CallerReference"),
            (elements(&read, "Path"), element(&read, "Status")),
        );
    }
    held
}

/// Look for an invalidation of `distribution` whose batch names exactly `[path]` for as long as
/// `within`, answering its status as soon as one is held — and `None` when none ever is.
async fn invalidation_for(
    router: &MultiServiceRouter,
    distribution: &str,
    path: &str,
    within: Duration,
) -> Option<String> {
    let wanted = vec![path.to_string()];
    let deadline = Instant::now() + within;
    loop {
        let held = invalidations(router, distribution).await;
        if let Some((_paths, status)) = held.into_values().find(|(paths, _)| *paths == wanted) {
            return Some(status);
        }
        if Instant::now() >= deadline {
            return None;
        }
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// WHICH member of the published envelope a row's rule scopes itself to the source bucket by —
/// the two forms a client writes for this chain, both of which the envelope has to carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// `resources`, which lists the bucket's own ARN.
    Resources,
    /// `detail.bucket.name`, the bucket's name nested inside the event's detail.
    DetailBucketName,
}

impl Scope {
    /// The pattern a rule carries to match this chain's events scoped to `bucket`: the source, the
    /// detail-type and this scope's own member.
    fn pattern(self, bucket: &str) -> String {
        let mut pattern = json!({"source": [S3_SOURCE], "detail-type": [OBJECT_CREATED]});
        match self {
            Self::Resources => pattern["resources"] = json!([bucket_arn(bucket)]),
            Self::DetailBucketName => pattern["detail"] = json!({"bucket": {"name": [bucket]}}),
        }
        pattern.to_string()
    }
}

/// Which hop of the chain a row breaks and then repairs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// The function carries no resource-based statement for the EventBridge principal, so the
    /// rule's handover is withheld by the function's own policy; the repair is `AddPermission`.
    NoInvokeGrant,
    /// The rule's pattern names ANOTHER bucket under the member it is scoped by, so this bucket's
    /// event matches nothing; the repair is a `PutRule` carrying this bucket's own.
    PatternNamesAnotherBucket,
}

/// One row: the Region it is driven in, its own bucket, rule, function, role and estate, the
/// member its rule is scoped by, the hop it repairs, and the keys written on either side of it.
struct Row {
    case: &'static str,
    /// The Region every regional call of this row is made in — the one dimension CloudFront's and
    /// IAM's own calls do not follow, those services being global.
    region: &'static str,
    bucket: &'static str,
    rule: &'static str,
    function: &'static str,
    role: &'static str,
    stack: &'static str,
    /// Which member of the envelope the row's rule is scoped to the bucket by.
    scope: Scope,
    /// The key written BEFORE the repair, whose event the broken chain must withhold, and the one
    /// written after it, whose event the repaired chain must carry — differing in FORM, which is
    /// what the invalidated path is made of.
    before: &'static str,
    after: &'static str,
    fault: Fault,
}

const ROWS: &[Row] = &[
    Row {
        case: "the target function's resource policy withholds the EventBridge principal",
        region: "us-east-1",
        bucket: "cross-region-no-grant-origin",
        rule: "cross-region-no-grant-rule",
        function: "cross-region-no-grant-invalidator",
        role: "cross-region-no-grant-role",
        stack: "xsvc-cross-region-no-grant",
        scope: Scope::DetailBucketName,
        before: "no-permission/object.txt",
        after: "with-permission/object.txt",
        fault: Fault::NoInvokeGrant,
    },
    Row {
        case: "the rule's pattern names another bucket's ARN, in another Region",
        region: "us-west-2",
        bucket: "cross-region-wrong-arn-origin",
        rule: "cross-region-wrong-arn-rule",
        function: "cross-region-wrong-arn-invalidator",
        role: "cross-region-wrong-arn-role",
        stack: "xsvc-cross-region-wrong-arn",
        scope: Scope::Resources,
        before: "wrong-arn/edge/app.bundle-v1.min.js",
        after: "correct-arn/edge/assets/app.bundle-v2.min.js",
        fault: Fault::PatternNamesAnotherBucket,
    },
    Row {
        case: "the resource policy withholds the principal, in a Region on another continent",
        region: "eu-west-1",
        bucket: "cross-region-regional-no-grant-origin",
        rule: "cross-region-regional-no-grant-rule",
        function: "cross-region-regional-no-grant-invalidator",
        role: "cross-region-regional-no-grant-role",
        stack: "xsvc-cross-region-regional-no-grant",
        scope: Scope::Resources,
        before: "regional/no-permission/object.txt",
        after: "regional/with-permission/deeply/nested-asset.v2.css",
        fault: Fault::NoInvokeGrant,
    },
];

/// The whole chain, in each row's own Region: every step of the provisioning settles on its own,
/// the hop a row leaves broken withholds the write made while it stood, and the repair carries the
/// next write all the way to the distribution's invalidation.
#[tokio::test]
async fn a_chain_settles_and_then_delivers_in_each_region() {
    let router = build_router();

    for row in ROWS {
        let case = row.case;
        let region = row.region;
        create_event_bridge_bucket(&router, region, case, row.bucket).await;
        // One distribution per row, over that row's own bucket: the distribution is CloudFront's
        // global record whatever Region its origin bucket is in.
        let distribution = create_distribution(&router, region, row.bucket).await;
        wait_until_deployed(&router, case, &distribution).await;
        let role_arn = create_execution_role(&router, case, row.role, &distribution).await;
        deployed(
            &router,
            region,
            case,
            row.stack,
            &function_estate(row.function, &role_arn, &distribution),
        )
        .await;
        let function_arn = active_function_arn(&router, region, case, row.function).await;

        let broken_bucket = if row.fault == Fault::PatternNamesAnotherBucket {
            ANOTHER_BUCKET
        } else {
            row.bucket
        };
        let ruled = events(
            &router,
            region,
            case,
            "PutRule",
            &json!({
                "Name": row.rule,
                "EventPattern": row.scope.pattern(broken_bucket),
                "State": "ENABLED",
            }),
        )
        .await;
        let rule_arn = ruled["RuleArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: PutRule reports no RuleArn: {ruled}"))
            .to_string();
        let wired = events(
            &router,
            region,
            case,
            "PutTargets",
            &json!({
                "Rule": row.rule,
                "Targets": [{"Id": "invalidator", "Arn": function_arn}],
            }),
        )
        .await;
        assert_eq!(
            wired["FailedEntryCount"],
            json!(0),
            "case {case:?}: the target must be accepted, got {wired}"
        );
        if row.fault != Fault::NoInvokeGrant {
            grant_events_invoke(&router, region, case, (row.function, &rule_arn)).await;
        }

        // The write made while the fault stands reaches no handler, so nothing is invalidated for
        // it. This window is a BOUND on the wait, not a measurement: a delivery that arrived after
        // it would still be caught by the re-check at the end of the row.
        let (status, body) = s3(
            &router,
            region,
            "PUT",
            &format!("/{}/{}", row.bucket, row.before),
            "the object written while the chain is broken",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutObject({:?}) must succeed, got {status} with {body}",
            row.before
        );
        let withheld_path = format!("/{}", row.before);
        let withheld = invalidation_for(&router, &distribution, &withheld_path, QUIET_BUDGET).await;
        assert_eq!(
            withheld, None,
            "case {case:?}: the chain is broken, so the write of {:?} must invalidate nothing, \
             got {withheld:?}",
            row.before
        );

        // The repair, which touches ONLY the hop the row broke.
        match row.fault {
            Fault::NoInvokeGrant => {
                grant_events_invoke(&router, region, case, (row.function, &rule_arn)).await;
            }
            Fault::PatternNamesAnotherBucket => {
                events(
                    &router,
                    region,
                    case,
                    "PutRule",
                    &json!({
                        "Name": row.rule,
                        "EventPattern": row.scope.pattern(row.bucket),
                        "State": "ENABLED",
                    }),
                )
                .await;
            }
        }

        // BACKED: the invalidation is CloudFront's own record, read through CloudFront's own API
        // rather than out of anything the handler said.
        let (status, body) = s3(
            &router,
            region,
            "PUT",
            &format!("/{}/{}", row.bucket, row.after),
            "the object whose event the repaired chain carries",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutObject({:?}) must succeed, got {status} with {body}",
            row.after
        );
        let wanted = format!("/{}", row.after);
        let found = invalidation_for(&router, &distribution, &wanted, DELIVERY_BUDGET).await;
        let reported = match found {
            Some(status) => status,
            None => {
                // What CloudFront does hold, so a failure here names the absence rather than only
                // reporting one.
                let held = invalidations(&router, &distribution).await;
                panic!(
                    "case {case:?}: the repaired chain must invalidate {wanted:?} for the write \
                     of {:?}, got none; the invalidations held: {held:?}",
                    row.after
                )
            }
        };
        assert!(
            reported == IN_PROGRESS || reported == COMPLETED,
            "case {case:?}: the invalidation of {wanted:?} must report {IN_PROGRESS} or \
             {COMPLETED}, got {reported:?}"
        );

        // The withheld event is not re-delivered by the repair: what it would have invalidated is
        // still absent.
        let still = invalidation_for(&router, &distribution, &withheld_path, Duration::ZERO).await;
        assert_eq!(
            still, None,
            "case {case:?}: the repair must not re-deliver the event published before it, got \
             {still:?}"
        );
    }
}
