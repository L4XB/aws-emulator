// SPDX-License-Identifier: CC0-1.0

//! WHICH Auto Scaling groups a tag-scoped grant reaches — the authorization decision taken
//! before a group-scoped operation reads or writes anything.
//!
//! The RULE under test: an action IAM judges against the ARN of a resource is decided under
//! that resource's own condition context, and the tags the resource carries are the values of
//! its resource-tag condition keys — both the global `aws:ResourceTag/<key>`, which lets a
//! policy "control access to Amazon Web Services resources based on the tags on those
//! resources", and this service's own spelling of the same family,
//! `autoscaling:ResourceTag/<key>`, which filters access by the tags attached to an Auto
//! Scaling group. So a grant written under a condition over a resource tag reaches exactly the
//! groups whose own tags satisfy that condition, whichever spelling it names: one that
//! satisfies it is SERVED and its change is stored, and one that does not is refused HTTP 403
//! `AccessDenied` naming the signing session, the action and the group's own ARN, with the
//! group left exactly as it was.
//!
//! The rows span what that rule generalises over:
//!
//! * the TAGS the addressed group carries — the condition's value, another value, no tag under
//!   the key at all, and an empty value — and the tags it carries AFTER a later write moves
//!   them, since the decision reads them at the instant of the call;
//! * the SPELLING the grant names the family under, the global one and this service's own;
//! * the CONDITION the grant is written under — equality, a wildcard match, a negated
//!   comparison, the `IfExists` spelling and an existence test — since what a group carrying no
//!   tag under the key settles is the operator's own absence rule, and only a decision that
//!   reads the group's tags can take it;
//! * the OPERATION, over four group-scoped actions, so the decision belongs to every action
//!   judged against a group and not to the one the report was filed about.
//!
//! Every row reads the group back as the account's own credential, so no row can pass on a
//! refusal that still changed the group.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts_service;

use crate::support::{
    borrowed, emulator_with_iam, form_encode, iam_query, p, query, seed_subnets, tag_value,
    xml_unescape, REGION,
};

/// The error code Amazon EC2 Auto Scaling refuses an unauthorized caller with, and the status
/// it arrives under — written out here rather than imported, so a wrong constant in the
/// implementation cannot make a row pass.
const ACCESS_DENIED: &str = "AccessDenied";
const FORBIDDEN: u16 = 403;

/// The access key id the account's own published credential presents: a key neither STS nor
/// IAM holds a record for, which is the position AWS account root credentials are in.
const ACCOUNT_KEY_ID: &str = "AKIAIOSFODNN7EXAMPLE";

/// The API versions a client sends in each service's query body.
const AUTOSCALING_API_VERSION: &str = "2011-01-01";
const STS_API_VERSION: &str = "2011-06-15";

/// The launch template every group of this suite launches from — one the harness seeds into
/// the account's own Amazon EC2 store.
const TEMPLATE: &str = "lt-1";

/// The tag key the grants of this suite are scoped by, and the value in scope.
const SCOPE_KEY: &str = "env";
const IN_SCOPE_VALUE: &str = "prod";

/// The emulator these rows drive: the shared router — Auto Scaling beside Amazon EC2, Elastic
/// Load Balancing v2 and IAM on ONE engine — with STS mounted beside them, since the caller a
/// decision is taken for is the session STS minted the request's key for.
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

/// An identity-based document allowing every Auto Scaling action over every resource UNDER
/// `condition`, which is the whole of what scopes the grant.
fn conditioned_grant(condition: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"autoscaling:*","Resource":"*","Condition":{condition}}}]}}"#
    )
}

/// Create the IAM user `user_name` carrying the inline policy `document` and one access key:
/// answers that key's id and the user's own ARN, which a refusal of a request signed with the
/// key must name.
async fn user_of(
    router: &MultiServiceRouter,
    case: &str,
    user_name: &str,
    document: &str,
) -> (String, String) {
    let (status, created) = iam_query(router, "CreateUser", &[p("UserName", user_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the user must be created, got {status} {created}"
    );
    let arn = tag_value(&created, "Arn");
    let (status, put) = iam_query(
        router,
        "PutUserPolicy",
        &[
            p("UserName", user_name),
            p("PolicyName", "tag-scoped-grant"),
            p("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the inline policy must be stored, got {status} {put}"
    );
    let (status, key) = iam_query(router, "CreateAccessKey", &[p("UserName", user_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the user's access key must be created, got {status} {key}"
    );
    let akid = tag_value(&key, "AccessKeyId");
    assert!(
        !akid.is_empty() && !arn.is_empty(),
        "case {case:?}: the user must report its key and its ARN, got {created} {key}"
    );
    (akid, arn)
}

/// Create the role `role_name` carrying the inline policy `document`, then assume it: answers
/// the session's access key id and the ARN `sts:GetCallerIdentity` reports for it, which a
/// refusal must name.
async fn session_of(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    document: &str,
) -> (String, String) {
    tagged_session_of(router, case, role_name, document, &[], &[]).await
}

/// [`session_of`] for a row that tags the principal: `role_tags` are put on the ROLE itself and
/// `session_tags` are attached by the mint, which together are what `aws:PrincipalTag/<key>`
/// answers for a request the session signs.
async fn tagged_session_of(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    document: &str,
    role_tags: &[(&str, &str)],
    session_tags: &[(&str, &str)],
) -> (String, String) {
    let account = engine::emulator_account_id();
    // The trust the mint needs: assuming the role, and — for a mint that attaches session tags
    // — tagging the session, which is a permission of its own ("to pass session tags, the role
    // trust policy must allow sts:TagSession").
    let trust = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"arn:aws:iam::{account}:root"}},"Action":["sts:AssumeRole","sts:TagSession"]}}]}}"#
    );
    let mut create = vec![
        p("RoleName", role_name),
        p("AssumeRolePolicyDocument", trust),
    ];
    for (member, (key, value)) in role_tags.iter().enumerate() {
        let member = member + 1;
        create.push(p(&format!("Tags.member.{member}.Key"), *key));
        create.push(p(&format!("Tags.member.{member}.Value"), *value));
    }
    let (status, created) = iam_query(router, "CreateRole", &create).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the role must be created, got {status} {created}"
    );
    let (status, put) = iam_query(
        router,
        "PutRolePolicy",
        &[
            p("RoleName", role_name),
            p("PolicyName", "tag-scoped-grant"),
            p("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the inline policy must be stored, got {status} {put}"
    );
    let role_arn = format!("arn:aws:iam::{account}:role/{role_name}");
    let session_name = format!("{role_name}-session");
    let mut assume = vec![p("RoleArn", role_arn), p("RoleSessionName", session_name)];
    for (member, (key, value)) in session_tags.iter().enumerate() {
        let member = member + 1;
        assume.push(p(&format!("Tags.member.{member}.Key"), *key));
        assume.push(p(&format!("Tags.member.{member}.Value"), *value));
    }
    let (status, assumed) = signed_query(
        router,
        "sts",
        STS_API_VERSION,
        ACCOUNT_KEY_ID,
        "AssumeRole",
        &assume,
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

/// Create the group `name`, as the account's own credential, carrying `tag` when the row
/// states one: `Some((key, value))` for a group tagged that way and `None` for one carrying no
/// tag at all.
async fn given_group(
    router: &MultiServiceRouter,
    subnet: &str,
    name: &str,
    tag: Option<(&str, &str)>,
) {
    let mut params = vec![
        p("AutoScalingGroupName", name),
        p("MinSize", "0"),
        p("MaxSize", "1"),
        p("DesiredCapacity", "0"),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("VPCZoneIdentifier", subnet),
    ];
    if let Some((key, value)) = tag {
        params.push(p("Tags.member.1.Key", key));
        params.push(p("Tags.member.1.Value", value));
    }
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "the account's own create of {name:?} must be served, got {status} {body}"
    );
}

/// What one group reports, read as the account's own credential: its ARN and the maximum size
/// in force on it.
async fn reported_group(case: &str, router: &MultiServiceRouter, name: &str) -> (String, String) {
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
    (arn, tag_value(&body, "MaxSize"))
}

/// The sentence this service refuses a caller no readable statement permits with: the principal
/// the credential speaks for, the action, the resource the decision was taken on and which of
/// IAM's rules withheld the grant. Written out here rather than imported, so a wrong constant
/// in the implementation cannot make a row pass.
fn no_allow_message(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

/// Judge one answered call: a permitted one is served, and a refused one answers 403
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
            "case {case:?} / {action}: the permitted call must be served, got {status} {body}"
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
        "case {case:?} / {action}: expected {ACCESS_DENIED}, got {code:?} in {body}"
    );
    let expected = no_allow_message(principal, &format!("autoscaling:{action}"), group_arn);
    let reported = xml_unescape(&tag_value(body, "Message"));
    assert_eq!(
        reported, expected,
        "case {case:?} / {action}: expected {expected:?}, got {reported:?}"
    );
}

/// RULE: a grant conditioned on a resource tag reaches exactly the groups whose OWN tags
/// satisfy the condition — the group tagged with the value the condition names is served and
/// its change is stored, and a group tagged otherwise, tagged with an empty value, or carrying
/// no tag under the key at all is refused 403 `AccessDenied` and left exactly as it was.
#[tokio::test]
async fn a_tag_scoped_grant_reaches_only_the_groups_its_condition_covers() {
    let (router, engine) = authorized_emulator();
    let subnet = seed_subnets(&engine, 1)[0].id.clone();

    // (the case, the group's name, the tag it carries, whether the grant reaches it)
    /// One row of the table: the case, the group's name, the tag it carries (`None` for a
    /// group carrying none at all) and whether the tag-scoped grant reaches it.
    type Row = (
        &'static str,
        &'static str,
        Option<(&'static str, &'static str)>,
        bool,
    );
    let rows: &[Row] = &[
        (
            "a group tagged with the value the condition names",
            "tag-scope-in",
            Some((SCOPE_KEY, IN_SCOPE_VALUE)),
            true,
        ),
        (
            "a group tagged with another value",
            "tag-scope-out",
            Some((SCOPE_KEY, "dev")),
            false,
        ),
        (
            "a group carrying no tag under the key at all",
            "tag-scope-bare",
            None,
            false,
        ),
        (
            "a group tagged under the key with an empty value",
            "tag-scope-empty",
            Some((SCOPE_KEY, "")),
            false,
        ),
        (
            "a group tagged under ANOTHER key with the in-scope value",
            "tag-scope-other-key",
            Some(("tier", IN_SCOPE_VALUE)),
            false,
        ),
    ];
    for (_, name, tag, _) in rows {
        given_group(&router, &subnet, name, *tag).await;
    }

    let case = "a grant allowed only on groups tagged env=prod";
    let (akid, principal) = session_of(
        &router,
        case,
        "tag-scoped-equals-role",
        &conditioned_grant(&format!(
            r#"{{"StringEquals":{{"aws:ResourceTag/{SCOPE_KEY}":"{IN_SCOPE_VALUE}"}}}}"#
        )),
    )
    .await;

    /// The maximum size the update asks for, which is not the one every group was created
    /// with: a served call must leave it behind and a refused one must not.
    const ASKED_MAX_SIZE: &str = "7";
    for (row, name, _, served) in rows {
        let case = format!("{case}, {row}");
        let (arn, before) = reported_group(&case, &router, name).await;
        let answered = autoscaling_as(
            &router,
            &akid,
            "UpdateAutoScalingGroup",
            &[
                p("AutoScalingGroupName", *name),
                p("MaxSize", ASKED_MAX_SIZE),
            ],
        )
        .await;
        judge(
            &case,
            "UpdateAutoScalingGroup",
            &principal,
            &arn,
            *served,
            &answered,
        );
        let (_, after) = reported_group(&case, &router, name).await;
        let expected = if *served {
            ASKED_MAX_SIZE
        } else {
            before.as_str()
        };
        assert_eq!(
            after, expected,
            "case {case:?}: after the call the group {name:?} must report MaxSize {expected:?}, \
             got {after:?}"
        );
    }
}

/// RULE: the group's tags are the VALUES of its `aws:ResourceTag/<key>` keys, so every
/// condition operator decides over them as IAM decides it — including what a group carrying no
/// tag under the key settles: a negated comparison and the `IfExists` spelling hold on it, an
/// equality or a wildcard match does not, and an existence test answers that the key is absent.
#[tokio::test]
async fn every_condition_operator_decides_over_the_groups_own_tags() {
    let (router, engine) = authorized_emulator();
    let subnet = seed_subnets(&engine, 1)[0].id.clone();

    // The three groups every row is driven over: tagged in scope, tagged otherwise, untagged.
    let groups: &[(&str, Option<(&str, &str)>)] = &[
        ("operator-in", Some((SCOPE_KEY, IN_SCOPE_VALUE))),
        ("operator-out", Some((SCOPE_KEY, "dev"))),
        ("operator-bare", None),
    ];
    for (name, tag) in groups {
        given_group(&router, &subnet, name, *tag).await;
    }

    // (the case, the role's name, the condition, whether each group of `groups` is reached)
    let rows: &[(&str, &str, String, [bool; 3])] = &[
        (
            "equality on the tag's value",
            "operator-equals-role",
            format!(r#"{{"StringEquals":{{"aws:ResourceTag/{SCOPE_KEY}":"{IN_SCOPE_VALUE}"}}}}"#),
            [true, false, false],
        ),
        (
            "a wildcard match on the tag's value",
            "operator-like-role",
            format!(r#"{{"StringLike":{{"aws:ResourceTag/{SCOPE_KEY}":"pro*"}}}}"#),
            [true, false, false],
        ),
        (
            "a negated comparison, which a group carrying no such tag satisfies",
            "operator-not-equals-role",
            format!(r#"{{"StringNotEquals":{{"aws:ResourceTag/{SCOPE_KEY}":"dev"}}}}"#),
            [true, false, true],
        ),
        (
            "the IfExists spelling, which a group carrying no such tag satisfies",
            "operator-if-exists-role",
            format!(
                r#"{{"StringEqualsIfExists":{{"aws:ResourceTag/{SCOPE_KEY}":"{IN_SCOPE_VALUE}"}}}}"#
            ),
            [true, false, true],
        ),
        (
            "an existence test asking for the key to be present",
            "operator-null-role",
            format!(r#"{{"Null":{{"aws:ResourceTag/{SCOPE_KEY}":"false"}}}}"#),
            [true, true, false],
        ),
    ];

    for (row, (case, role_name, condition, reached)) in rows.iter().enumerate() {
        let (akid, principal) =
            session_of(&router, case, role_name, &conditioned_grant(condition)).await;
        // One maximum size per row, so a served call is read back as this row's own change.
        let asked = (row + 2).to_string();
        for (index, (name, _)) in groups.iter().enumerate() {
            let case = format!("{case}, on {name:?}");
            let (arn, before) = reported_group(&case, &router, name).await;
            let answered = autoscaling_as(
                &router,
                &akid,
                "UpdateAutoScalingGroup",
                &[p("AutoScalingGroupName", *name), p("MaxSize", asked.as_str())],
            )
            .await;
            judge(
                &case,
                "UpdateAutoScalingGroup",
                &principal,
                &arn,
                reached[index],
                &answered,
            );
            let (_, after) = reported_group(&case, &router, name).await;
            let expected = if reached[index] { &asked } else { &before };
            assert_eq!(
                &after, expected,
                "case {case:?}: after the call the group {name:?} must report MaxSize \
                 {expected:?}, got {after:?}"
            );
        }
    }
}

/// RULE: the decision rests on the policies in force on the principal the request's credential
/// speaks for, whichever credential form that is — so the same tag-scoped grant carried by an
/// IAM user's own inline policy reaches exactly the same groups when the request is signed with
/// that user's long-term access key, and the refusal names the user.
#[tokio::test]
async fn a_long_term_user_credential_is_judged_under_the_groups_tags() {
    let (router, engine) = authorized_emulator();
    let subnet = seed_subnets(&engine, 1)[0].id.clone();
    given_group(&router, &subnet, "user-in", Some((SCOPE_KEY, IN_SCOPE_VALUE))).await;
    given_group(&router, &subnet, "user-out", Some((SCOPE_KEY, "dev"))).await;

    let case = "a user allowed only on groups tagged env=prod";
    let (akid, principal) = user_of(
        &router,
        case,
        "tag-scoped-user",
        &conditioned_grant(&format!(
            r#"{{"StringEquals":{{"aws:ResourceTag/{SCOPE_KEY}":"{IN_SCOPE_VALUE}"}}}}"#
        )),
    )
    .await;

    for (group, served) in [("user-in", true), ("user-out", false)] {
        let case = format!("{case}, on {group:?}");
        let (arn, before) = reported_group(&case, &router, group).await;
        let answered = autoscaling_as(
            &router,
            &akid,
            "UpdateAutoScalingGroup",
            &[p("AutoScalingGroupName", group), p("MaxSize", "6")],
        )
        .await;
        judge(
            &case,
            "UpdateAutoScalingGroup",
            &principal,
            &arn,
            served,
            &answered,
        );
        let (_, after) = reported_group(&case, &router, group).await;
        let expected = if served { "6" } else { before.as_str() };
        assert_eq!(
            after, expected,
            "case {case:?}: after the call the group {group:?} must report MaxSize {expected:?}, \
             got {after:?}"
        );
    }
}

/// RULE: the tags the CALLING PRINCIPAL carries are the values of its `aws:PrincipalTag/<key>`
/// keys, so a grant that pairs them with the addressed group's own tags — the classic
/// tag-scoped policy, whose condition value is the policy variable `${aws:PrincipalTag/<key>}` —
/// reaches exactly the groups tagged as the principal is. Both halves of that set are read: a
/// tag the mint attached to the session and a tag the role itself carries.
#[tokio::test]
async fn a_grant_pairing_the_principals_tag_with_the_groups_is_decided() {
    let (router, engine) = authorized_emulator();
    let subnet = seed_subnets(&engine, 1)[0].id.clone();
    let groups: &[(&str, Option<(&str, &str)>)] = &[
        ("paired-in", Some((SCOPE_KEY, IN_SCOPE_VALUE))),
        ("paired-out", Some((SCOPE_KEY, "dev"))),
        ("paired-bare", None),
    ];
    for (name, tag) in groups {
        given_group(&router, &subnet, name, *tag).await;
    }

    // The grant names no value of its own: what the group's tag must equal is the value the
    // principal carries under the same key.
    let document = conditioned_grant(&format!(
        r#"{{"StringEquals":{{"aws:ResourceTag/{SCOPE_KEY}":"${{aws:PrincipalTag/{SCOPE_KEY}}}"}}}}"#
    ));
    /// One row of the table: the case, the role's name, the tags put on the ROLE itself and
    /// the tags the mint attaches to the session.
    type Row = (
        &'static str,
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static [(&'static str, &'static str)],
    );
    let rows: &[Row] = &[
        (
            "a session the mint tagged env=prod",
            "paired-session-role",
            &[],
            &[(SCOPE_KEY, IN_SCOPE_VALUE)],
        ),
        (
            "a session of a role tagged env=prod",
            "paired-role-role",
            &[(SCOPE_KEY, IN_SCOPE_VALUE)],
            &[],
        ),
    ];

    for (case, role_name, role_tags, session_tags) in rows {
        let (akid, principal) = tagged_session_of(
            &router,
            case,
            role_name,
            &document,
            role_tags,
            session_tags,
        )
        .await;
        // Only the group tagged as the principal is satisfies the pairing: the one tagged
        // otherwise does not, and one carrying no such tag has nothing to compare.
        for (index, (name, _)) in groups.iter().enumerate() {
            let served = index == 0;
            let case = format!("{case}, on {name:?}");
            let (arn, before) = reported_group(&case, &router, name).await;
            let answered = autoscaling_as(
                &router,
                &akid,
                "UpdateAutoScalingGroup",
                &[p("AutoScalingGroupName", *name), p("MaxSize", "9")],
            )
            .await;
            judge(
                &case,
                "UpdateAutoScalingGroup",
                &principal,
                &arn,
                served,
                &answered,
            );
            let (_, after) = reported_group(&case, &router, name).await;
            let expected = if served { "9" } else { before.as_str() };
            assert_eq!(
                after, expected,
                "case {case:?}: after the call the group {name:?} must report MaxSize \
                 {expected:?}, got {after:?}"
            );
        }
    }
}

/// RULE: the decision belongs to every action judged against a group, so one tag-scoped grant
/// serves each of them on the group its condition covers and refuses each of them on the group
/// it does not — naming the action asked for in the refusal.
#[tokio::test]
async fn every_group_scoped_action_is_decided_under_the_groups_tags() {
    let (router, engine) = authorized_emulator();
    let subnet = seed_subnets(&engine, 1)[0].id.clone();
    given_group(
        &router,
        &subnet,
        "action-in",
        Some((SCOPE_KEY, IN_SCOPE_VALUE)),
    )
    .await;
    given_group(&router, &subnet, "action-out", Some((SCOPE_KEY, "dev"))).await;

    let case = "a grant allowed only on groups tagged env=prod";
    let (akid, principal) = session_of(
        &router,
        case,
        "tag-scoped-actions-role",
        &conditioned_grant(&format!(
            r#"{{"StringEquals":{{"aws:ResourceTag/{SCOPE_KEY}":"{IN_SCOPE_VALUE}"}}}}"#
        )),
    )
    .await;

    for (group, served) in [("action-in", true), ("action-out", false)] {
        let (arn, _) = reported_group(case, &router, group).await;
        // (the operation, the members a call of it carries beside the group's name). Each is an
        // action IAM judges against the ARN of the group the request addresses; the group's own
        // name is how every one of them addresses it, except the tag writer, which names the
        // resource the tag is on.
        let calls: &[(&str, Vec<(String, String)>)] = &[
            (
                "UpdateAutoScalingGroup",
                vec![p("AutoScalingGroupName", group), p("MaxSize", "4")],
            ),
            (
                "SetDesiredCapacity",
                vec![
                    p("AutoScalingGroupName", group),
                    p("DesiredCapacity", "0"),
                ],
            ),
            (
                "BatchDeleteScheduledAction",
                vec![
                    p("AutoScalingGroupName", group),
                    p("ScheduledActionNames.member.1", "nothing-scheduled"),
                ],
            ),
            (
                "CreateOrUpdateTags",
                vec![
                    p("Tags.member.1.ResourceId", group),
                    p("Tags.member.1.ResourceType", "auto-scaling-group"),
                    p("Tags.member.1.Key", "owner"),
                    p("Tags.member.1.Value", "platform"),
                ],
            ),
        ];
        for (action, params) in calls {
            let case = format!("{case}, {action} on {group:?}");
            let answered = autoscaling_as(&router, &akid, action, params).await;
            judge(&case, action, &principal, &arn, served, &answered);
        }
    }
}

/// The two SPELLINGS one resource-tag condition key is named under: the global family and this
/// service's own, named after this service's action namespace. Both hold the tags of the group
/// the decision is taken on, so a clause over either is decided from that group's own tags.
const RESOURCE_TAG_FAMILIES: &[&str] = &["aws:ResourceTag/", "autoscaling:ResourceTag/"];

/// A condition comparing one tag of the addressed group, named under `family`, with `value`
/// under the operator `operator`.
fn tag_clause(family: &str, operator: &str, value: &str) -> String {
    format!(r#"{{"{operator}":{{"{family}{SCOPE_KEY}":"{value}"}}}}"#)
}

/// RULE: this service's own spelling of the resource-tag family holds the tags of the SAME
/// group the global spelling does, so each operator decides over them alike — including what a
/// group carrying no tag under the key settles, which is the operator's own absence rule, and
/// a condition naming BOTH spellings at once, which one group's tags must satisfy twice over.
#[tokio::test]
async fn the_services_own_resource_tag_key_is_answered_from_the_groups_tags() {
    let (router, engine) = authorized_emulator();
    let subnet = seed_subnets(&engine, 1)[0].id.clone();

    // The three groups every row is driven over: tagged in scope, tagged otherwise, untagged.
    let groups: &[(&str, Option<(&str, &str)>)] = &[
        ("namespaced-in", Some((SCOPE_KEY, IN_SCOPE_VALUE))),
        ("namespaced-out", Some((SCOPE_KEY, "dev"))),
        ("namespaced-bare", None),
    ];
    for (name, tag) in groups {
        given_group(&router, &subnet, name, *tag).await;
    }

    let service_family = RESOURCE_TAG_FAMILIES[1];
    // (the case, the role's name, the condition, whether each group of `groups` is reached)
    let rows: &[(&str, &str, String, [bool; 3])] = &[
        (
            "equality on the tag's value",
            "namespaced-equals-role",
            tag_clause(service_family, "StringEquals", IN_SCOPE_VALUE),
            [true, false, false],
        ),
        (
            "a wildcard match on the tag's value",
            "namespaced-like-role",
            tag_clause(service_family, "StringLike", "pro*"),
            [true, false, false],
        ),
        (
            "a negated comparison, which a group carrying no such tag satisfies",
            "namespaced-not-equals-role",
            tag_clause(service_family, "StringNotEquals", "dev"),
            [true, false, true],
        ),
        (
            "the IfExists spelling, which a group carrying no such tag satisfies",
            "namespaced-if-exists-role",
            tag_clause(service_family, "StringEqualsIfExists", IN_SCOPE_VALUE),
            [true, false, true],
        ),
        (
            "an existence test asking for the key to be present",
            "namespaced-null-role",
            tag_clause(service_family, "Null", "false"),
            [true, true, false],
        ),
        (
            "both spellings of the family named in one condition",
            "namespaced-both-role",
            format!(
                r#"{{"StringEquals":{{"{}{SCOPE_KEY}":"{IN_SCOPE_VALUE}","{}{SCOPE_KEY}":"{IN_SCOPE_VALUE}"}}}}"#,
                RESOURCE_TAG_FAMILIES[0], RESOURCE_TAG_FAMILIES[1]
            ),
            [true, false, false],
        ),
    ];

    for (row, (case, role_name, condition, reached)) in rows.iter().enumerate() {
        let (akid, principal) =
            session_of(&router, case, role_name, &conditioned_grant(condition)).await;
        // One maximum size per row, so a served call is read back as this row's own change.
        let asked = (row + 2).to_string();
        for (index, (name, _)) in groups.iter().enumerate() {
            let case = format!("{case}, on {name:?}");
            let (arn, before) = reported_group(&case, &router, name).await;
            let answered = autoscaling_as(
                &router,
                &akid,
                "UpdateAutoScalingGroup",
                &[p("AutoScalingGroupName", *name), p("MaxSize", asked.as_str())],
            )
            .await;
            judge(
                &case,
                "UpdateAutoScalingGroup",
                &principal,
                &arn,
                reached[index],
                &answered,
            );
            let (_, after) = reported_group(&case, &router, name).await;
            let expected = if reached[index] { &asked } else { &before };
            assert_eq!(
                &after, expected,
                "case {case:?}: after the call the group {name:?} must report MaxSize \
                 {expected:?}, got {after:?}"
            );
        }
    }
}

/// The three size members one group reports, read as the account's own credential: an update
/// moves exactly the ones the request names, and a refused one moves none of them.
async fn reported_sizes(case: &str, router: &MultiServiceRouter, name: &str) -> [String; 3] {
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
    [
        tag_value(&body, "MinSize"),
        tag_value(&body, "MaxSize"),
        tag_value(&body, "DesiredCapacity"),
    ]
}

/// The value one tag of `group` reads back under `key`, through the tag reader filtered by the
/// group and the key — the reader a client confirms a tag write with.
async fn reported_tag(case: &str, router: &MultiServiceRouter, group: &str, key: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeTags",
        &[
            ("Filters.member.1.Name", "auto-scaling-group"),
            ("Filters.member.1.Values.member.1", group),
            ("Filters.member.2.Name", "key"),
            ("Filters.member.2.Values.member.1", key),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the tag read-back of {group:?} expected 200, got {status} {body}"
    );
    tag_value(&body, "Value")
}

/// RULE: the tags a decision reads are the ones the group carries AT THE INSTANT OF THE CALL,
/// so a write that moves a group's tag into a grant's scope lifts the refusal for every later
/// call on it — and the refusal before that write left every size member of the group exactly
/// as it was, while the call after it moves only the member the request names.
#[tokio::test]
async fn a_tag_write_that_brings_a_group_into_scope_lifts_the_refusal() {
    let (router, engine) = authorized_emulator();
    let subnet = seed_subnets(&engine, 1)[0].id.clone();

    // One row per spelling of the family: the decision re-reads the group's tags whichever
    // spelling the grant names them under.
    for (row, family) in RESOURCE_TAG_FAMILIES.iter().enumerate() {
        let case = format!("a grant scoped by {family}{SCOPE_KEY}");
        let group = format!("retagged-{row}");
        given_group(&router, &subnet, &group, Some((SCOPE_KEY, "withheld"))).await;
        let (akid, principal) = session_of(
            &router,
            &case,
            &format!("retagged-{row}-role"),
            &conditioned_grant(&tag_clause(family, "StringEquals", IN_SCOPE_VALUE)),
        )
        .await;

        // One maximum size per row, so a served call is read back as this row's own change.
        let asked = (row + 3).to_string();
        let (arn, _) = reported_group(&case, &router, &group).await;
        let before = reported_sizes(&case, &router, &group).await;
        let refused = autoscaling_as(
            &router,
            &akid,
            "UpdateAutoScalingGroup",
            &[
                p("AutoScalingGroupName", group.as_str()),
                p("MaxSize", asked.as_str()),
            ],
        )
        .await;
        judge(
            &case,
            "UpdateAutoScalingGroup",
            &principal,
            &arn,
            false,
            &refused,
        );
        let after_refusal = reported_sizes(&case, &router, &group).await;
        assert_eq!(
            after_refusal, before,
            "case {case:?}: the refused update must leave (MinSize, MaxSize, DesiredCapacity) \
             at {before:?}, got {after_refusal:?}"
        );

        // The account's own credential brings the group's tag into the grant's scope.
        let (status, retagged) = query(
            &router,
            "CreateOrUpdateTags",
            &[
                ("Tags.member.1.ResourceId", group.as_str()),
                ("Tags.member.1.ResourceType", "auto-scaling-group"),
                ("Tags.member.1.Key", SCOPE_KEY),
                ("Tags.member.1.Value", IN_SCOPE_VALUE),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the account's own retag must be served, got {status} {retagged}"
        );
        let read_back = reported_tag(&case, &router, &group, SCOPE_KEY).await;
        assert_eq!(
            read_back, IN_SCOPE_VALUE,
            "case {case:?}: the group must report the tag it was just written, expected \
             {IN_SCOPE_VALUE:?}, got {read_back:?}"
        );

        let served = autoscaling_as(
            &router,
            &akid,
            "UpdateAutoScalingGroup",
            &[
                p("AutoScalingGroupName", group.as_str()),
                p("MaxSize", asked.as_str()),
            ],
        )
        .await;
        judge(
            &case,
            "UpdateAutoScalingGroup",
            &principal,
            &arn,
            true,
            &served,
        );
        let after = reported_sizes(&case, &router, &group).await;
        let expected = [before[0].clone(), asked.clone(), before[2].clone()];
        assert_eq!(
            after, expected,
            "case {case:?}: the served update must move only the member it names, expected \
             {expected:?}, got {after:?}"
        );
    }
}
