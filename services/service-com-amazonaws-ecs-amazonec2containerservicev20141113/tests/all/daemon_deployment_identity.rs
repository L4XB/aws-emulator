// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY of a daemon deployment: which deployment a create answers with, and the form
//! of the id the ARN of any deployment this service mints ends in.
//!
//! The rules under test, each asserted over a table that spans its class rather than over the
//! one request that exposed it:
//!
//! * `CreateDaemonResponse$deploymentArn` is "The Amazon Resource Name (ARN) of the INITIAL
//!   daemon deployment", so it is a property of the daemon settled when the daemon was created:
//!   every answer to a create of that daemon — the create itself and the idempotent repeat of
//!   it under the same `clientToken` — reports the rollout that creation started, never a later
//!   rollout and never a second deployment, while `DescribeDaemon` goes on reporting the most
//!   recent one;
//! * the id a DEPLOYMENT ARN of this service ends in is minted by the service as an opaque
//!   fixed-width token over the mixed-case alphanumerics — the same id form a service
//!   deployment's ARN carries — whichever call mints the deployment (the create's rollout, an
//!   update's rollout, the drain a delete starts), and such an ARN reads back through
//!   `DescribeDaemonDeployments` as the rollout it names.
//!
//! Every case drives the emulator through the shared wire harness in [`crate::ecs_wire`], the
//! same front door a client uses, so nothing reaches into the state struct and a response that
//! is not computed from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::daemon_scheduling::{
    create_managed_provider, describe_daemon, register_daemon_definition, IMAGE,
};
use crate::ecs_wire::{
    create_cluster, is_deployment_id, list, ok, refusal, service, string, ACCOUNT,
    DEPLOYMENT_ID_WIDTH, SIGNED_REGION,
};

/// The id segment of a daemon-deployment ARN — everything after its last `/`.
fn deployment_id_of(arn: &str, case: &str) -> String {
    arn.rsplit_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected a daemon-deployment ARN, got {arn:?}"))
        .1
        .to_string()
}

/// The prefix every daemon-deployment ARN of `daemon` in `cluster` carries, up to its id.
fn deployment_arn_prefix(cluster: &str, daemon: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:daemon-deployment/{cluster}/{daemon}/")
}

/// `CreateDaemon` over `request`, answering the daemon ARN and the deployment ARN it reports.
async fn create_daemon(router: &MultiServiceRouter, request: Value, case: &str) -> (String, String) {
    let body = ok(router, "CreateDaemon", request, case).await;
    (
        string(&body, "daemonArn", case),
        string(&body, "deploymentArn", case),
    )
}

/// `UpdateDaemon` for one daemon onto `definition`, answering the ARN of the rollout it started.
async fn update_daemon(
    router: &MultiServiceRouter,
    daemon_arn: &str,
    provider: &str,
    definition: &str,
    case: &str,
) -> String {
    let body = ok(
        router,
        "UpdateDaemon",
        json!({
            "daemonArn": daemon_arn,
            "daemonTaskDefinitionArn": definition,
            "capacityProviderArns": [provider],
        }),
        case,
    )
    .await;
    string(&body, "deploymentArn", case)
}

/// The ARNs of every rollout `ListDaemonDeployments` reports for one daemon, sorted, so a case
/// compares the SET of a daemon's deployments before and after a call.
async fn deployment_arns(router: &MultiServiceRouter, daemon_arn: &str, case: &str) -> Vec<String> {
    let body = ok(
        router,
        "ListDaemonDeployments",
        json!({ "daemonArn": daemon_arn }),
        case,
    )
    .await;
    let mut arns: Vec<String> = list(&body, "daemonDeployments", case)
        .iter()
        .map(|summary| string(summary, "daemonDeploymentArn", case))
        .collect();
    arns.sort();
    arns
}

#[tokio::test]
async fn a_create_reports_the_daemons_initial_deployment_whatever_rollouts_followed_it() {
    let router = service();
    const CLUSTER: &str = "daemon-initial-rollout";
    const DAEMON: &str = "agents";
    const TOKEN: &str = "token-0001";
    const CASE: &str = "setup";
    create_cluster(&router, CLUSTER, CASE).await;
    let provider = create_managed_provider(&router, CLUSTER, "mi-initial", CASE).await;
    // Several revisions of one family, so each update below really moves the daemon onto
    // another configuration and captures a rollout of its own.
    let definitions = {
        let mut registered = Vec::new();
        for _ in 0..3 {
            registered
                .push(register_daemon_definition(&router, "daemoninitialrollout", IMAGE, CASE).await);
        }
        registered
    };

    let request = json!({
        "clusterArn": CLUSTER,
        "daemonName": DAEMON,
        "daemonTaskDefinitionArn": definitions[0],
        "capacityProviderArns": [provider.clone()],
        "clientToken": TOKEN,
    });
    let (daemon_arn, initial) = create_daemon(&router, request.clone(), "the create").await;

    // The rows differ along HOW MANY rollouts of the daemon have followed its creation when the
    // create is repeated: none at all, one update, and a second update — the repeat is the same
    // request each time, so what changes between the rows is only the daemon's rollout history.
    let rows: [(&str, Option<&String>); 3] = [
        ("no rollout since the create", None),
        ("one update since the create", Some(&definitions[1])),
        ("a second update since the create", Some(&definitions[2])),
    ];
    for (case, onto) in rows {
        let newest = match onto {
            Some(definition) => update_daemon(&router, &daemon_arn, &provider, definition, case).await,
            None => initial.clone(),
        };
        let before = deployment_arns(&router, &daemon_arn, case).await;
        let (repeated_daemon, reported) = create_daemon(&router, request.clone(), case).await;
        assert_eq!(
            (repeated_daemon.as_str(), reported.as_str()),
            (daemon_arn.as_str(), initial.as_str()),
            "case {case:?}: expected the repeat of the create to report the daemon's initial \
             deployment, got {reported:?}"
        );
        // The repeat is the SAME create, so it mints no deployment of its own: the daemon holds
        // exactly the rollouts it held before the call.
        assert_eq!(
            deployment_arns(&router, &daemon_arn, case).await,
            before,
            "case {case:?}: expected the repeated create to start no rollout of its own"
        );
        // ... and the daemon itself goes on reporting the MOST RECENT rollout, which is what
        // `DaemonDetail$deploymentArn` is, so the two members are not one value.
        let daemon = describe_daemon(&router, &daemon_arn, case).await;
        assert_eq!(
            string(&daemon, "deploymentArn", case),
            newest,
            "case {case:?}: expected the daemon to report its most recent rollout, got {daemon}"
        );
    }
}

#[tokio::test]
async fn every_daemon_deployment_this_service_mints_carries_an_opaque_deployment_id() {
    let router = service();
    const CLUSTER: &str = "daemon-rollout-ids";
    const DAEMON: &str = "agents";
    const CASE: &str = "setup";
    create_cluster(&router, CLUSTER, CASE).await;
    let provider = create_managed_provider(&router, CLUSTER, "mi-rollout-ids", CASE).await;
    let first_definition =
        register_daemon_definition(&router, "daemonrolloutids", IMAGE, CASE).await;
    let second_definition =
        register_daemon_definition(&router, "daemonrolloutids", IMAGE, CASE).await;

    // One deployment per KIND of call that mints one: the rollout a create starts, the rollout
    // an update starts, and the drain a delete starts.
    let (daemon_arn, created) = create_daemon(
        &router,
        json!({
            "clusterArn": CLUSTER,
            "daemonName": DAEMON,
            "daemonTaskDefinitionArn": first_definition,
            "capacityProviderArns": [provider.clone()],
        }),
        "the create's rollout",
    )
    .await;
    let updated = update_daemon(
        &router,
        &daemon_arn,
        &provider,
        &second_definition,
        "an update's rollout",
    )
    .await;
    let drained = {
        let body = ok(
            &router,
            "DeleteDaemon",
            json!({ "daemonArn": daemon_arn }),
            "the delete's drain",
        )
        .await;
        string(&body, "deploymentArn", "the delete's drain")
    };

    let minted: [(&str, &str); 3] = [
        ("the rollout a create starts", &created),
        ("the rollout an update starts", &updated),
        ("the drain a delete starts", &drained),
    ];
    let prefix = deployment_arn_prefix(CLUSTER, DAEMON);
    let mut ids: Vec<String> = Vec::new();
    for (case, arn) in minted {
        assert!(
            arn.starts_with(&prefix),
            "case {case:?}: expected a daemon-deployment ARN of this daemon, got {arn:?}"
        );
        let id = deployment_id_of(arn, case);
        assert!(
            is_deployment_id(&id),
            "case {case:?}: expected an opaque {DEPLOYMENT_ID_WIDTH}-character alphanumeric \
             deployment id, got {id:?}"
        );
        // Every deployment is its own resource, so no two of them are named by one id.
        assert!(
            !ids.contains(&id),
            "case {case:?}: expected an id of its own, got {id:?} again"
        );
        ids.push(id);
        // And the ARN reads back as the rollout it names, so the id is the handle the client
        // was given rather than a value nothing resolves.
        let body = ok(
            &router,
            "DescribeDaemonDeployments",
            json!({ "daemonDeploymentArns": [arn] }),
            case,
        )
        .await;
        assert_eq!(
            list(&body, "daemonDeployments", case)
                .iter()
                .map(|deployment| string(deployment, "daemonDeploymentArn", case))
                .collect::<Vec<String>>(),
            vec![arn.to_string()],
            "case {case:?}: expected the minted ARN to read back as its rollout, got {body}"
        );
    }

    // The other half of the form rule: a value in the id's place that is OUTSIDE that form
    // could name no deployment of any account, so the read is refused about the member that
    // carried it. The rows differ along HOW the value departs from the form — the uuid the
    // revisions below a daemon are numbered by, a token one character either side of the
    // width, and one of the width carrying a character outside the alphabet.
    let outside_the_form: [(&str, String); 4] = [
        (
            "a uuid in the id's place",
            "7f3c1a2b-9d84-4e55-b0c6-2a1f5e6d7c88".to_string(),
        ),
        (
            "a token one character short of the width",
            "a".repeat(DEPLOYMENT_ID_WIDTH - 1),
        ),
        (
            "a token one character past the width",
            "a".repeat(DEPLOYMENT_ID_WIDTH + 1),
        ),
        (
            "a token of the width with a hyphen in it",
            format!("{}-{}", "a".repeat(10), "b".repeat(10)),
        ),
    ];
    for (case, id) in outside_the_form {
        let (code, message) = refusal(
            &router,
            "DescribeDaemonDeployments",
            json!({ "daemonDeploymentArns": [format!("{prefix}{id}")] }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("InvalidParameterException", "Request parameter(s) are invalid."),
            "case {case:?}: expected the unusable identifier to be refused, got {code:?} with \
             {message:?}"
        );
    }
}
