// SPDX-License-Identifier: CC0-1.0

//! The END OF LIFE of an IAM instance profile association, driven end to end over the wire the
//! service speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol"), through
//! the shared [`super::ec2_query`] harness.
//!
//! The rule under test: an association BINDS an instance to an instance profile, so its life
//! cannot outlast the instance's — once the instance it names has ended, EC2 has no association
//! to report for it, and `DescribeIamInstanceProfileAssociations` reports it as ABSENT rather
//! than as a terminal row (the operation's own `Filters` documentation lists the selectable
//! `state` values as only "associating | associated | disassociating" — see
//! `smithy_query(query="operation",operation="DescribeIamInstanceProfileAssociations")` and
//! `smithy_query(query="shape",shape="IamInstanceProfileAssociationState")`). An explicit
//! `DisassociateIamInstanceProfile` is therefore not the only thing that ends an association:
//! terminating the instance ends it too, through the same end-of-life path — the association
//! stops giving the instance a profile at once, and the clock takes the record away a transition
//! span later, after which the instance's association set is EMPTY and stays empty.
//!
//! Each row of the table below is a distinct input along what the rule generalises over:
//!
//! * WHICH writer recorded the association — `AssociateIamInstanceProfile` over an already
//!   launched instance, or `RunInstances` naming the profile for the instance it mints;
//! * how the request SPELLED the profile — by name or by ARN;
//! * WHERE the association stood when the termination arrived — still in its `associating` span,
//!   or settled in `associated`;
//! * HOW the caller asks about it afterwards — the whole store, the `instance-id` filter (the
//!   narrowing a teardown waiter uses), or the `AssociationIds` the request names.
//!
//! Every row keeps a SECOND instance with its own association that is never terminated, so a row
//! shows the terminated instance's association going and nothing else going with it.
//!
//! Nothing here waits for a span: each row looks AGAIN until the condition holds or a deadline
//! far past the service's own transition span passes, so no outcome depends on how fast the host
//! runs.

use std::time::Duration;

use ec2::state::{
    IAM_INSTANCE_PROFILE_ASSOCIATION_STATE_ASSOCIATED,
    IAM_INSTANCE_PROFILE_ASSOCIATION_STATE_DISASSOCIATING, TRANSITION_DELAY,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{elements, error_code, filters, indexed};
use super::wire::{Param, child, child_text, document, param};

/// The Region every call here is signed for: the account's default VPC and its default subnets
/// are seeded for the emulator's default Region, and every instance below is launched into one
/// of them.
const REGION: &str = "us-east-1";

/// The AMI every launch here names. Which image an instance was launched from has nothing to do
/// with the profile it runs as, so one serves every row.
const AMI: &str = "ami-0123456789abcdef0";

/// The EC2 code for an association id this service could have issued and holds no association
/// for — what a describe narrowed to an association that has ended answers.
const INVALID_ASSOCIATION_ID_NOT_FOUND: &str = "InvalidAssociationID.NotFound";

/// The deadline every poll below gives up at: a large multiple of the service's own transition
/// span, derived from it rather than written down, so the two cannot drift. Generous, because
/// what is under test is the state the store REACHES rather than how fast it reaches it — all
/// this bounds is a store that never converges at all.
fn poll_deadline() -> Duration {
    TRANSITION_DELAY * 60
}

/// How long a poll waits before looking again: short enough that the deadline above costs many
/// looks rather than one.
fn poll_interval() -> Duration {
    Duration::from_millis(20)
}

/// One EC2 emulator over its own engine, as [`super::ec2_query::emulator`] builds it.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One `action` call carrying `params`.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// `IamInstanceProfile.Name=<name>`, the request's name spelling of a profile.
fn by_name(name: &str) -> Vec<Param> {
    vec![param("IamInstanceProfile.Name", name)]
}

/// `IamInstanceProfile.Arn=<arn>`, the request's ARN spelling of a profile.
fn by_arn(arn: &str) -> Vec<Param> {
    vec![param("IamInstanceProfile.Arn", arn)]
}

/// The ARN of the instance profile this account holds under `name`, as the emulator's one ARN
/// builder renders it.
fn profile_arn(name: &str) -> String {
    engine::emulator_arn("iam", "", &format!("instance-profile/{name}"))
}

/// Which writer recorded the association a row terminates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Writer {
    /// `AssociateIamInstanceProfile` over an instance launched without a profile.
    Associate,
    /// `RunInstances` naming the profile for the instance it mints.
    Launch,
}

/// How a row asks about the association after the instance has been terminated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Narrowing {
    /// The whole store: the association must not be among what the describe reports.
    WholeStore,
    /// `Filters.instance-id=<the terminated instance>`: the set must be EMPTY, which is the
    /// convergence signal a teardown waits on.
    InstanceIdFilter,
    /// `AssociationIds=<the association>`: an id the store holds no association for is refused.
    AssociationIds,
}

/// One row: `(case, which writer recorded it, how the profile was spelled, whether the clock
/// settled the association before the termination, how the row asks about it afterwards)`.
struct Row {
    case: &'static str,
    writer: Writer,
    profile: Vec<Param>,
    settle_first: bool,
    narrowing: Narrowing,
}

/// One association as a report of it reads.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    id: String,
    instance_id: Option<String>,
    state: Option<String>,
}

/// Every association a response carries: the elements that have an `associationId` child, which
/// is one per `item` of the describe's set.
fn reported(case: &str, body: &str) -> Vec<Reported> {
    let document = document(case, body);
    document
        .descendants()
        .filter(|node| node.is_element() && child(*node, "associationId").is_some())
        .map(|node| Reported {
            id: child_text(node, "associationId").unwrap_or_default(),
            instance_id: child_text(node, "instanceId"),
            state: child_text(node, "state"),
        })
        .collect()
}

/// Launch one instance, with `profile` as its `IamInstanceProfile` parameters, and answer its id.
async fn launch(case: &str, router: &MultiServiceRouter, profile: &[Param]) -> String {
    let mut params = vec![
        param("ImageId", AMI),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    params.extend_from_slice(profile);
    let (status, body) = call(router, "RunInstances", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the launch must succeed, got {status}: {body}"
    );
    let launched = elements(&body, "instanceId");
    let [instance_id] = launched.as_slice() else {
        panic!("case {case:?}: one launched instance, got {launched:?}");
    };
    instance_id.clone()
}

/// Give `instance_id` the profile `profile` names and answer the association id recorded.
async fn associate(
    case: &str,
    router: &MultiServiceRouter,
    instance_id: &str,
    profile: &[Param],
) -> String {
    let mut params = vec![param("InstanceId", instance_id)];
    params.extend_from_slice(profile);
    let (status, body) = call(router, "AssociateIamInstanceProfile", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the association must be recorded, got {status}: {body}"
    );
    let association = reported(case, &body);
    let [association] = association.as_slice() else {
        panic!("case {case:?}: one association, got {association:?} in {body}");
    };
    association.id.clone()
}

/// One `DescribeIamInstanceProfileAssociations` carrying `params`.
async fn describe_associations(
    router: &MultiServiceRouter,
    params: &[Param],
) -> (u16, String) {
    call(router, "DescribeIamInstanceProfileAssociations", params).await
}

/// The association the store reports over `instance_id`, through the `instance-id` filter the
/// operation documents — `None` when it reports none at all.
async fn association_over(
    case: &str,
    router: &MultiServiceRouter,
    instance_id: &str,
) -> Option<Reported> {
    let (status, body) =
        describe_associations(router, &filters(&[("instance-id", &[instance_id])])).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the describe must succeed, got {status}: {body}"
    );
    let held = reported(case, &body);
    assert!(
        held.len() <= 1,
        "case {case:?}: at most one association names {instance_id}, got {held:?}"
    );
    held.into_iter().next()
}

/// The ARN of the instance profile `DescribeInstances` reports `instance_id` running as, or
/// `None` when it reports the instance running as none.
async fn described_profile_arn(
    case: &str,
    router: &MultiServiceRouter,
    instance_id: &str,
) -> Option<String> {
    let (status, body) = call(
        router,
        "DescribeInstances",
        &[param("InstanceId.1", instance_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the describe must succeed, got {status}: {body}"
    );
    let document = document(case, &body);
    let instance = document
        .descendants()
        .find(|node| {
            node.is_element()
                && child_text(*node, "instanceId").as_deref() == Some(instance_id)
                && child(*node, "instanceState").is_some()
        })
        .unwrap_or_else(|| panic!("case {case:?}: no instance {instance_id} in {body}"));
    child(instance, "iamInstanceProfile").and_then(|profile| child_text(profile, "arn"))
}

/// Terminate `instance_id`.
async fn terminate(case: &str, router: &MultiServiceRouter, instance_id: &str) {
    let (status, body) = call(
        router,
        "TerminateInstances",
        &indexed("InstanceId", &[instance_id]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the termination must succeed, got {status}: {body}"
    );
}

/// Look again until the association `association_id` over `instance_id` has stopped being
/// reported — as `narrowing` asks about it — or [`poll_deadline`] passes.
///
/// The CONDITION is what this waits for, not a span: the removal is owed to the clock, so a
/// loaded host costs more looks rather than a failure.
async fn poll_until_absent(
    case: &str,
    router: &MultiServiceRouter,
    narrowing: Narrowing,
    association_id: &str,
    instance_id: &str,
) {
    let deadline = tokio::time::Instant::now() + poll_deadline();
    loop {
        let (status, body) = match narrowing {
            Narrowing::WholeStore => describe_associations(router, &[]).await,
            Narrowing::InstanceIdFilter => {
                describe_associations(router, &filters(&[("instance-id", &[instance_id])])).await
            }
            Narrowing::AssociationIds => {
                describe_associations(router, &indexed("AssociationId", &[association_id])).await
            }
        };
        let gone = match narrowing {
            // The id names no association any more, which is what every operation of this
            // service that resolves an association id answers for one it holds none for.
            Narrowing::AssociationIds => {
                status == 400 && error_code(&body) == INVALID_ASSOCIATION_ID_NOT_FOUND
            }
            _ => {
                status == 200
                    && !reported(case, &body)
                        .iter()
                        .any(|association| association.id == association_id)
            }
        };
        if gone {
            // The set the recording's waiter reads is EMPTY for that instance, and stays empty.
            if narrowing == Narrowing::InstanceIdFilter {
                let held = reported(case, &body);
                assert!(
                    held.is_empty(),
                    "case {case:?}: the association set of {instance_id} must be empty once its \
                     association has ended, got {held:?}"
                );
            }
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the association {association_id} over the terminated instance \
             {instance_id} must stop being reported, last read {status} with body {body}"
        );
        tokio::time::sleep(poll_interval()).await;
    }
}

/// Look again until the association over `instance_id` reports `state`, or [`poll_deadline`]
/// passes. The move is the clock's, so this waits for the STATE rather than for the span.
async fn poll_until_state(case: &str, router: &MultiServiceRouter, instance_id: &str, state: &str) {
    let deadline = tokio::time::Instant::now() + poll_deadline();
    loop {
        let held = association_over(case, router, instance_id).await;
        if held
            .as_ref()
            .and_then(|association| association.state.clone())
            .as_deref()
            == Some(state)
        {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the association over {instance_id} must reach {state:?}, last read \
             {held:?}"
        );
        tokio::time::sleep(poll_interval()).await;
    }
}

#[tokio::test]
async fn terminating_an_instance_ends_the_association_over_it() {
    let rows = vec![
        Row {
            case: "associate by name, settled, asked through the instance-id filter",
            writer: Writer::Associate,
            profile: by_name("teardown-probe"),
            settle_first: true,
            narrowing: Narrowing::InstanceIdFilter,
        },
        Row {
            case: "associate by arn, still associating, asked over the whole store",
            writer: Writer::Associate,
            profile: by_arn(&profile_arn("teardown-probe-arn")),
            settle_first: false,
            narrowing: Narrowing::WholeStore,
        },
        Row {
            case: "launched with the profile by name, settled, asked by association id",
            writer: Writer::Launch,
            profile: by_name("launch-probe"),
            settle_first: true,
            narrowing: Narrowing::AssociationIds,
        },
        Row {
            case: "launched with the profile by arn, still associating, asked through the \
                   instance-id filter",
            writer: Writer::Launch,
            profile: by_arn(&profile_arn("launch-probe-arn")),
            settle_first: false,
            narrowing: Narrowing::InstanceIdFilter,
        },
    ];

    for row in rows {
        let Row {
            case,
            writer,
            profile,
            settle_first,
            narrowing,
        } = row;
        let router = emulator();

        // The instance this row terminates, with its association recorded by the writer the row
        // names.
        let (instance_id, association_id) = match writer {
            Writer::Associate => {
                let instance_id = launch(case, &router, &[]).await;
                let association_id = associate(case, &router, &instance_id, &profile).await;
                (instance_id, association_id)
            }
            Writer::Launch => {
                let instance_id = launch(case, &router, &profile).await;
                let association = association_over(case, &router, &instance_id)
                    .await
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: the launch must record an association")
                    });
                assert_eq!(
                    association.instance_id.as_deref(),
                    Some(instance_id.as_str()),
                    "case {case:?}: the association must be over the launched instance, got \
                     {association:?}"
                );
                (instance_id, association.id)
            }
        };

        // The instance nothing here terminates, with an association of its own: whatever the
        // termination below takes away, this one must still stand.
        let bystander = launch(case, &router, &by_name("bystander-profile")).await;
        let bystander_association = association_over(case, &router, &bystander)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the bystander must hold an association"))
            .id;

        if settle_first {
            poll_until_state(
                case,
                &router,
                &instance_id,
                IAM_INSTANCE_PROFILE_ASSOCIATION_STATE_ASSOCIATED,
            )
            .await;
        }

        terminate(case, &router, &instance_id).await;

        // From the instant the instance started shutting down it no longer RUNS AS the profile:
        // the instance report stops advertising it, and the association is no longer reported as
        // one that binds the two — it is either already gone or on its way out.
        let advertised = described_profile_arn(case, &router, &instance_id).await;
        assert_eq!(
            advertised, None,
            "case {case:?}: a terminated instance must advertise no IAM instance profile, got \
             {advertised:?}"
        );
        let held = association_over(case, &router, &instance_id).await;
        let state = held.as_ref().and_then(|association| association.state.clone());
        assert!(
            state.is_none()
                || state.as_deref() == Some(IAM_INSTANCE_PROFILE_ASSOCIATION_STATE_DISASSOCIATING),
            "case {case:?}: the association over a terminated instance must be on its way out, \
             got {held:?}"
        );

        // And the clock takes it away: the association stops being reported, however the caller
        // asks about it.
        poll_until_absent(case, &router, narrowing, &association_id, &instance_id).await;

        // And it STAYS away: the store read afterwards holds the bystander's association and
        // nothing else, so the record was taken away rather than hidden from one narrowing.
        let (status, body) = describe_associations(&router, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the describe must succeed, got {status}: {body}"
        );
        let remaining: Vec<String> = reported(case, &body)
            .into_iter()
            .map(|association| association.id)
            .collect();
        assert_eq!(
            remaining,
            vec![bystander_association.clone()],
            "case {case:?}: only the association over the instance that was not terminated may \
             remain, got {remaining:?}"
        );
        // The bystander still RUNS AS its profile, so the termination took away exactly one
        // association and left the other instance's report alone.
        let bystander_profile = described_profile_arn(case, &router, &bystander).await;
        assert_eq!(
            bystander_profile,
            Some(profile_arn("bystander-profile")),
            "case {case:?}: the instance that was not terminated must still run as its profile, \
             got {bystander_profile:?}"
        );
    }
}
