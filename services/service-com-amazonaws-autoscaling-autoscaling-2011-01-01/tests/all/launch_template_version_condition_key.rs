// SPDX-License-Identifier: CC0-1.0

//! WHICH requests a grant conditioned on a PINNED launch-template version reaches — the
//! authorization decision taken before a group's launch source is stored.
//!
//! The rule under test: an Auto Scaling action that configures a group's launch source is
//! judged under the request's own condition key for whether it states a particular
//! launch-template VERSION — `autoscaling:LaunchTemplateVersionSpecified`, a boolean compared
//! under IAM's `Bool` operator. A specification takes "the version number, `$Latest`, or
//! `$Default` … The default value is `$Default`"
//! (`smithy_query(query="doc",shape="LaunchTemplateSpecification",member="Version")`), so the
//! key holds `true` exactly when every launch template the request names carries a version
//! NUMBER, `false` when any of them floats on one of those two words (a member left out among
//! them), and nothing at all when the request names no launch template. A grant written under
//! that condition therefore covers exactly the requests whose value satisfies it, and every
//! other one falls to IAM's default deny: HTTP 403 `AccessDenied` naming the signing session,
//! the action and the group's own ARN, with nothing stored.
//!
//! The rows span what that rule generalises over: the VERSION selector the request states (a
//! number, each of the two words, the member left out, and a second template pinned beside one
//! that floats), the SENSE the grant is written in (`true` and `false`, so the key is read as a
//! value and not as a fixed answer), WHICH member names the template, and the OPERATION — the
//! create, the update and the refresh, each of which configures the launch source a group
//! launches from.
//!
//! Every row reads the group back as the account's own credential, so no row can pass on a
//! refusal that still configured the group.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts_service;

use crate::support::{
    borrowed, create_launch_template, emulator_with_iam, form_encode, iam_query, list_members, p,
    query, seed_subnets, tag_value, xml_unescape, SeededSubnet, REGION,
};

/// The condition key this service publishes about the launch-template version a request names,
/// the error code it refuses an unauthorized caller with and the status that arrives under —
/// written out here rather than imported, so a wrong constant in the implementation cannot make
/// a row pass.
const VERSION_SPECIFIED_KEY: &str = "autoscaling:LaunchTemplateVersionSpecified";
const ACCESS_DENIED: &str = "AccessDenied";
const FORBIDDEN: u16 = 403;

/// The access key id the account's own published credential presents: a key neither STS nor
/// IAM holds a record for, which is the position AWS account root credentials are in.
const ACCOUNT_KEY_ID: &str = "AKIAIOSFODNN7EXAMPLE";

/// The API versions a client sends in each service's query body.
const AUTOSCALING_API_VERSION: &str = "2011-01-01";
const STS_API_VERSION: &str = "2011-06-15";

/// The emulator these rows drive: the shared four-service router — Auto Scaling beside Amazon
/// EC2, Elastic Load Balancing v2 and IAM on ONE engine — with STS mounted beside them, since
/// the caller a decision is taken for is the session STS minted the request's key for.
fn authorized_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (mut router, engine) = emulator_with_iam();
    router.register_service(sts_service::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// One query-protocol call to `service`, presented as signed by the access key id `akid` — the
/// only place the credential appears on the wire, and so what the service reads the caller's
/// identity from.
async fn signed_query(
    router: &MultiServiceRouter,
    service: &str,
    api_version: &str,
    akid: &str,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={api_version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let host = format!("{service}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host.clone())
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={akid}/20260101/{REGION}/{service}/aws4_request, \
                 SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed query request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One Auto Scaling call signed by the session key `akid`.
async fn autoscaling_as(
    router: &MultiServiceRouter,
    akid: &str,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    signed_query(
        router,
        "autoscaling",
        AUTOSCALING_API_VERSION,
        akid,
        action,
        params,
    )
    .await
}

/// The document a row's session carries: every Auto Scaling action and the Amazon EC2 launch a
/// group pointed at a launch template asks for, the Auto Scaling half conditioned on the key
/// holding `sense` — so the ONLY thing that decides a row is the version its request states.
fn conditioned_grant(sense: bool) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[
            {{"Effect":"Allow","Action":"autoscaling:*","Resource":"*",
              "Condition":{{"Bool":{{"{VERSION_SPECIFIED_KEY}":"{sense}"}}}}}},
            {{"Effect":"Allow","Action":"ec2:RunInstances","Resource":"*"}}]}}"#
    )
}

/// Create the role `role_name` carrying `document` as its only inline policy, then assume it:
/// answers the session's access key id and the ARN `sts:GetCallerIdentity` reports for it, which
/// a refusal must name.
async fn session_of(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    document: &str,
) -> (String, String) {
    let account = engine::emulator_account_id();
    let trust = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"arn:aws:iam::{account}:root"}},"Action":"sts:AssumeRole"}}]}}"#
    );
    let (status, created) = iam_query(
        router,
        "CreateRole",
        &[
            p("RoleName", role_name),
            p("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the role must be created, got {status} {created}"
    );
    let (status, put) = iam_query(
        router,
        "PutRolePolicy",
        &[
            p("RoleName", role_name),
            p("PolicyName", "pinned-version-grant"),
            p("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the inline policy must be stored, got {status} {put}"
    );
    let (status, assumed) = signed_query(
        router,
        "sts",
        STS_API_VERSION,
        ACCOUNT_KEY_ID,
        "AssumeRole",
        &[
            p("RoleArn", format!("arn:aws:iam::{account}:role/{role_name}")),
            p("RoleSessionName", format!("{role_name}-session")),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the role must be assumable, got {status} {assumed}"
    );
    let akid = tag_value(&assumed, "AccessKeyId");
    let arn = tag_value(&assumed, "Arn");
    assert!(
        !akid.is_empty() && !arn.is_empty(),
        "case {case:?}: the session must report its key and its ARN, got {assumed}"
    );
    (akid, arn)
}

/// The ARN a decision about the group `name` is taken on when the account holds no group under
/// that name — the position a group being CREATED is in, where the id segment is the wildcard
/// IAM itself writes for an id a request does not state.
fn unresolved_group_arn(name: &str) -> String {
    engine::emulator_arn(
        "autoscaling",
        REGION,
        &format!("autoScalingGroup:*:autoScalingGroupName/{name}"),
    )
}

/// The sentence this service refuses a caller no readable statement permits with: the principal
/// the credential speaks for, the action, the resource the decision was taken on and which of
/// IAM's rules withheld the grant. Written out here rather than imported, so a wrong constant in
/// the implementation cannot make a row pass.
fn no_allow_message(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: autoscaling:{action} on resource: \
         {resource} because no identity-based policy allows the autoscaling:{action} action"
    )
}

/// Judge one answered call: a covered one is served, and one outside the grant answers 403
/// `AccessDenied` with the sentence naming the session, the action and the group's ARN.
fn judge(
    case: &str,
    action: &str,
    principal: &str,
    group_arn: &str,
    served: bool,
    answered: &(u16, String),
) {
    let (status, body) = answered;
    if served {
        assert_eq!(
            *status, 200,
            "case {case:?} / {action}: the covered call must be served, got {status} {body}"
        );
        return;
    }
    assert_eq!(
        *status, FORBIDDEN,
        "case {case:?} / {action}: the call outside the grant must be refused, got {status} {body}"
    );
    let code = tag_value(body, "Code");
    assert_eq!(
        code, ACCESS_DENIED,
        "case {case:?} / {action}: expected {ACCESS_DENIED}, got {body}"
    );
    let expected = no_allow_message(principal, action, group_arn);
    let reported = xml_unescape(&tag_value(body, "Message"));
    assert_eq!(
        reported, expected,
        "case {case:?} / {action}: expected {expected:?}, got {reported:?}"
    );
}

/// The parameters of a group that holds no capacity, so nothing is launched and the row is
/// about the configuration alone.
fn group_params(name: &str, subnet: &SeededSubnet) -> Vec<(String, String)> {
    vec![
        p("AutoScalingGroupName", name),
        p("MinSize", "0"),
        p("MaxSize", "1"),
        p("DesiredCapacity", "0"),
        p("VPCZoneIdentifier", subnet.id.clone()),
    ]
}

/// Whether the account holds a group under `name`, read as the account's own credential.
async fn group_held(router: &MultiServiceRouter, case: &str, name: &str) -> bool {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read-back of {name:?} expected 200, got {status} {body}"
    );
    !list_members(&body, "AutoScalingGroups").is_empty()
}

/// Which member of the request names the launch template the group launches from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// The group's own `LaunchTemplate`.
    Own,
    /// The launch template of a `MixedInstancesPolicy`.
    Policy,
}

impl Named {
    /// The parameter prefix the specification's members hang off, under `prefix` — the
    /// request's own launch source for a create or an update, and the desired configuration's
    /// for a refresh.
    fn specification(self, prefix: &str) -> String {
        match self {
            Self::Own => format!("{prefix}LaunchTemplate"),
            Self::Policy => format!(
                "{prefix}MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification"
            ),
        }
    }
}

/// The parameters naming the launch template `id` at `version` through `named`.
fn launch_source_params(
    named: Named,
    prefix: &str,
    id: &str,
    version: Option<&str>,
) -> Vec<(String, String)> {
    let specification = named.specification(prefix);
    let mut params = vec![p(&format!("{specification}.LaunchTemplateId"), id)];
    if let Some(version) = version {
        params.push(p(&format!("{specification}.Version"), version));
    }
    params
}

/// One row: the case, the version selector the request states, and whether a grant conditioned
/// on the key holding `true` covers it. The same row read against a grant conditioned on
/// `false` is covered exactly when this is not.
struct Row {
    case: &'static str,
    /// The `Version` the specification carries; `None` leaves the member out.
    version: Option<&'static str>,
    /// Whether the request states a particular version of every template it names.
    specified: bool,
}

/// Every version selector a row drives the rule through: the two words the model documents, a
/// version NUMBER, and the member left out — which the model documents as `$Default`.
const ROWS: &[Row] = &[
    Row {
        case: "a version number",
        version: Some("1"),
        specified: true,
    },
    Row {
        case: "the $Latest alias",
        version: Some("$Latest"),
        specified: false,
    },
    Row {
        case: "the $Default alias",
        version: Some("$Default"),
        specified: false,
    },
    Row {
        case: "no version member at all",
        version: None,
        specified: false,
    },
];

/// RULE: a create whose grant is conditioned on the launch-template version being specified is
/// served exactly when the request states a version NUMBER for the template it names, and a
/// create whose grant is conditioned the other way is served exactly when it does not — so the
/// key is read off the request's own member, whichever member names the template.
#[tokio::test]
async fn a_pinned_version_condition_decides_the_create() {
    let (router, engine) = authorized_emulator();
    let subnets = seed_subnets(&engine, 1);
    let (template_id, _) = create_launch_template(&router, "lt-pinned-version").await;

    for (sense_index, sense) in [true, false].iter().enumerate() {
        let (akid, principal) = session_of(
            &router,
            "the grant's sense",
            &format!("pinned-version-role-{sense_index}"),
            &conditioned_grant(*sense),
        )
        .await;
        for (row_index, row) in ROWS.iter().enumerate() {
            for (named_index, named) in [Named::Own, Named::Policy].iter().enumerate() {
                let case = format!(
                    "a grant conditioned on the key holding {sense}, a request stating {} \
                     through {named:?}",
                    row.case
                );
                let name = format!("asg-pinned-{sense_index}-{row_index}-{named_index}");
                let mut params = group_params(&name, &subnets[0]);
                params.extend(launch_source_params(*named, "", &template_id, row.version));
                let answered =
                    autoscaling_as(&router, &akid, "CreateAutoScalingGroup", &params).await;
                let served = row.specified == *sense;
                judge(
                    &case,
                    "CreateAutoScalingGroup",
                    &principal,
                    &unresolved_group_arn(&name),
                    served,
                    &answered,
                );
                let held = group_held(&router, &case, &name).await;
                assert_eq!(
                    held, served,
                    "case {case:?}: after the create the account must hold the group: \
                     {served}, got {held}"
                );
            }
        }
    }
}

/// RULE: a request that names SEVERAL launch templates states a particular version only when
/// every one of them does — a template left floating among pinned ones is a version the request
/// did not pin — and a request naming NO launch template states no value for the key at all, so
/// a grant conditioned on it covers neither.
#[tokio::test]
async fn the_key_covers_every_template_the_request_names() {
    let (router, engine) = authorized_emulator();
    let subnets = seed_subnets(&engine, 1);
    let (first, _) = create_launch_template(&router, "lt-pinned-first").await;
    let (second, _) = create_launch_template(&router, "lt-pinned-second").await;
    let (akid, principal) = session_of(
        &router,
        "a grant conditioned on a pinned version",
        "pinned-version-many-role",
        &conditioned_grant(true),
    )
    .await;

    /// One row: the case, the version each of the two templates the policy names carries, and
    /// whether the grant covers the request.
    type ManyRow = (&'static str, Option<&'static str>, Option<&'static str>, bool);
    let rows: &[ManyRow] = &[
        (
            "both templates pinned to a version number",
            Some("1"),
            Some("1"),
            true,
        ),
        (
            "the policy's template pinned and its override floating",
            Some("1"),
            Some("$Latest"),
            false,
        ),
        (
            "the policy's template floating and its override pinned",
            Some("$Default"),
            Some("1"),
            false,
        ),
    ];

    for (row_index, (case, policy_version, override_version, served)) in rows.iter().enumerate() {
        let name = format!("asg-pinned-many-{row_index}");
        let mut params = group_params(&name, &subnets[0]);
        params.extend(launch_source_params(
            Named::Policy,
            "",
            &first,
            *policy_version,
        ));
        params.push(p(
            "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1.LaunchTemplateSpecification\
             .LaunchTemplateId",
            second.clone(),
        ));
        if let Some(version) = override_version {
            params.push(p(
                "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1\
                 .LaunchTemplateSpecification.Version",
                *version,
            ));
        }
        let answered = autoscaling_as(&router, &akid, "CreateAutoScalingGroup", &params).await;
        judge(
            case,
            "CreateAutoScalingGroup",
            &principal,
            &unresolved_group_arn(&name),
            *served,
            &answered,
        );
        let held = group_held(&router, case, &name).await;
        assert_eq!(
            held, *served,
            "case {case:?}: after the create the account must hold the group: {served}, got {held}"
        );
    }

    // A request naming no launch template at all states no value for the key, so the grant does
    // not cover it: the decision is taken before the request's members are weighed, which is why
    // a request carrying no launch source is refused here rather than told what to name.
    let name = "asg-pinned-no-template";
    let case = "a request naming no launch template at all";
    let answered = autoscaling_as(
        &router,
        &akid,
        "CreateAutoScalingGroup",
        &group_params(name, &subnets[0]),
    )
    .await;
    judge(
        case,
        "CreateAutoScalingGroup",
        &principal,
        &unresolved_group_arn(name),
        false,
        &answered,
    );
    let held = group_held(&router, case, name).await;
    assert!(
        !held,
        "case {case:?}: the refused create must store no group, got {held}"
    );
}

/// RULE: the same decision is taken by the UPDATE that replaces a group's launch source and by
/// the REFRESH that moves the group onto a desired configuration, each judged against the
/// group's own ARN under the version its own request states.
#[tokio::test]
async fn a_pinned_version_condition_decides_the_update_and_the_refresh() {
    let (router, engine) = authorized_emulator();
    let subnets = seed_subnets(&engine, 1);
    let (template_id, _) = create_launch_template(&router, "lt-pinned-moved").await;
    let (akid, principal) = session_of(
        &router,
        "a grant conditioned on a pinned version",
        "pinned-version-move-role",
        &conditioned_grant(true),
    )
    .await;

    for (row_index, row) in ROWS.iter().enumerate() {
        // Each row gets its own pair of groups, created by the account on the same template with
        // no version member, so what the row decides is the version ITS request states.
        let updated = format!("asg-pinned-update-{row_index}");
        let refreshed = format!("asg-pinned-refresh-{row_index}");
        let mut group_arns = Vec::new();
        for name in [&updated, &refreshed] {
            let mut created = group_params(name, &subnets[0]);
            created.push(p("LaunchTemplate.LaunchTemplateId", template_id.clone()));
            let (status, body) =
                query(&router, "CreateAutoScalingGroup", &borrowed(&created)).await;
            assert_eq!(
                status, 200,
                "case {:?}: the account's own create must be served, got {status} {body}",
                row.case
            );
            group_arns.push(reported_group_arn(&router, row.case, name).await);
        }

        let case = format!("an update stating {}", row.case);
        let mut update = vec![p("AutoScalingGroupName", updated.clone())];
        update.extend(launch_source_params(
            Named::Own,
            "",
            &template_id,
            row.version,
        ));
        update.push(p("MaxSize", "2"));
        let answered = autoscaling_as(&router, &akid, "UpdateAutoScalingGroup", &update).await;
        judge(
            &case,
            "UpdateAutoScalingGroup",
            &principal,
            &group_arns[0],
            row.specified,
            &answered,
        );
        let max_size = reported_max_size(&router, &case, &updated).await;
        let wanted = if row.specified { "2" } else { "1" };
        assert_eq!(
            max_size, wanted,
            "case {case:?}: after the update the group {updated:?} must report MaxSize \
             {wanted:?}, got {max_size:?}"
        );

        let case = format!("a refresh stating {}", row.case);
        let mut refresh = vec![p("AutoScalingGroupName", refreshed.clone())];
        refresh.extend(launch_source_params(
            Named::Own,
            "DesiredConfiguration.",
            &template_id,
            row.version,
        ));
        let answered = autoscaling_as(&router, &akid, "StartInstanceRefresh", &refresh).await;
        judge(
            &case,
            "StartInstanceRefresh",
            &principal,
            &group_arns[1],
            row.specified,
            &answered,
        );
        let started = refreshes_of(&router, &case, &refreshed).await;
        let wanted = usize::from(row.specified);
        assert_eq!(
            started, wanted,
            "case {case:?}: after the refresh the group {refreshed:?} must hold {wanted} \
             refresh(es), got {started}"
        );
    }
}

/// The ARN the group `name` reports, read as the account's own credential — the resource a
/// decision about an existing group is taken on, and what its refusal names.
async fn reported_group_arn(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read-back of {name:?} expected 200, got {status} {body}"
    );
    let arn = tag_value(&body, "AutoScalingGroupARN");
    assert!(
        !arn.is_empty(),
        "case {case:?}: the group {name:?} must report its own ARN, got {body}"
    );
    arn
}

/// The maximum size the group `name` reports, read as the account's own credential.
async fn reported_max_size(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read-back of {name:?} expected 200, got {status} {body}"
    );
    tag_value(&body, "MaxSize")
}

/// How many instance refreshes the group `name` holds, read as the account's own credential —
/// what tells a refused row that nothing was started.
async fn refreshes_of(router: &MultiServiceRouter, case: &str, name: &str) -> usize {
    let (status, body) = query(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read-back of {name:?}'s refreshes expected 200, got {status} {body}"
    );
    list_members(&body, "InstanceRefreshes").len()
}
