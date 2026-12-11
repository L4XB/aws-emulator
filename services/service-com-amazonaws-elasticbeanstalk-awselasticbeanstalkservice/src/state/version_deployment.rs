// SPDX-License-Identifier: CC0-1.0

//! The DEPLOYMENT an update carries out on an environment's instances: how the
//! environment's configuration has it batched, whether the environment keeps
//! answering while it runs, and the event its landing records.
//!
//! `UpdateEnvironment` "deploys a new application version … in the running
//! environment", and HOW it reaches the instances is the environment's own
//! configuration: `aws:elasticbeanstalk:command` `DeploymentPolicy` chooses
//! between deploying to every instance at once and deploying in batches, with
//! `BatchSize` the "percentage or fixed number of Amazon EC2 instances in the
//! Auto Scaling group on which to simultaneously perform deployments" and
//! `BatchSizeType` saying "whether BatchSize is a fixed number of instances or a
//! percentage of them" (`super::configuration_option_catalog`, this service's
//! own published option descriptions).
//!
//! Two things follow from that choice, and both are what a client picks a policy
//! FOR:
//!
//! * a deployment reaches the instances ONE BATCH AT A TIME, so it takes a batch
//!   per batch of instances rather than finishing at the instant it is asked for
//!   ([`DeploymentBatches`]) — each batch is one [`STATUS_TRANSITION_SPAN`], the
//!   span this emulator gives every change the clock owes, so an environment
//!   deploying in four batches is `Updating` for four of them;
//! * WHICH release the address answers with while it runs follows the batches: an
//!   instance a batch has reached runs the new release and every other instance
//!   goes on running the previous one ([`Environment::served_release`]), so a
//!   client sampling the address during a BATCHED deployment is answered by both
//!   at once — the mixed-version window — while `AllAtOnce` ("deploy the new
//!   version to all instances simultaneously") covers every instance in ONE batch
//!   and switches them together. RECORDED behaviour: a deployment keeps the
//!   environment answering whatever its policy — an `AllAtOnce` deployment of a
//!   two-instance environment answers its sampler throughout, with at most an
//!   incidental blip — so what the policy decides is whether the switch is
//!   batched or atomic, not whether the address answers at all.
//!
//! The deployment is recorded on the environment for exactly as long as it is in
//! flight, beside the status change the clock owes for it, and its landing is
//! what records the event Elastic Beanstalk logs for a version that reached the
//! instances ([`VERSION_DEPLOYED_EVENT`]).

use super::*;

/// The event Elastic Beanstalk records for a deployment that has reached the
/// instances a running environment is made of.
///
/// RECORDED behaviour: the model carries no event text, and this is the sentence
/// the service logs, in full — it has no variable part, so a client scanning
/// `DescribeEvents` for a landed deployment matches it as it stands. It is
/// recorded once per deployment that lands an application version, between the
/// `is starting.`/`completed successfully.` pair of the call that asked for it
/// and dated by the instant the deployment landed.
pub const VERSION_DEPLOYED_EVENT: &str =
    "New application version was deployed to running EC2 instances.";

/// The event Elastic Beanstalk records for a deployment that FAILED on the
/// instances a running environment is made of.
///
/// RECORDED behaviour: the sentence the service logs, in full, with the severity
/// a failure carries ([`SEVERITY_ERROR`]) — it has no variable part, so a client
/// scanning `DescribeEvents` for a deployment that did not land matches it as it
/// stands.
pub const DEPLOYMENT_FAILED_EVENT: &str = "Failed to deploy application.";

/// WHAT a deployment does when it reaches the instances: it lands the version it
/// carries, or it fails there.
///
/// A deployment FAILS when the release it carries is one the platform cannot
/// deploy at all — an application version whose source bundle was delivered and
/// carries no file the platform could start
/// ([`ApplicationVersion::undeployable_bundle`]). Nothing of it reaches the
/// instances: they go on running the release they were running, which is the one
/// the environment then reports again ([`InFlightDeployment::previous_version_label`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeploymentOutcome {
    /// The deployment reaches the instances batch by batch and lands.
    Lands,
    /// The deployment fails on them and lands nothing.
    Fails,
}

/// The deployment POLICY and its values are the ones this service's own option
/// catalog publishes ([`OPTION_DEPLOYMENT_POLICY`] and [`DEPLOYMENT_POLICIES`]
/// in [`super::configuration_option_catalog`]): this module reads them and
/// declares none of its own, so the set a configuration may put in force and the
/// set carried out here are one list — and a value that catalog does not publish
/// never reaches a stored configuration
/// ([`super::configuration_setting_validation`]). What this module adds is what
/// each of them DOES: how many batches the deployment takes, and whether the
/// environment keeps answering while it runs ([`DeploymentBatches`]).
///
/// How many batches a policy that stands up a replacement set of instances
/// takes: the set is launched, then the traffic moves onto it.
///
/// CHOSEN: Elastic Beanstalk publishes no number of batches for `Immutable` and
/// `TrafficSplitting` — what it documents is that the new version goes onto
/// fresh instances and the traffic is moved over once they are up, which is the
/// two stages counted here.
const REPLACEMENT_SET_BATCHES: usize = 2;

/// How a deployment is batched over an environment's instances: how many batches
/// it takes, and whether the instances outside the running batch keep serving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeploymentBatches {
    /// How many batches the deployment is carried out in — at least one, since a
    /// deployment that reaches no batch of instances is no deployment.
    pub batches: usize,
    /// How many instances ONE of those batches covers.
    pub batch: usize,
    /// How many instances the environment is made of, which the batches above
    /// cover between them.
    pub instances: usize,
}

impl DeploymentBatches {
    /// How the configuration `settings` has a deployment to `instances`
    /// instances batched.
    ///
    /// The policy decides the shape; `BatchSize` and `BatchSizeType` decide how
    /// many instances one batch of a batched policy covers — a fixed count, or a
    /// percentage of the group, rounded UP so a batch is never empty and the
    /// whole group is covered. An environment the store holds no instances for
    /// is deployed in one batch: there is nothing to divide.
    pub fn of(settings: &[ConfigurationOptionSetting], instances: usize) -> Self {
        let policy = deployment_policy(settings);
        let batched = batch_size(settings, instances).min(instances.max(1));
        let rolling_batches = instances.div_ceil(batched.max(1)).max(1);
        match policy.as_str() {
            DEPLOYMENT_POLICY_ROLLING => Self {
                batches: rolling_batches,
                batch: batched,
                instances,
            },
            DEPLOYMENT_POLICY_ROLLING_WITH_ADDITIONAL_BATCH => Self {
                // The additional batch is launched beside the group, so it is one
                // batch more than the rolling deployment itself.
                batches: rolling_batches.saturating_add(1),
                batch: batched,
                instances,
            },
            DEPLOYMENT_POLICY_IMMUTABLE | DEPLOYMENT_POLICY_TRAFFIC_SPLITTING => Self {
                batches: REPLACEMENT_SET_BATCHES,
                // The replacement set is stood up and the traffic then moves
                // onto it, so each stage carries half of the group.
                batch: instances.div_ceil(REPLACEMENT_SET_BATCHES),
                instances,
            },
            // "Deploy the new version to all instances simultaneously": ONE
            // batch, covering every instance, so the release they run switches
            // together instead of instance by instance. The documented default,
            // and what a value the catalog does not publish falls back to.
            _ => Self {
                batches: 1,
                batch: instances,
                instances,
            },
        }
    }

    /// How long the deployment takes: one [`STATUS_TRANSITION_SPAN`] per batch,
    /// which is what makes a batched deployment observable while it runs.
    pub fn duration(&self) -> Duration {
        STATUS_TRANSITION_SPAN.saturating_mul(u32::try_from(self.batches).unwrap_or(1).max(1))
    }

    /// How long is LEFT of it once the release it carries has started on the
    /// first batch of instances: a span per batch still to be reached.
    ///
    /// Starting the release on an instance is that instance's batch being
    /// carried out, so a deployment whose release had to come up has spent its
    /// first span on exactly that
    /// ([`PendingStatus::waits_for_the_application`]).
    pub fn remaining_duration(&self) -> Duration {
        STATUS_TRANSITION_SPAN.saturating_mul(
            u32::try_from(self.batches.saturating_sub(1)).unwrap_or(0),
        )
    }
}

/// The deployment policy `settings` puts in force, lower-cased comparisons
/// aside: the value the configuration carries, or
/// [`DEPLOYMENT_POLICY_ALL_AT_ONCE`] — the option's documented default — for a
/// configuration that states none.
fn deployment_policy(settings: &[ConfigurationOptionSetting]) -> String {
    option_value(settings, NAMESPACE_COMMAND, OPTION_DEPLOYMENT_POLICY)
        .map(str::trim)
        .filter(|policy| !policy.is_empty())
        .unwrap_or(DEPLOYMENT_POLICY_ALL_AT_ONCE)
        .to_string()
}

/// How many instances ONE batch of a batched deployment covers, for the
/// configuration `settings` over `instances` instances.
///
/// `BatchSizeType` says which of the two `BatchSize` is: a `Fixed` count of
/// instances, or a `Percentage` of the group — the option's documented default,
/// whose own default is the whole group. A percentage is rounded UP, so a batch
/// is never empty, and a count is held to at least one instance for the same
/// reason.
fn batch_size(settings: &[ConfigurationOptionSetting], instances: usize) -> usize {
    let stated = option_value(settings, NAMESPACE_COMMAND, OPTION_BATCH_SIZE)
        .and_then(|value| value.trim().parse::<usize>().ok());
    let percentage = option_value(settings, NAMESPACE_COMMAND, OPTION_BATCH_SIZE_TYPE)
        .map(str::trim)
        .is_none_or(|kind| kind.eq_ignore_ascii_case(BATCH_SIZE_TYPE_PERCENTAGE));
    let size = match (percentage, stated) {
        (true, Some(share)) => {
            let share = share.min(usize::try_from(MAX_PUBLISHED_BATCH_SIZE).unwrap_or(100));
            (instances * share).div_ceil(100)
        }
        // The default batch size is the whole of the group ("deploy to all of
        // the instances at once"), which is one batch however many there are.
        (true, None) => instances,
        (false, Some(count)) => count,
        (false, None) => instances,
    };
    size.max(1)
}

/// The deployment an environment is CARRYING OUT: how it is batched, and the
/// application version it lands where it lands one.
///
/// Held on the environment for exactly as long as the status change the clock
/// owes for the update, so what the environment ANSWERS while it deploys and
/// what its landing RECORDS are read off one record.
#[derive(Debug, Clone)]
pub struct InFlightDeployment {
    /// How the environment's configuration has this deployment batched.
    pub batches: DeploymentBatches,
    /// The application version this deployment lands, for a deployment that
    /// carries one — `UpdateEnvironment(VersionLabel=…)`, which "deploys the
    /// named application version to the environment". `None` for an update that
    /// deploys only a configuration change, which lands no new release and so
    /// records no deployment event.
    pub version_label: Option<String>,
    /// The release the instances were RUNNING when this deployment started: what
    /// every instance outside a completed batch goes on serving while the
    /// deployment runs, and what the environment reports again if it fails.
    pub previous_version_label: Option<String>,
    /// WHEN the release this deployment carries started RUNNING on the first
    /// batch of the environment's instances, which its batch schedule is counted
    /// from: one batch completes every [`STATUS_TRANSITION_SPAN`] from there
    /// ([`Self::instances_updated`]).
    ///
    /// `None` while the deployment has not reached the instances at all — the
    /// release is still coming up on them
    /// ([`PendingStatus::waits_for_the_application`]) — and then no instance
    /// carries it.
    pub reached_at: Option<Instant>,
    /// Whether the deployment lands the release it carries or fails on the
    /// instances.
    pub outcome: DeploymentOutcome,
}

impl InFlightDeployment {
    /// The deployment an update deploying `option_settings` to an environment of
    /// `instances` instances carries out, landing `version_label` where the
    /// request named one over the `previous` release the instances are running.
    ///
    /// The settings are the ones the update DEPLOYS — the configuration this
    /// deployment is carrying out — so a call that chooses a deployment policy
    /// and deploys a version together is carried out under the policy it chose.
    pub fn of(
        option_settings: &[ConfigurationOptionSetting],
        instances: usize,
        version_label: Option<&str>,
        previous: Option<&str>,
        outcome: DeploymentOutcome,
    ) -> Self {
        Self {
            batches: DeploymentBatches::of(option_settings, instances),
            version_label: version_label.map(str::to_string),
            previous_version_label: previous.map(str::to_string),
            // The deployment has not reached the instances yet: the release it
            // carries has to be running on them first, which is what the
            // completion of the update waits for.
            reached_at: None,
            outcome,
        }
    }

    /// Whether this deployment lands nothing at all ([`DeploymentOutcome`]).
    pub fn fails(&self) -> bool {
        self.outcome == DeploymentOutcome::Fails
    }

    /// How many of the environment's instances are running the release this
    /// deployment carries at the instant `at`: the instances of every batch that
    /// has COMPLETED — the first of them the moment the release started running
    /// there ([`Self::reached_at`]), and one more batch every
    /// [`STATUS_TRANSITION_SPAN`] after that.
    ///
    /// NONE of them for a deployment that has not reached the instances yet, and
    /// none for one that FAILS on them: nothing of it reaches them, so every
    /// instance goes on running the previous release.
    pub fn instances_updated(&self, at: Instant) -> usize {
        let Some(reached_at) = self.reached_at else {
            return 0;
        };
        self.instances_updated_after(at.saturating_duration_since(reached_at))
    }

    /// The same count, `elapsed` after the release started running on the first
    /// batch — the form that holds the SCHEDULE on its own: one batch is reached
    /// the moment the release is running, and one more every
    /// [`STATUS_TRANSITION_SPAN`] after that.
    ///
    /// NONE of them for a deployment that FAILS on the instances: nothing of it
    /// reaches them, so every instance goes on running the previous release
    /// however long it has been running.
    pub fn instances_updated_after(&self, elapsed: Duration) -> usize {
        if self.fails() {
            return 0;
        }
        let span = STATUS_TRANSITION_SPAN.as_nanos().max(1);
        let completed = usize::try_from(elapsed.as_nanos() / span)
            .unwrap_or(usize::MAX)
            .saturating_add(1)
            .min(self.batches.batches);
        completed
            .saturating_mul(self.batches.batch)
            .min(self.batches.instances)
    }

    /// The event this deployment's LANDING records, with the severity it carries,
    /// or `None` for one that lands no application version: a configuration-only
    /// update records the pair of bookends its call always records and nothing
    /// between them.
    ///
    /// A deployment that FAILED records the failure whatever it carried: the
    /// deployment itself is what did not land.
    pub fn landing_event(&self) -> Option<(&'static str, &'static str)> {
        if self.fails() {
            return Some((DEPLOYMENT_FAILED_EVENT, SEVERITY_ERROR));
        }
        self.version_label
            .as_ref()
            .map(|_| (VERSION_DEPLOYED_EVENT, SEVERITY_INFO))
    }
}

/// WHICH release of an environment one request is served by: the application
/// version the instance answering it is running, and the process that instance
/// runs it as ([`Environment::app_process_generation`]).
///
/// The two travel together: an instance a batch has reached runs the NEW release
/// in the process that deployment started, and one no batch has reached yet runs
/// the previous release in the process it was already running — so a client
/// sampling the address during a batched deployment is answered by both, which is
/// what a rolling deployment looks like from outside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServedRelease {
    /// The application version the instance is running, or `None` for an
    /// environment running none.
    pub version_label: Option<String>,
    /// The process that instance runs it as.
    pub generation: u64,
}

impl Environment {
    /// WHICH release the request numbered `ordinal` is served by at the instant
    /// `at` ([`ServedRelease`]).
    ///
    /// Requests are spread over the environment's instances in turn, the way the
    /// load balancer in front of one spreads them, so the share of them answered
    /// by the new release is the share of INSTANCES a batched deployment has
    /// already reached ([`InFlightDeployment::instances_updated`]).
    ///
    /// An environment with no deployment in flight runs one release on every
    /// instance: the version it reports, in the process its instances are running.
    pub fn served_release(&self, ordinal: u64, at: Instant) -> ServedRelease {
        let deployed = ServedRelease {
            version_label: self.version_label.clone(),
            generation: self.app_process_generation,
        };
        // A deployment is in flight exactly while the status change the clock
        // owes for it is outstanding: the record is cleared as that change is
        // materialised ([`Self::materialize_due`]).
        let Some(deployment) = self
            .in_flight_deployment
            .as_ref()
            .filter(|_| self.pending_status.is_some())
        else {
            return deployed;
        };
        let instances = deployment.batches.instances.max(1);
        let answering = usize::try_from(ordinal % instances as u64).unwrap_or(0);
        if answering < deployment.instances_updated(at) {
            // An instance the deployment has reached runs the release it
            // carries, as the process that deployment put on it — the process
            // the whole environment is running once the deployment has landed.
            return ServedRelease {
                version_label: deployment.version_label.clone(),
                generation: self.app_process_generation.saturating_add(1),
            };
        }
        ServedRelease {
            version_label: deployment.previous_version_label.clone(),
            generation: self.app_process_generation,
        }
    }

    /// The next request's place in the round the instances are served in, and
    /// move the round on.
    ///
    /// The cursor of the load balancer in front of the environment: it belongs to
    /// the traffic rather than to the resource, so it moves no status, consumes
    /// no quota and changes nothing a control-plane caller reads.
    pub fn next_served_instance(&mut self) -> u64 {
        let ordinal = self.served_instance_cursor;
        self.served_instance_cursor = ordinal.wrapping_add(1);
        ordinal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One configuration over one instance count, and the batching it has.
    struct Row<'a> {
        case: &'a str,
        policy: Option<&'a str>,
        batch_size: Option<&'a str>,
        batch_size_type: Option<&'a str>,
        instances: usize,
        batches: usize,
    }

    fn setting(namespace: &str, name: &str, value: &str) -> ConfigurationOptionSetting {
        ConfigurationOptionSetting {
            resource_name: None,
            namespace: Some(namespace.to_string()),
            option_name: Some(name.to_string()),
            value: Some(value.to_string()),
        }
    }

    /// RULE: a deployment is carried out one batch of instances at a time — the
    /// policy and the batch size the environment's configuration states decide
    /// how many batches that is, and so how long the deployment takes.
    #[test]
    fn a_deployment_is_batched_by_the_configuration_in_force() {
        // The rows span what the rule generalises over: every policy the
        // catalog publishes, a configuration that states none, both batch size
        // types, a batch size that divides the group and one that does not, a
        // size past the group, and an environment with no instances at all.
        let rows: &[Row<'_>] = &[
            Row {
                case: "the default configuration",
                policy: None,
                batch_size: None,
                batch_size_type: None,
                instances: 4,
                batches: 1,
            },
            Row {
                case: "all at once",
                policy: Some(DEPLOYMENT_POLICY_ALL_AT_ONCE),
                batch_size: Some("1"),
                batch_size_type: Some("Fixed"),
                instances: 4,
                batches: 1,
            },
            Row {
                case: "rolling, one instance at a time",
                policy: Some(DEPLOYMENT_POLICY_ROLLING),
                batch_size: Some("1"),
                batch_size_type: Some("Fixed"),
                instances: 4,
                batches: 4,
            },
            Row {
                case: "rolling, two instances at a time over three",
                policy: Some(DEPLOYMENT_POLICY_ROLLING),
                batch_size: Some("2"),
                batch_size_type: Some("Fixed"),
                instances: 3,
                batches: 2,
            },
            Row {
                case: "rolling, a quarter of the group at a time",
                policy: Some(DEPLOYMENT_POLICY_ROLLING),
                batch_size: Some("25"),
                batch_size_type: Some("Percentage"),
                instances: 8,
                batches: 4,
            },
            Row {
                case: "rolling, a third of a group that thirds unevenly",
                policy: Some(DEPLOYMENT_POLICY_ROLLING),
                batch_size: Some("30"),
                batch_size_type: Some("Percentage"),
                instances: 10,
                batches: 4,
            },
            Row {
                case: "rolling, a batch larger than the group",
                policy: Some(DEPLOYMENT_POLICY_ROLLING),
                batch_size: Some("20"),
                batch_size_type: Some("Fixed"),
                instances: 3,
                batches: 1,
            },
            Row {
                case: "rolling with an additional batch",
                policy: Some(DEPLOYMENT_POLICY_ROLLING_WITH_ADDITIONAL_BATCH),
                batch_size: Some("1"),
                batch_size_type: Some("Fixed"),
                instances: 2,
                batches: 3,
            },
            Row {
                case: "immutable",
                policy: Some(DEPLOYMENT_POLICY_IMMUTABLE),
                batch_size: None,
                batch_size_type: None,
                instances: 4,
                batches: REPLACEMENT_SET_BATCHES,
            },
            Row {
                case: "traffic splitting",
                policy: Some(DEPLOYMENT_POLICY_TRAFFIC_SPLITTING),
                batch_size: None,
                batch_size_type: None,
                instances: 4,
                batches: REPLACEMENT_SET_BATCHES,
            },
            Row {
                case: "rolling over an environment holding no instance",
                policy: Some(DEPLOYMENT_POLICY_ROLLING),
                batch_size: Some("1"),
                batch_size_type: Some("Fixed"),
                instances: 0,
                batches: 1,
            },
        ];
        for row in rows {
            let mut settings = Vec::new();
            if let Some(policy) = row.policy {
                settings.push(setting(
                    NAMESPACE_COMMAND,
                    OPTION_DEPLOYMENT_POLICY,
                    policy,
                ));
            }
            if let Some(size) = row.batch_size {
                settings.push(setting(NAMESPACE_COMMAND, OPTION_BATCH_SIZE, size));
            }
            if let Some(kind) = row.batch_size_type {
                settings.push(setting(NAMESPACE_COMMAND, OPTION_BATCH_SIZE_TYPE, kind));
            }
            let batched = DeploymentBatches::of(&settings, row.instances);
            assert_eq!(
                batched.batches, row.batches,
                "case {:?}: expected {} batch(es), got {:?}",
                row.case, row.batches, batched
            );
            // The deployment takes one transition span per batch, so a batched
            // one is observable while it runs.
            assert_eq!(
                batched.duration(),
                STATUS_TRANSITION_SPAN * u32::try_from(row.batches).unwrap_or(1),
                "case {:?}: expected one transition span per batch, got {:?}",
                row.case,
                batched.duration()
            );
        }
    }

    /// RULE: a deployment records the landing event exactly when it lands an
    /// application version, and one that FAILED on the instances records the
    /// failure the service logs for it instead.
    #[test]
    fn only_a_deployment_landing_a_version_records_the_landing_event() {
        let settings = Vec::new();
        let with_version = InFlightDeployment::of(
            &settings,
            1,
            Some("v2"),
            Some("v1"),
            DeploymentOutcome::Lands,
        );
        assert_eq!(
            with_version.landing_event(),
            Some((VERSION_DEPLOYED_EVENT, SEVERITY_INFO)),
            "case \"a version deployment\": expected the landing event, got {:?}",
            with_version.landing_event()
        );
        let configuration_only =
            InFlightDeployment::of(&settings, 1, None, Some("v1"), DeploymentOutcome::Lands);
        assert_eq!(
            configuration_only.landing_event(),
            None,
            "case \"a configuration-only update\": expected no landing event, got {:?}",
            configuration_only.landing_event()
        );
        let failing = InFlightDeployment::of(
            &settings,
            1,
            Some("v-bad"),
            Some("v1"),
            DeploymentOutcome::Fails,
        );
        assert_eq!(
            failing.landing_event(),
            Some((DEPLOYMENT_FAILED_EVENT, SEVERITY_ERROR)),
            "case \"a deployment that failed on the instances\": expected the failure event, got \
             {:?}",
            failing.landing_event()
        );
        // And nothing of it reaches the instances, however long it has been
        // running: every instance goes on running the previous release.
        assert_eq!(
            failing.instances_updated_after(STATUS_TRANSITION_SPAN * 10),
            0,
            "case \"a deployment that failed on the instances\": expected no instance to carry \
             the release it tried to land, got {}",
            failing.instances_updated_after(STATUS_TRANSITION_SPAN * 10)
        );
    }

    /// RULE: a batched deployment reaches the instances ONE BATCH AT A TIME —
    /// the first batch the moment the release it carries is running there, one
    /// more every transition span after that — so while it runs the instances the
    /// deployment has reached carry the new release and the rest carry the
    /// previous one. A deployment that has reached none of them yet carries
    /// nowhere.
    #[test]
    fn a_batched_deployment_reaches_one_batch_of_instances_per_span() {
        let settings = [
            setting(
                NAMESPACE_COMMAND,
                OPTION_DEPLOYMENT_POLICY,
                DEPLOYMENT_POLICY_ROLLING,
            ),
            setting(NAMESPACE_COMMAND, OPTION_BATCH_SIZE, "1"),
            setting(NAMESPACE_COMMAND, OPTION_BATCH_SIZE_TYPE, "Fixed"),
        ];
        // The rows span what the rule generalises over: the group size, and how
        // far past the moment the release started running the question is asked.
        let rows: &[(&str, usize, u32, usize)] = &[
            ("the release has just started running", 4, 0, 1),
            ("one span later", 4, 1, 2),
            ("two spans later", 4, 2, 3),
            ("every batch reached", 4, 3, 4),
            ("past the end of the deployment", 4, 9, 4),
            ("a two-instance group, one span in", 2, 1, 2),
            ("an environment holding no instance", 0, 1, 0),
        ];
        for (case, instances, spans, expected) in rows {
            let deployment = InFlightDeployment::of(
                &settings,
                *instances,
                Some("v2"),
                Some("v1"),
                DeploymentOutcome::Lands,
            );
            // Nothing carries the release while the deployment has not reached
            // the instances at all, which is the state a deployment starts in.
            assert!(
                deployment.reached_at.is_none(),
                "case {case:?}: expected a deployment to start out having reached no instance"
            );
            // The schedule, counted from the moment the release started running
            // on the first batch.
            let elapsed = STATUS_TRANSITION_SPAN * *spans + STATUS_TRANSITION_SPAN / 2;
            let updated = deployment.instances_updated_after(elapsed);
            assert_eq!(
                updated, *expected,
                "case {case:?}: expected {expected} of {instances} instance(s) to carry the new \
                 release {spans} span(s) in, got {updated}"
            );
        }
    }
}
