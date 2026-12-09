// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `ResetImageAttribute`, driven over the wire the service actually
//! speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=ResetImageAttribute`, answered with XML (README.md / OPERATIONS.md "Wire
//! protocol").
//!
//! The rule under test is that the call puts the LAUNCH PERMISSIONS of an AMI the calling
//! account owns back to their DEFAULT — none at all — so after it a read of the attribute
//! reports no permission of any kind and the image is public no longer, whatever the image was
//! shared with before; and that a request naming an AMI this account cannot change, or asking
//! only whether it could, is refused and drops nothing.
//!
//! So the rows below span what the attribute HELD when the reset ran rather than one grant: the
//! kind of grantee (an account, the `all` group that makes an image public, an organization, an
//! organizational unit), the count, the form the grant was made in, an image shared with nobody
//! at all, and a reset repeated. The recorded case — a reset of one shared image — is one row.
//!
//! Every reset is proved by reading the attribute back through `DescribeImageAttribute`, by the
//! `Image$Public` member `DescribeImages` reports, by the `ExecutableUsers` narrowing that same
//! inventory serves, and by the store's own byte budget returning to what it held before the
//! grants — so the writer and every reader of one fact are checked against each other and a
//! dropped grant is really gone rather than only unreported.
//!
//! The images are seeded through the store's own writer
//! (`ComAmazonawsEc2Amazonec2State::insert_image`, what a register operation calls), because
//! `RegisterImage` and `CreateImage` are still scaffolds with their own stub issues, and the
//! grants are made through `ModifyImageAttribute`, the operation that owns them.

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, unescaped};

/// The Region every call here is signed for.
const REGION: &str = "ap-southeast-2";

/// The one member of the modelled `ResetImageAttributeName` catalog: "the attribute to reset
/// (currently you can only reset the launch permission attribute)"
/// (`smithy_query(query="shape",shape="ResetImageAttributeName")`).
const LAUNCH_PERMISSION: &str = "launchPermission";

/// An account that is not the one this emulator serves, so an image of its own is another
/// account's.
const PARTNER_ACCOUNT: &str = "210987654321";

/// An account a launch permission is granted to before the reset.
const GRANTEE_ACCOUNT: &str = "111122223333";

/// A second one, so a row can be shared with two accounts at once.
const OTHER_GRANTEE_ACCOUNT: &str = "444455556666";

/// "The Amazon Resource Name (ARN) of an organization" (`LaunchPermission$OrganizationArn`), in
/// the format AWS Organizations publishes.
const ORGANIZATION_ARN: &str = "arn:aws:organizations::123456789012:organization/o-a1b2c3d4e5";

/// "The Amazon Resource Name (ARN) of an organizational unit (OU)"
/// (`LaunchPermission$OrganizationalUnitArn`).
const ORGANIZATIONAL_UNIT_ARN: &str =
    "arn:aws:organizations::123456789012:ou/o-a1b2c3d4e5/ou-a1b2-f6g7h8i9";

/// The grantee members a launch-permission read reports, in the order the attribute reports
/// them: the group a PUBLIC image carries first, then each kind of explicit grant
/// (`smithy_query(query="shape",shape="LaunchPermission")`).
const GRANTEE_MEMBERS: [&str; 4] = [
    "group",
    "userId",
    "organizationArn",
    "organizationalUnitArn",
];

/// One `(key, value)` request parameter.
fn p(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// One `ResetImageAttribute` call for `image_id` with `params` beside its `ImageId`.
async fn reset(
    router: &MultiServiceRouter,
    image_id: &str,
    params: &[(String, String)],
) -> (u16, String) {
    let mut body = vec![p("ImageId", image_id)];
    body.extend_from_slice(params);
    call(router, REGION, "ResetImageAttribute", &body).await
}

/// One `ResetImageAttribute` call naming the one attribute it can reset.
async fn reset_launch_permission(router: &MultiServiceRouter, image_id: &str) -> (u16, String) {
    reset(router, image_id, &[p("Attribute", LAUNCH_PERMISSION)]).await
}

/// One `ModifyImageAttribute` call — how a row gets the image into the state its reset acts on.
async fn modify(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
    params: &[(String, String)],
) {
    let mut body = vec![p("ImageId", image_id)];
    body.extend_from_slice(params);
    let (status, response) = call(router, REGION, "ModifyImageAttribute", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the setup call {params:?} must succeed, got {status} with body {response}"
    );
}

/// Store one AMI of the calling account, PRIVATE and shared with nobody, and answer its id.
fn insert_own_image(engine: &engine::InMemoryEngine, name: &str) -> String {
    engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: name.to_string(),
        description: "The account's own image".to_string(),
        ..ImageSpec::default()
    })
}

/// What `DescribeImageAttribute` reports for the `attribute` of `image_id`.
async fn describe_attribute(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
    attribute: &str,
) -> String {
    let (status, body) = call(
        router,
        REGION,
        "DescribeImageAttribute",
        &[p("ImageId", image_id), p("Attribute", attribute)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading {attribute} back must succeed, got {status} with body {body}"
    );
    body
}

/// Every grantee the launch-permission read reports for `image_id`, as `(member, text)` pairs
/// grouped by grantee kind in the order the attribute reports them.
async fn reported_permissions(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
) -> Vec<(String, String)> {
    let body = describe_attribute(router, case, image_id, LAUNCH_PERMISSION).await;
    GRANTEE_MEMBERS
        .iter()
        .flat_map(|member| {
            elements(&body, member)
                .into_iter()
                .map(move |text| ((*member).to_string(), text))
        })
        .collect()
}

/// What `DescribeImages` reports for `Image$Public` of `image_id`.
async fn reported_public(router: &MultiServiceRouter, case: &str, image_id: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "DescribeImages",
        &[p("ImageId.1", image_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeImages for {image_id} must succeed, got {status} with body {body}"
    );
    element(&body, "isPublic").unwrap_or_default()
}

/// The AMI ids `DescribeImages` reports for the account's own images that `term` may launch —
/// the `ExecutableUsers` narrowing the launch permissions feed.
async fn executable_by(router: &MultiServiceRouter, case: &str, term: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        REGION,
        "DescribeImages",
        &[p("ExecutableBy.1", term), p("Owner.1", "self")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeImages for ExecutableBy={term} must succeed, got {status} with \
         body {body}"
    );
    elements(&body, "imageId")
}

/// `(member, text)` pairs owned, for comparing against what a read reported.
fn owned_pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(member, text)| ((*member).to_string(), (*text).to_string()))
        .collect()
}

/// One row of the reset table: what the image was shared with, and how many resets run.
struct Row {
    /// What this row is a case of, named in every assertion of it.
    case: &'static str,
    /// The `ModifyImageAttribute` calls that put the image into the state the reset acts on.
    setup: Vec<Vec<(String, String)>>,
    /// The grantees the attribute must report BEFORE the reset, so each row proves it started
    /// from the state it claims to.
    before: Vec<(&'static str, &'static str)>,
    /// What `Image$Public` must report before it.
    public_before: &'static str,
    /// How many times the reset is called — more than once where the row is about idempotence.
    resets: usize,
}

/// Rule: the call puts the launch permissions of the named AMI back to their default — none at
/// all — whatever they held before.
#[tokio::test]
async fn resets_the_launch_permissions_to_their_default() {
    let (router, engine) = super::ec2_query::emulator();

    let share_publicly = vec![
        p("Attribute", LAUNCH_PERMISSION),
        p("OperationType", "add"),
        p("UserGroup.1", "all"),
    ];
    // Rows differ along the kind of grantee, the count, the form the grant was made in and the
    // number of resets — what the rule generalises over. No row is the specification.
    let rows: Vec<Row> = vec![
        Row {
            case: "one account grant",
            setup: vec![vec![p("LaunchPermission.Add.1.UserId", GRANTEE_ACCOUNT)]],
            before: vec![("userId", GRANTEE_ACCOUNT)],
            public_before: "false",
            resets: 1,
        },
        Row {
            case: "two account grants, made in the flat form",
            setup: vec![vec![
                p("Attribute", LAUNCH_PERMISSION),
                p("OperationType", "add"),
                p("UserId.1", GRANTEE_ACCOUNT),
                p("UserId.2", OTHER_GRANTEE_ACCOUNT),
            ]],
            before: vec![
                ("userId", GRANTEE_ACCOUNT),
                ("userId", OTHER_GRANTEE_ACCOUNT),
            ],
            public_before: "false",
            resets: 1,
        },
        Row {
            case: "the all group alone, which is what makes the image public",
            setup: vec![share_publicly.clone()],
            before: vec![("group", "all")],
            public_before: "true",
            resets: 1,
        },
        Row {
            case: "the group beside an account, an organization and an organizational unit",
            setup: vec![
                share_publicly.clone(),
                vec![
                    p("LaunchPermission.Add.1.UserId", GRANTEE_ACCOUNT),
                    p("LaunchPermission.Add.2.OrganizationArn", ORGANIZATION_ARN),
                    p(
                        "LaunchPermission.Add.3.OrganizationalUnitArn",
                        ORGANIZATIONAL_UNIT_ARN,
                    ),
                ],
            ],
            before: vec![
                ("group", "all"),
                ("userId", GRANTEE_ACCOUNT),
                ("organizationArn", ORGANIZATION_ARN),
                ("organizationalUnitArn", ORGANIZATIONAL_UNIT_ARN),
            ],
            public_before: "true",
            resets: 1,
        },
        Row {
            case: "an image shared with nobody, which is already at the default",
            setup: Vec::new(),
            before: Vec::new(),
            public_before: "false",
            resets: 1,
        },
        Row {
            case: "a reset repeated, which has nothing left to drop",
            setup: vec![
                share_publicly.clone(),
                vec![p("LaunchPermission.Add.1.UserId", GRANTEE_ACCOUNT)],
            ],
            before: vec![("group", "all"), ("userId", GRANTEE_ACCOUNT)],
            public_before: "true",
            resets: 2,
        },
    ];

    for (row_index, row) in rows.iter().enumerate() {
        let case = row.case;
        // Each row acts on its OWN image, so one row's reset cannot be read as another's.
        let image_id = insert_own_image(&engine, &format!("reset-image-attribute-{row_index}"));
        // The caller-chosen bytes the store holds before anything is shared: the reset has to
        // give back exactly what the grants were charged, so this is read before and after.
        let budget_before = engine.state::<Ec2State>().lock().stored_bytes();

        for setup in &row.setup {
            modify(&router, case, &image_id, setup).await;
        }

        let before = reported_permissions(&router, case, &image_id).await;
        let expected_before = owned_pairs(&row.before);
        assert_eq!(
            before, expected_before,
            "case {case:?}: expected the attribute to hold {expected_before:?} before the \
             reset, got {before:?}"
        );
        let public_before = reported_public(&router, case, &image_id).await;
        assert_eq!(
            public_before, row.public_before,
            "case {case:?}: expected Image$Public to report {:?} before the reset, got \
             {public_before:?}",
            row.public_before
        );

        for attempt in 1..=row.resets {
            let (status, body) = reset_launch_permission(&router, &image_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: reset {attempt} must answer HTTP 200, got {status} with \
                 body {body}"
            );
        }

        let after = reported_permissions(&router, case, &image_id).await;
        assert_eq!(
            after,
            Vec::<(String, String)>::new(),
            "case {case:?}: the reset must leave no launch permission at all, got {after:?}"
        );
        let public_after = reported_public(&router, case, &image_id).await;
        assert_eq!(
            public_after, "false",
            "case {case:?}: the reset must leave the image private, got {public_after:?}"
        );
        // Only the ONE attribute it resets: the description the image was stored with stands.
        let description = describe_attribute(&router, case, &image_id, "description").await;
        // The text as the service wrote it, the five XML entities resolved: a description
        // carrying an apostrophe reaches the wire escaped.
        let reported = unescaped(&element(&description, "value").unwrap_or_default());
        assert_eq!(
            reported, "The account's own image",
            "case {case:?}: the reset must leave the description alone, got {reported:?} in \
             {description}"
        );
        let budget_after = engine.state::<Ec2State>().lock().stored_bytes();
        assert_eq!(
            budget_after, budget_before,
            "case {case:?}: the reset must give back every byte the dropped grants were \
             charged, expected {budget_before} held, got {budget_after}"
        );
    }
}

/// One refusal row: the request, and the status, code and message it must be refused with.
struct Refusal {
    /// What this row is a case of, named in every assertion of it.
    case: &'static str,
    /// The `ImageId` the request carries, or none at all.
    image_id: Option<String>,
    /// The members beside it.
    params: Vec<(String, String)>,
    /// The HTTP status of the refusal.
    status: u16,
    /// Its `<Code>`.
    code: &'static str,
    /// Its `<Message>`, built from the request the row sends.
    message: String,
}

/// Rule: a request that does not name an attribute this action can reset on an AMI the account
/// owns is refused, and no permission is dropped.
#[tokio::test]
async fn refuses_what_it_cannot_reset() {
    let (router, engine) = super::ec2_query::emulator();
    let own = insert_own_image(&engine, "reset-image-attribute-refusals");
    let (partner_public, partner_private) = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        (
            guard.insert_image(ImageSpec {
                name: "reset-image-attribute-partner-public".to_string(),
                description: "Another account's public image".to_string(),
                public: true,
                owner_id: PARTNER_ACCOUNT.to_string(),
                ..ImageSpec::default()
            }),
            guard.insert_image(ImageSpec {
                name: "reset-image-attribute-partner-private".to_string(),
                description: "Another account's private image".to_string(),
                owner_id: PARTNER_ACCOUNT.to_string(),
                ..ImageSpec::default()
            }),
        )
    };
    // The image every row that would have succeeded names is shared publicly AND with one
    // account, so a refusal that dropped anything shows up in the read at the end.
    let setup = "the image the refusals name";
    modify(
        &router,
        setup,
        &own,
        &[
            p("Attribute", LAUNCH_PERMISSION),
            p("OperationType", "add"),
            p("UserGroup.1", "all"),
            p("UserId.1", GRANTEE_ACCOUNT),
        ],
    )
    .await;

    let attribute = vec![p("Attribute", LAUNCH_PERMISSION)];
    let rows: Vec<Refusal> = vec![
        Refusal {
            case: "a value that is no AMI id at all",
            image_id: Some("not-an-ami".to_string()),
            params: attribute.clone(),
            status: 400,
            code: "InvalidAMIID.Malformed",
            message: "Invalid id: \"not-an-ami\"".to_string(),
        },
        Refusal {
            case: "a well-formed AMI id that names no image",
            image_id: Some("ami-0abc1234".to_string()),
            params: attribute.clone(),
            status: 400,
            code: "InvalidAMIID.NotFound",
            message: "The image id '[ami-0abc1234]' does not exist".to_string(),
        },
        Refusal {
            case: "another account's private image, which this account cannot see",
            image_id: Some(partner_private.clone()),
            params: attribute.clone(),
            status: 400,
            code: "InvalidAMIID.NotFound",
            message: format!("The image id '[{partner_private}]' does not exist"),
        },
        Refusal {
            case: "another account's public image, which this account does not own",
            image_id: Some(partner_public.clone()),
            params: attribute.clone(),
            status: 400,
            code: "AuthFailure",
            message: format!("Not authorized for images: [{partner_public}]"),
        },
        Refusal {
            // The modelled `ResetImageAttributeName` enum is the whole catalog, so a word
            // outside it is refused by the request walk before the handler runs — with the
            // validator's own code and the member path it failed at.
            case: "an attribute outside the one the action can reset",
            image_id: Some(own.clone()),
            params: vec![p("Attribute", "description")],
            status: 400,
            code: "ValidationError",
            message: format!(
                "1 validation error detected: Value 'description' at 'attribute' failed to \
                 satisfy constraint: Member must satisfy enum value set: [{LAUNCH_PERMISSION}]"
            ),
        },
        Refusal {
            case: "an attribute that arrives empty",
            image_id: Some(own.clone()),
            params: vec![p("Attribute", "")],
            status: 400,
            code: "ValidationError",
            message: format!(
                "1 validation error detected: Value '' at 'attribute' failed to satisfy \
                 constraint: Member must satisfy enum value set: [{LAUNCH_PERMISSION}]"
            ),
        },
        Refusal {
            case: "a request that names no attribute at all",
            image_id: Some(own.clone()),
            params: Vec::new(),
            status: 400,
            code: "MissingParameter",
            message: "The request must include the Attribute parameter. Add the required \
                      parameter and retry the request."
                .to_string(),
        },
        Refusal {
            case: "a request that names no image at all",
            image_id: None,
            params: attribute.clone(),
            status: 400,
            code: "MissingParameter",
            message: "The request must include the ImageId parameter. Add the required \
                      parameter and retry the request."
                .to_string(),
        },
        Refusal {
            case: "a dry run of a request that would have succeeded",
            image_id: Some(own.clone()),
            params: vec![p("Attribute", LAUNCH_PERMISSION), p("DryRun", "true")],
            status: 412,
            code: "DryRunOperation",
            message: "Request would have succeeded, but DryRun flag is set.".to_string(),
        },
        Refusal {
            case: "a dry run of a request that would have been refused",
            image_id: Some("ami-0abc1234".to_string()),
            params: vec![p("Attribute", LAUNCH_PERMISSION), p("DryRun", "true")],
            status: 400,
            code: "InvalidAMIID.NotFound",
            message: "The image id '[ami-0abc1234]' does not exist".to_string(),
        },
    ];

    for row in &rows {
        let case = row.case;
        let (status, body) = match &row.image_id {
            Some(image_id) => reset(&router, image_id, &row.params).await,
            None => call(&router, REGION, "ResetImageAttribute", &row.params).await,
        };
        assert_eq!(
            status, row.status,
            "case {case:?}: expected HTTP {}, got {status} with body {body}",
            row.status
        );
        assert_eq!(
            error_code(&body),
            row.code,
            "case {case:?}: expected the code {:?}, got body {body}",
            row.code
        );
        assert_eq!(
            error_message(&body),
            row.message,
            "case {case:?}: expected the message {:?}, got body {body}",
            row.message
        );
    }

    // Nothing above dropped anything: the image is still shared publicly and with the one
    // account it was granted to.
    let after = reported_permissions(&router, "after the refusals", &own).await;
    let expected = owned_pairs(&[("group", "all"), ("userId", GRANTEE_ACCOUNT)]);
    assert_eq!(
        after, expected,
        "the refused calls must leave the launch permissions as they stood, expected \
         {expected:?}, got {after:?}"
    );
    let public = reported_public(&router, "after the refusals", &own).await;
    assert_eq!(
        public, "true",
        "the refused calls must leave the image public, got {public:?}"
    );
}

/// Rule: the permissions the reset drops are the ones `DescribeImages` narrows its
/// `ExecutableUsers` on, and only the named AMI's, so the writer and that reader cannot
/// disagree about one grant.
#[tokio::test]
async fn drops_only_the_named_images_permissions() {
    let (router, engine) = super::ec2_query::emulator();
    let case = "two shared images, one of them reset";
    let reset_image = insert_own_image(&engine, "reset-image-attribute-narrowing-reset");
    let kept_image = insert_own_image(&engine, "reset-image-attribute-narrowing-kept");
    for image_id in [&reset_image, &kept_image] {
        modify(
            &router,
            case,
            image_id,
            &[p("LaunchPermission.Add.1.UserId", GRANTEE_ACCOUNT)],
        )
        .await;
    }

    let shared = executable_by(&router, case, GRANTEE_ACCOUNT).await;
    for image_id in [&reset_image, &kept_image] {
        assert!(
            shared.contains(image_id),
            "case {case:?}: {image_id} must be launchable by {GRANTEE_ACCOUNT} before the \
             reset, got {shared:?}"
        );
    }

    let (status, body) = reset_launch_permission(&router, &reset_image).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the reset must answer HTTP 200, got {status} with body {body}"
    );

    let narrowed = executable_by(&router, case, GRANTEE_ACCOUNT).await;
    assert!(
        !narrowed.contains(&reset_image),
        "case {case:?}: {reset_image} must no longer be launchable by {GRANTEE_ACCOUNT} after \
         the reset, got {narrowed:?}"
    );
    assert!(
        narrowed.contains(&kept_image),
        "case {case:?}: {kept_image} must still be launchable by {GRANTEE_ACCOUNT}, got \
         {narrowed:?}"
    );
    let kept = reported_permissions(&router, case, &kept_image).await;
    let expected = owned_pairs(&[("userId", GRANTEE_ACCOUNT)]);
    assert_eq!(
        kept, expected,
        "case {case:?}: the reset must leave the other image's grant alone, expected \
         {expected:?}, got {kept:?}"
    );
}
