// SPDX-License-Identifier: CC0-1.0

//! The deployment MODE a deployment is created in: the one place a request's
//! `deploymentMode` is asked whether the deployment it describes is one CodeDeploy
//! performs, and the one place a restart deployment's revision comes from.
//!
//! # The rule this module implements
//!
//! `deploymentMode` is "the type of deployment to create", over `DeploymentMode`
//! (`smithy_query(query="shape",shape="DeploymentMode")`: STANDARD | RESTART).
//! STANDARD "deploys the specified revision", while RESTART "restarts the
//! application on the target instances using the revision from the deployment
//! group's last successful deployment, without downloading a new revision", and
//! `RESTART` "is supported only for EC2/On-premises in-place deployments"
//! (`smithy_query(query="doc",shape="CreateDeploymentInput",member="deploymentMode")`).
//!
//! A restart deployment therefore does not take the thing a standard one takes: the
//! same documentation states, member by member, what such a call may not carry —
//!
//! * "The call is rejected for Amazon ECS and Lambda deployments."
//! * "The `revision` parameter (including its `s3Location` and `gitHubLocation`)
//!   must not be specified, and is rejected if provided. The revision is resolved by
//!   the service from the deployment group's last successful deployment."
//! * "The `updateOutdatedInstancesOnly` parameter must not be set to `true`, and is
//!   rejected if provided."
//!
//! — so a request that names one of them alongside RESTART describes a deployment
//! the service cannot perform and is REFUSED rather than accepted, with the error
//! the model binds for the member it named ([`restart_refusal`]), before a
//! deployment id is minted or anything is recorded against the group. A standard
//! deployment, and a request that named no mode at all (STANDARD "is the default
//! behavior if `deploymentMode` is not specified"), carry every one of those members
//! as before.
//!
//! # What a restart deployment deploys
//!
//! The revision a restart deployment runs is the one the service resolves for it —
//! "the revision from the deployment group's last successful deployment" — so it is
//! read out of this service's own deployment index rather than out of the request
//! ([`restart_revision`]), and the deployment is recorded with that revision, which
//! is what every later read of it reports. A deployment group whose deployments have
//! never succeeded holds no such revision, so there is nothing to restart and the
//! call is refused for the revision it has no source for (see
//! [`super::REVISION_LOCATION_MISSING`], the answer every `CreateDeployment` with
//! nothing to deploy earns).

use super::agent_deployment::COMPUTE_PLATFORM_SERVER;
use super::{
    ComAmazonawsCodedeployCodedeploy20141006State, DEPLOYMENT_STATUS_SUCCEEDED,
    DEPLOYMENT_TYPE_IN_PLACE,
};
use crate::ops::types::RevisionLocation;

/// The `DeploymentMode` that restarts the application on the deployment group's
/// targets instead of deploying a revision the caller supplies
/// (`smithy_query(query="shape",shape="DeploymentMode")`: STANDARD | RESTART).
pub const DEPLOYMENT_MODE_RESTART: &str = "RESTART";

/// Whether a request's `deploymentMode` asks for a restart deployment.
///
/// A request that names no mode gets STANDARD — "this is the default behavior if
/// `deploymentMode` is not specified" — so only the value RESTART is one.
#[must_use]
pub fn is_restart(deployment_mode: Option<&str>) -> bool {
    deployment_mode.is_some_and(|mode| mode.trim() == DEPLOYMENT_MODE_RESTART)
}

/// Why a restart deployment cannot be created as the request describes it, and the
/// modelled error the operation answers it with.
///
/// One variant per clause of the member's own documentation, each carrying the
/// sentence it is refused with: the operation maps the variant to the error the
/// model binds for that member, so what the caller has to change and which error
/// says so cannot drift apart.
#[derive(Debug, PartialEq, Eq)]
pub enum RestartRefusal {
    /// `InvalidRevisionException` (HTTP 400): the request supplied the revision a
    /// restart deployment resolves for itself.
    Revision(&'static str),
    /// `InvalidUpdateOutdatedInstancesOnlyValueException` (HTTP 400): the request
    /// asked a restart deployment to skip the targets already running the revision.
    UpdateOutdatedInstancesOnly(&'static str),
    /// `InvalidInputException` (HTTP 400): the deployment group's compute platform,
    /// or the style it deploys by, is not one a restart deployment runs on.
    Unsupported(String),
}

/// `InvalidRevisionException` (HTTP 400): the sentence a restart deployment that was
/// handed a revision is refused with.
///
/// Recorded behaviour, and entirely fixed text: it states where the revision comes
/// from instead, so no name, id or value of the request stands in it.
pub const RESTART_TAKES_NO_REVISION: &str =
    "Revision should not be specified for a restart deployment, the target revision of the \
     deployment group will be considered for deployment";

/// `InvalidUpdateOutdatedInstancesOnlyValueException` (HTTP 400): the sentence a
/// restart deployment that was asked to update only the outdated instances is
/// refused with.
///
/// The CLAUSE is the member's own documentation ("The `updateOutdatedInstancesOnly`
/// parameter must not be set to `true`, and is rejected if provided"); its WORDING is
/// not recorded anywhere this emulator could read, so the sentence states the rule in
/// the register of the recorded refusal beside it ([`RESTART_TAKES_NO_REVISION`]) and
/// is the one place to correct if a recording of it appears. Entirely fixed text,
/// for the same reason that one is.
pub const RESTART_TAKES_NO_UPDATE_OUTDATED_INSTANCES_ONLY: &str =
    "UpdateOutdatedInstancesOnly should not be specified for a restart deployment, the \
     application is restarted on every instance of the deployment group";

/// `InvalidInputException` (HTTP 400): the sentence a restart deployment of a
/// deployment that is not an EC2/On-premises in-place one is refused with.
///
/// The CLAUSE is the member's own documentation ("`RESTART` is supported only for
/// EC2/On-premises in-place deployments", and "the call is rejected for Amazon ECS
/// and Lambda deployments"); its WORDING is not recorded, so the sentence states the
/// rule in the register AWS states this operation's other `deploymentMode` refusal in
/// ("RESTARTED is not a valid deploymentMode. Valid values are STANDARD and
/// RESTART."), naming the deployment it cannot be asked of. The variable part is the
/// compute platform of the application the deployment group belongs to.
fn restart_unsupported(compute_platform: &str) -> String {
    format!(
        "RESTART is not a valid deploymentMode for the {compute_platform} compute platform. \
         RESTART is supported only for EC2/On-premises in-place deployments."
    )
}

/// `InvalidInputException` (HTTP 400): the same clause for a deployment group whose
/// platform runs restart deployments but whose STYLE is not the in-place one they
/// run. The variable part is the deployment type the group deploys by.
fn restart_unsupported_style(deployment_type: &str) -> String {
    format!(
        "RESTART is not a valid deploymentMode for a {deployment_type} deployment. RESTART is \
         supported only for EC2/On-premises in-place deployments."
    )
}

/// The refusal a restart deployment of this request earns, or `None` when the
/// request describes a restart deployment the service can perform — and `None` for
/// every deployment that is not a restart one, which carries these members as
/// before.
///
/// `compute_platform` is the platform of the application the deployment group belongs
/// to and `deployment_type` the type of deployment the group runs (its materialised
/// `deploymentStyle.deploymentType`); `carries_revision` and
/// `update_outdated_instances_only` are the two members the mode excludes, read off
/// the request.
///
/// The clauses are answered in the order the member's documentation states them: the
/// deployment this mode cannot be asked of at all, then each member it may not carry.
///
/// Call it from `CreateDeployment` once the application and the deployment group the
/// request names have been resolved — a request against a resource that does not
/// exist is answered for that resource — and BEFORE anything is stored.
#[must_use]
pub fn restart_refusal(
    deployment_mode: Option<&str>,
    compute_platform: &str,
    deployment_type: Option<&str>,
    carries_revision: bool,
    update_outdated_instances_only: bool,
) -> Option<RestartRefusal> {
    if !is_restart(deployment_mode) {
        return None;
    }
    if compute_platform != COMPUTE_PLATFORM_SERVER {
        return Some(RestartRefusal::Unsupported(restart_unsupported(
            compute_platform,
        )));
    }
    if let Some(deployment_type) = deployment_type
        .map(str::trim)
        .filter(|deployment_type| *deployment_type != DEPLOYMENT_TYPE_IN_PLACE)
    {
        return Some(RestartRefusal::Unsupported(restart_unsupported_style(
            deployment_type,
        )));
    }
    if carries_revision {
        return Some(RestartRefusal::Revision(RESTART_TAKES_NO_REVISION));
    }
    if update_outdated_instances_only {
        return Some(RestartRefusal::UpdateOutdatedInstancesOnly(
            RESTART_TAKES_NO_UPDATE_OUTDATED_INSTANCES_ONLY,
        ));
    }
    None
}

/// The revision a restart deployment of this deployment group runs: the one its last
/// SUCCESSFUL deployment ran, read out of the deployment index newest first.
///
/// The same index every report of a group's last successful deployment is derived
/// from ([`super::deployment_group_info`]), so the revision a restart deploys and the
/// one `lastSuccessfulDeployment` points at are one record. `None` for a group no
/// deployment of which has succeeded, and for one whose last successful deployment
/// holds no revision: there is then nothing for this call to restart.
#[must_use]
pub fn restart_revision(
    state: &ComAmazonawsCodedeployCodedeploy20141006State,
    application_name: &str,
    deployment_group_name: &str,
) -> Option<RevisionLocation> {
    state
        .deployment_order
        .iter()
        .rev()
        .filter_map(|id| state.deployments.get(id))
        .find(|deployment| {
            deployment.application_name == application_name
                && deployment.deployment_group_name.as_deref() == Some(deployment_group_name)
                && deployment.status == DEPLOYMENT_STATUS_SUCCEEDED
        })
        .and_then(|deployment| deployment.revision.clone())
}

#[cfg(test)]
mod tests {
    use super::{
        restart_refusal, RestartRefusal, RESTART_TAKES_NO_REVISION,
        RESTART_TAKES_NO_UPDATE_OUTDATED_INSTANCES_ONLY,
    };

    /// One row: the case, the mode the request named, the group's compute platform
    /// and deployment type, whether the request carried a revision, whether it asked
    /// for outdated instances only, and the refusal it earns.
    type Row = (
        &'static str,
        Option<&'static str>,
        &'static str,
        Option<&'static str>,
        bool,
        bool,
    );

    /// RULE: a restart deployment takes the revision from the deployment group's
    /// last successful deployment and runs only as an EC2/On-premises in-place
    /// deployment, so a request naming `deploymentMode` RESTART together with a
    /// member that documentation excludes — or against a deployment that mode cannot
    /// be asked of — is refused with that member's own error; a standard deployment
    /// carries all of them.
    ///
    /// The rows differ along the mode (RESTART, STANDARD, named by neither), the
    /// compute platform (`ComputePlatform`'s own values: Server | Lambda | ECS), the
    /// deployment type (`DeploymentType`: IN_PLACE | BLUE_GREEN) and each excluded
    /// member, together and apart.
    #[test]
    fn a_restart_deployment_refuses_the_members_its_mode_excludes() {
        let rows: Vec<(Row, Option<RestartRefusal>)> = vec![
            (
                ("a restart with nothing excluded", Some("RESTART"), "Server", Some("IN_PLACE"), false, false),
                None,
            ),
            (
                ("a restart carrying a revision", Some("RESTART"), "Server", Some("IN_PLACE"), true, false),
                Some(RestartRefusal::Revision(RESTART_TAKES_NO_REVISION)),
            ),
            (
                (
                    "a restart asking for outdated instances only",
                    Some("RESTART"),
                    "Server",
                    Some("IN_PLACE"),
                    false,
                    true,
                ),
                Some(RestartRefusal::UpdateOutdatedInstancesOnly(
                    RESTART_TAKES_NO_UPDATE_OUTDATED_INSTANCES_ONLY,
                )),
            ),
            (
                (
                    // The revision clause is stated first, so it is answered first.
                    "a restart carrying both excluded members",
                    Some("RESTART"),
                    "Server",
                    Some("IN_PLACE"),
                    true,
                    true,
                ),
                Some(RestartRefusal::Revision(RESTART_TAKES_NO_REVISION)),
            ),
            (
                ("a restart of a Lambda deployment", Some("RESTART"), "Lambda", Some("BLUE_GREEN"), false, false),
                Some(RestartRefusal::Unsupported(
                    "RESTART is not a valid deploymentMode for the Lambda compute platform. \
                     RESTART is supported only for EC2/On-premises in-place deployments."
                        .to_string(),
                )),
            ),
            (
                ("a restart of an ECS deployment", Some("RESTART"), "ECS", Some("BLUE_GREEN"), true, false),
                Some(RestartRefusal::Unsupported(
                    "RESTART is not a valid deploymentMode for the ECS compute platform. RESTART \
                     is supported only for EC2/On-premises in-place deployments."
                        .to_string(),
                )),
            ),
            (
                (
                    "a restart of a blue/green EC2/On-premises deployment",
                    Some("RESTART"),
                    "Server",
                    Some("BLUE_GREEN"),
                    false,
                    false,
                ),
                Some(RestartRefusal::Unsupported(
                    "RESTART is not a valid deploymentMode for a BLUE_GREEN deployment. RESTART \
                     is supported only for EC2/On-premises in-place deployments."
                        .to_string(),
                )),
            ),
            (
                ("a restart of a group holding no style", Some("RESTART"), "Server", None, false, false),
                None,
            ),
            (
                ("a standard deployment carrying a revision", Some("STANDARD"), "Server", Some("IN_PLACE"), true, true),
                None,
            ),
            (
                ("a deployment naming no mode", None, "Server", Some("IN_PLACE"), true, true),
                None,
            ),
            (
                ("a Lambda deployment naming no mode", None, "Lambda", Some("BLUE_GREEN"), true, false),
                None,
            ),
        ];

        for ((case, mode, platform, deployment_type, revision, outdated_only), expected) in rows {
            let answered =
                restart_refusal(mode, platform, deployment_type, revision, outdated_only);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
