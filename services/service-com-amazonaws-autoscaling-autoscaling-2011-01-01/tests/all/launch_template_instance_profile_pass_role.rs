// SPDX-License-Identifier: CC0-1.0

//! WHO may make an Auto Scaling group launch its instances as the role behind the launch
//! template's IAM instance profile — the decision taken before the group's launch source is
//! stored.
//!
//! The rule under test: an instance launched from a launch template that names an
//! `IamInstanceProfile` runs AS the role that profile is bound to, so a request that points a
//! group at such a template hands that role to Amazon EC2 beside the Auto Scaling action it
//! names, and IAM judges the hand-over as `iam:PassRole` against the ROLE's own ARN. A caller
//! whose identity-based policies hold no `Allow` of it — or whose policies `Deny` it — may not
//! USE that launch template: the request is refused HTTP 403 `AccessDenied` with this service's
//! sentence naming the launch template, exactly as a caller that may not launch from it at all
//! is refused, and nothing is written — a refused create stores no group and a refused update
//! leaves the group on the launch source it already had. A caller the policies in force permit
//! is served.
//!
//! The WORDING is this service's own and not IAM's: a recorded refusal of a caller that may not
//! hand the version's instance-profile role over answers the code `AccessDenied` with the
//! message `You are not authorized to use launch template: ` followed by the id Amazon EC2 holds
//! the template under — the same sentence this service answers a caller that may not launch from
//! the template at all, naming the template and nothing about the role or the policy. That is
//! what these rows assert, for the create, the update and the refresh alike.
//!
//! The rows span what that rule generalises over:
//!
//! * the DOCUMENTS in force — no `iam:PassRole` at all, the action on every resource, the
//!   action on that role's own ARN, the action on ANOTHER role's ARN (so the decision is per
//!   resource and not per action), an allow overridden by a deny of it (so the refusal is
//!   the same sentence whichever of IAM's rules withheld the grant), and an allow scoped by
//!   `iam:PassedToService` to the Amazon EC2 principal, to another service's and away from
//!   Amazon EC2's (the key AWS publishes for the hand-over, whose value is the service that acts
//!   as the role — Amazon EC2, which is what an instance assumes an instance profile's role
//!   through);
//! * HOW the launch template names the profile — by the ARN IAM minted for it and by the name
//!   IAM holds it under, since the role handed over is the profile's binding either way;
//! * WHICH member of the request names the template — the group's own `LaunchTemplate` and the
//!   launch template of a `MixedInstancesPolicy`;
//! * the OPERATION — the create, the update that replaces a group's launch source, and the
//!   refresh that moves the group onto a desired configuration, since each of the three makes
//!   the group launch from the template it names.
//!
//! One further row points a group at a template whose profile carries NO role, so a template
//! that hands nothing over is served to a caller holding no `iam:PassRole` at all.
//!
//! All four services are mounted on ONE engine and driven over their own wire protocols — the
//! group, the launch template, the instance profile and the role belong to one account.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts_service;

use crate::support::{
    borrowed, ec2_query, emulator_with_iam, form_encode, iam_query, list_members, p, query,
    seed_subnets, tag_value, xml_unescape, SeededSubnet, REGION, SEEDED_IMAGE_ID,
    SEEDED_INSTANCE_TYPE,
};

/// The IAM action that hands a role to a service, the Amazon EC2 action a launch from a launch
/// template requires, the error code this service refuses an unauthorized caller with and the
/// status it arrives under — written out here rather than imported, so a wrong constant in the
/// implementation cannot make a row pass.
const PASS_ROLE_ACTION: &str = "iam:PassRole";
const RUN_INSTANCES_ACTION: &str = "ec2:RunInstances";
const ACCESS_DENIED: &str = "AccessDenied";
const FORBIDDEN: u16 = 403;

/// The condition key AWS publishes for the hand-over, and the service principal the role behind
/// a launch template's instance profile is handed to: an instance assumes that role through the
/// profile, so Amazon EC2 is the service that acts as it. Written out here rather than imported,
/// so a wrong constant in the implementation cannot make a row pass.
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";
const EC2_PRINCIPAL: &str = "ec2.amazonaws.com";

/// The access key id the account's own published credential presents: a key neither STS nor
/// IAM holds a record for, which is the position AWS account root credentials are in.
const ACCOUNT_KEY_ID: &str = "AKIAIOSFODNN7EXAMPLE";

/// The API versions a client sends in each service's query body.
const AUTOSCALING_API_VERSION: &str = "2011-01-01";
const STS_API_VERSION: &str = "2011-06-15";

/// The role behind the instance profile every row's launch template names, and the role no row
/// hands over (so a grant on it covers nothing these rows ask for).
const PASSED_ROLE: &str = "asg-instance-role";
const OTHER_ROLE: &str = "asg-other-role";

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

/// A one-statement identity-based document: `effect` on `action` over `resource`.
fn statement(effect: &str, action: &str, resource: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{effect}","Action":"{action}","Resource":"{resource}"}}]}}"#
    )
}

/// A one-statement identity-based document allowing the hand-over of every role under a clause
/// over `PASSED_TO_SERVICE_KEY`, written with `operator` — the scoping AWS guidance tells a
/// caller to write for `iam:PassRole`.
fn passed_to_service_statement(operator: &str, service: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{PASS_ROLE_ACTION}","Resource":"*",
            "Condition":{{"{operator}":{{"{PASSED_TO_SERVICE_KEY}":"{service}"}}}}}}]}}"#
    )
}

/// The documents every row carries beside the one under test: the Auto Scaling actions these
/// calls name and the launch from the template they name, so what a row is refused for is the
/// HAND-OVER and never the operation itself or the launch.
fn allowed_beside() -> Vec<(&'static str, String)> {
    vec![
        (
            "allow-autoscaling",
            statement("Allow", "autoscaling:*", "*"),
        ),
        (
            "allow-run-instances",
            statement("Allow", RUN_INSTANCES_ACTION, "*"),
        ),
    ]
}

/// The ARN of the role `name` in this account, which is what a policy statement about that role
/// names and what a refusal of a hand-over of it must name.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// Create the role `name`, trusted by Amazon EC2 the way a role an instance runs as is, and
/// answer the ARN IAM minted for it.
async fn create_role(router: &MultiServiceRouter, name: &str) -> String {
    let trust = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;
    let (status, created) = iam_query(
        router,
        "CreateRole",
        &[p("RoleName", name), p("AssumeRolePolicyDocument", trust)],
    )
    .await;
    assert_eq!(
        status, 200,
        "the role {name:?} must be created, got {status} {created}"
    );
    let arn = tag_value(&created, "Arn");
    assert!(
        !arn.is_empty(),
        "CreateRole must report the role's own ARN, got {created}"
    );
    arn
}

/// Create the instance profile `name` and bind `role` to it when the row gives one, through
/// IAM's own API, and answer the ARN IAM minted for the profile — never one this suite spells
/// out.
async fn create_instance_profile(
    router: &MultiServiceRouter,
    name: &str,
    role: Option<&str>,
) -> String {
    let (status, created) =
        iam_query(router, "CreateInstanceProfile", &[p("InstanceProfileName", name)]).await;
    assert_eq!(
        status, 200,
        "the instance profile {name:?} must be created, got {status} {created}"
    );
    let arn = tag_value(&created, "Arn");
    assert!(
        !arn.is_empty(),
        "CreateInstanceProfile must report the profile's own ARN, got {created}"
    );
    if let Some(role) = role {
        let (status, bound) = iam_query(
            router,
            "AddRoleToInstanceProfile",
            &[p("InstanceProfileName", name), p("RoleName", role)],
        )
        .await;
        assert_eq!(
            status, 200,
            "the role {role:?} must be bound to {name:?}, got {status} {bound}"
        );
    }
    arn
}

/// Create one Amazon EC2 launch template naming the instance profile under `member`, and answer
/// its id.
async fn create_launch_template(
    router: &MultiServiceRouter,
    name: &str,
    profile: (&str, &str),
) -> String {
    let (member, value) = profile;
    let (status, body) = ec2_query(
        router,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", name),
            p("LaunchTemplateData.ImageId", SEEDED_IMAGE_ID),
            p("LaunchTemplateData.InstanceType", SEEDED_INSTANCE_TYPE),
            p(
                &format!("LaunchTemplateData.IamInstanceProfile.{member}"),
                value,
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateLaunchTemplate for {name:?} expected 200, got {status}: {body}"
    );
    let id = tag_value(&body, "launchTemplateId");
    assert!(
        !id.is_empty(),
        "CreateLaunchTemplate must report the template's id, got {body}"
    );
    id
}

/// Create the role `role_name` with `inline` policies on it, then assume it: answers the
/// session's access key id and the ARN `sts:GetCallerIdentity` reports for it, which a refusal
/// must name.
async fn session_of(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    inline: &[(&str, String)],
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
    for (policy_name, document) in inline {
        let (status, put) = iam_query(
            router,
            "PutRolePolicy",
            &[
                p("RoleName", role_name),
                p("PolicyName", *policy_name),
                p("PolicyDocument", document.clone()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the inline policy {policy_name:?} must be stored, got {status} {put}"
        );
    }
    let session_name = format!("{role_name}-session");
    let (status, assumed) = signed_query(
        router,
        "sts",
        STS_API_VERSION,
        ACCOUNT_KEY_ID,
        "AssumeRole",
        &[
            p("RoleArn", role_arn(role_name)),
            p("RoleSessionName", session_name),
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

/// What a row expects of one call it drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// HTTP 200: the policies in force allow the hand-over.
    Served,
    /// HTTP 403 `AccessDenied` because a statement about the request says `Deny`.
    ExplicitDeny,
    /// HTTP 403 `AccessDenied` because no statement about the request allows it.
    NoAllow,
}

impl Expect {
    /// Whether the policies in force permit the hand-over.
    fn served(self) -> bool {
        self == Self::Served
    }
}

/// The sentence this service refuses a caller that may not USE the launch template `id` with:
/// fixed text naming the template, the only part taken from the request. Written out here
/// rather than imported, so a wrong constant in the implementation cannot make a row pass.
///
/// The refusal is about the TEMPLATE rather than about which authority using it needed or which
/// of IAM's rules withheld it, so it is this sentence whether the hand-over was denied outright
/// or simply never allowed — and it is this sentence rather than IAM's own `iam:PassRole` one,
/// which is what a recorded refusal of this class carries (see the module docs).
fn refusal_message(id: &str) -> String {
    format!("You are not authorized to use launch template: {id}")
}

/// Judge one answered call: a permitted one is served, and a refused one answers 403
/// `AccessDenied` with the sentence naming the launch template the caller may not use.
fn judge(
    case: &str,
    operation: &str,
    template_id: &str,
    expected: Expect,
    answered: &(u16, String),
) {
    let (status, body) = answered;
    if expected.served() {
        assert_eq!(
            *status, 200,
            "case {case:?} / {operation}: the permitted call must be served, got {status} {body}"
        );
        return;
    }
    assert_eq!(
        *status, FORBIDDEN,
        "case {case:?} / {operation}: the call that may not pass the role must be refused, got \
         {status} {body}"
    );
    let code = tag_value(body, "Code");
    assert_eq!(
        code, ACCESS_DENIED,
        "case {case:?} / {operation}: expected {ACCESS_DENIED}, got {body}"
    );
    let expected_message = refusal_message(template_id);
    let reported = xml_unescape(&tag_value(body, "Message"));
    assert_eq!(
        reported, expected_message,
        "case {case:?} / {operation}: expected {expected_message:?}, got {reported:?}"
    );
}

/// The launch template id the group `name` reports, read as the account's own credential, and
/// `None` when the account holds no group under that name at all.
async fn reported_template(router: &MultiServiceRouter, case: &str, name: &str) -> Option<String> {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read-back of {name:?} expected 200, got {status} with {body:?}"
    );
    if list_members(&body, "AutoScalingGroups").is_empty() {
        return None;
    }
    let id = tag_value(&body, "LaunchTemplateId");
    assert!(
        !id.is_empty(),
        "case {case:?}: the group {name:?} must report the template it launches from, got {body:?}"
    );
    Some(id)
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

/// Which member of the request names the launch template the group launches from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// The group's own `LaunchTemplate`, by id.
    Own,
    /// The launch template of a `MixedInstancesPolicy`, by id.
    Policy,
}

/// The parameters naming the launch template `id` through `named`, under `prefix` — the
/// request's own launch source for a create or an update, and the desired configuration's for a
/// refresh.
fn launch_source_params(named: Named, prefix: &str, id: &str) -> Vec<(String, String)> {
    match named {
        Named::Own => vec![p(&format!("{prefix}LaunchTemplate.LaunchTemplateId"), id)],
        Named::Policy => vec![p(
            &format!(
                "{prefix}MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification\
                 .LaunchTemplateId"
            ),
            id,
        )],
    }
}

/// One row of the document table: the case, the role the session is made from, the documents in
/// force on it beside the ones every row carries, and what a request handing the role over is
/// answered with.
type DocumentRow = (
    &'static str,
    &'static str,
    Vec<(&'static str, String)>,
    Expect,
);

/// Every document a row of this suite drives the rule through.
fn document_rows() -> Vec<DocumentRow> {
    vec![
        (
            "a role carrying no iam:PassRole grant at all",
            "pass-bare-role",
            Vec::new(),
            Expect::NoAllow,
        ),
        (
            "a role allowed iam:PassRole on every resource",
            "pass-any-role",
            vec![(
                "allow-pass-any",
                statement("Allow", PASS_ROLE_ACTION, "*"),
            )],
            Expect::Served,
        ),
        (
            "a role allowed iam:PassRole on that role's own ARN",
            "pass-that-role",
            vec![(
                "allow-pass-that",
                statement("Allow", PASS_ROLE_ACTION, &role_arn(PASSED_ROLE)),
            )],
            Expect::Served,
        ),
        (
            "a role allowed iam:PassRole on another role's ARN alone",
            "pass-other-role",
            vec![(
                "allow-pass-other",
                statement("Allow", PASS_ROLE_ACTION, &role_arn(OTHER_ROLE)),
            )],
            Expect::NoAllow,
        ),
        (
            "a role whose allow is overridden by a deny of the hand-over",
            "pass-denied-role",
            vec![
                ("allow-pass-any", statement("Allow", PASS_ROLE_ACTION, "*")),
                (
                    "deny-pass-that",
                    statement("Deny", PASS_ROLE_ACTION, &role_arn(PASSED_ROLE)),
                ),
            ],
            Expect::ExplicitDeny,
        ),
        (
            "a role allowed the hand-over scoped to the Amazon EC2 principal",
            "pass-to-ec2-role",
            vec![(
                "allow-pass-to-ec2",
                passed_to_service_statement("StringEquals", EC2_PRINCIPAL),
            )],
            Expect::Served,
        ),
        (
            "a role allowed the hand-over scoped to another service's principal",
            "pass-to-other-service-role",
            vec![(
                "allow-pass-to-other",
                passed_to_service_statement("StringEquals", "lambda.amazonaws.com"),
            )],
            Expect::NoAllow,
        ),
        (
            "a role allowed the hand-over to every service but Amazon EC2",
            "pass-not-to-ec2-role",
            vec![(
                "allow-pass-not-to-ec2",
                passed_to_service_statement("StringNotEquals", EC2_PRINCIPAL),
            )],
            Expect::NoAllow,
        ),
    ]
}

/// The inline policies one row's session carries: the Auto Scaling and launch grants every row
/// holds, plus the row's own documents.
fn inline_of(row: &DocumentRow) -> Vec<(&'static str, String)> {
    let mut inline = allowed_beside();
    inline.extend(row.2.iter().cloned());
    inline
}

/// RULE: a create that points a group at a launch template naming an IAM instance profile hands
/// the role behind that profile over, so it is authorized as `iam:PassRole` on the ROLE's own
/// ARN — whichever way the template names the profile and whichever member of the request names
/// the template. A caller the policies in force do not permit creates NOTHING and is refused 403
/// `AccessDenied` naming that role.
#[tokio::test]
async fn a_group_create_is_authorized_to_pass_the_instance_profile_role() {
    let (router, engine) = authorized_emulator();
    let subnets = seed_subnets(&engine, 1);
    create_role(&router, PASSED_ROLE).await;
    create_role(&router, OTHER_ROLE).await;
    let profile_arn = create_instance_profile(&router, "asg-profile", Some(PASSED_ROLE)).await;
    // The same profile named both ways a launch template may name it: the ARN IAM minted for it
    // and the name IAM holds it under.
    let by_arn = create_launch_template(&router, "lt-profile-by-arn", ("Arn", &profile_arn)).await;
    let by_name = create_launch_template(&router, "lt-profile-by-name", ("Name", "asg-profile")).await;
    let spellings = [("the profile's ARN", by_arn), ("the profile's name", by_name)];

    for (row_index, row) in document_rows().iter().enumerate() {
        let (case, role_name, _, expected) = row;
        let (akid, _) = session_of(&router, case, role_name, &inline_of(row)).await;
        for (spelling_index, (spelling, template_id)) in spellings.iter().enumerate() {
            for (named_index, named) in [Named::Own, Named::Policy].iter().enumerate() {
                let case = format!("{case}, the template naming {spelling} through {named:?}");
                let name =
                    format!("asg-pass-{row_index}-{spelling_index}-{named_index}");
                let mut params = group_params(&name, &subnets[0]);
                params.extend(launch_source_params(*named, "", template_id));
                let answered =
                    autoscaling_as(&router, &akid, "CreateAutoScalingGroup", &params).await;
                judge(
                    &case,
                    "CreateAutoScalingGroup",
                    template_id,
                    *expected,
                    &answered,
                );
                let held = reported_template(&router, &case, &name).await;
                let wanted = expected.served().then(|| template_id.clone());
                assert_eq!(
                    held, wanted,
                    "case {case:?}: after the create the account must hold {wanted:?} for \
                     {name:?}, got {held:?}"
                );
            }
        }
    }
}

/// RULE: the same decision is taken by the UPDATE that replaces a group's launch source and by
/// the REFRESH that moves the group onto a desired configuration — each makes the group launch
/// from the template it names — so a caller who may not hand the role over changes nothing and
/// one who may is served.
#[tokio::test]
async fn an_update_and_a_refresh_are_authorized_to_pass_the_instance_profile_role() {
    let (router, engine) = authorized_emulator();
    let subnets = seed_subnets(&engine, 1);
    create_role(&router, PASSED_ROLE).await;
    create_role(&router, OTHER_ROLE).await;
    let profile_arn = create_instance_profile(&router, "asg-profile", Some(PASSED_ROLE)).await;
    let with_profile =
        create_launch_template(&router, "lt-moved-to-profile", ("Arn", &profile_arn)).await;
    // The template the group already launches from carries no profile, so creating it hands
    // nothing over: what each row drives is the move ONTO the profile-carrying template.
    let (held, _) = crate::support::create_launch_template(&router, "lt-held-plain").await;

    for (row_index, row) in document_rows().iter().enumerate() {
        let (case, role_name, _, expected) = row;
        let session_role = format!("{role_name}-move");
        let (akid, _) = session_of(&router, case, &session_role, &inline_of(row)).await;

        let name = format!("asg-pass-update-{row_index}");
        let mut created = group_params(&name, &subnets[0]);
        created.push(p("LaunchTemplate.LaunchTemplateId", held.clone()));
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&created)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the account's own create must be served, got {status} {body}"
        );

        let update = vec![
            p("AutoScalingGroupName", name.clone()),
            p("LaunchTemplate.LaunchTemplateId", with_profile.clone()),
        ];
        let answered = autoscaling_as(&router, &akid, "UpdateAutoScalingGroup", &update).await;
        judge(
            case,
            "UpdateAutoScalingGroup",
            &with_profile,
            *expected,
            &answered,
        );
        let held_after = reported_template(&router, case, &name).await;
        let wanted = if expected.served() {
            Some(with_profile.clone())
        } else {
            Some(held.clone())
        };
        assert_eq!(
            held_after, wanted,
            "case {case:?}: after the update the group {name:?} must launch from {wanted:?}, got \
             {held_after:?}"
        );

        // The refresh names the template in its DESIRED CONFIGURATION, on a group the account
        // created on the plain template, so the row's decision is about that move alone.
        let refreshed = format!("asg-pass-refresh-{row_index}");
        let mut created = group_params(&refreshed, &subnets[0]);
        created.push(p("LaunchTemplate.LaunchTemplateId", held.clone()));
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&created)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the account's own create must be served, got {status} {body}"
        );
        let mut refresh = vec![p("AutoScalingGroupName", refreshed.clone())];
        refresh.extend(launch_source_params(
            Named::Own,
            "DesiredConfiguration.",
            &with_profile,
        ));
        let answered = autoscaling_as(&router, &akid, "StartInstanceRefresh", &refresh).await;
        judge(
            case,
            "StartInstanceRefresh",
            &with_profile,
            *expected,
            &answered,
        );
        let started = refreshes_of(&router, case, &refreshed).await;
        let wanted = usize::from(expected.served());
        assert_eq!(
            started, wanted,
            "case {case:?}: after the refresh the group {refreshed:?} must hold {wanted} \
             refresh(es), got {started}"
        );
    }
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

/// RULE: only a profile BOUND to a role hands a role over — a launch template whose instance
/// profile carries no role names no role to pass, so a caller holding no `iam:PassRole` at all
/// is served.
#[tokio::test]
async fn a_profile_carrying_no_role_hands_nothing_over() {
    let (router, engine) = authorized_emulator();
    let subnets = seed_subnets(&engine, 1);
    let profile_arn = create_instance_profile(&router, "asg-empty-profile", None).await;
    let template =
        create_launch_template(&router, "lt-empty-profile", ("Arn", &profile_arn)).await;
    let case = "a profile with no role bound to it";
    let (akid, _) = session_of(&router, case, "pass-no-role-needed", &allowed_beside()).await;

    let name = "asg-pass-no-role";
    let mut params = group_params(name, &subnets[0]);
    params.extend(launch_source_params(Named::Own, "", &template));
    let (status, body) = autoscaling_as(&router, &akid, "CreateAutoScalingGroup", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a create that hands no role over must be served, got {status} {body}"
    );
    let held = reported_template(&router, case, name).await;
    assert_eq!(
        held,
        Some(template.clone()),
        "case {case:?}: the group must launch from {template:?}, got {held:?}"
    );
}
