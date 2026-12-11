// SPDX-License-Identifier: CC0-1.0

//! The TRANSITIONS an environment goes through, and what the clock owes each of
//! them.
//!
//! Every operation that acts on a running environment — the update, the rebuild,
//! the application-server restart, the abort, the termination and the managed
//! action Elastic Beanstalk carries out itself — moves the environment into the
//! status it reports while that work runs and leaves the return to its settled
//! status for the clock to make due ([`PendingStatus`]). What MATERIALISES those
//! changes lives here too, so what a transition promises and what applying it
//! does cannot drift apart: the status, the health, the configuration a
//! deployment deploys, the process the instances run and the event the completion
//! records are one piece of behaviour.
//!
//! Split out of [`super`], which holds the store the environments live in and the
//! record each of them is.

use super::*;

impl Environment {
    /// Count the deployment that is starting now: the next number, since "this
    /// number increases by one each time that you deploy source code or change
    /// instance configuration settings".
    pub(super) fn begin_deployment(&mut self) {
        self.deployment_id = self.deployment_id.saturating_add(1);
    }

    /// Provision a FRESH set of Amazon Web Services resources for this
    /// environment, replacing whatever it held.
    ///
    /// The launch `CreateEnvironment` starts provisions them, and the rebuild
    /// `RebuildEnvironment` starts — which "deletes and recreates all of the
    /// Amazon Web Services resources … for a specified environment" — provisions
    /// them again, so both reach the inventory the same way and a resource a
    /// rebuild replaced is reported under its new name.
    pub fn provision_resources(&mut self) {
        self.resources = Some(EnvironmentResources::provision(
            &self.environment_id,
            &self.region,
            self.tier.as_ref(),
            &self.option_settings,
        ));
        // The instances this environment runs were launched by this
        // provisioning, so the week a managed replacement of them is due after
        // starts here.
        self.instances_replaced_at = now();
    }

    /// Replace the Amazon EC2 instances this environment runs, as a managed
    /// instance replacement does, keeping every other resource it is made of:
    /// the Auto Scaling group launches each instance again, so each one is a
    /// new instance with its own id, and the week until the next replacement is
    /// counted from `at`.
    pub fn replace_instances(&mut self, at: ::aws_smithy_types::DateTime) {
        if let Some(resources) = self.resources.as_mut() {
            resources.replace_instances();
        }
        // Each instance is a NEW instance, which starts the application for
        // itself: the process the replaced instances were running is gone.
        self.restart_the_application_process();
        self.instances_replaced_at = at;
        self.date_updated = at;
    }

    /// Start the application again on this environment's instances: the process
    /// they were running is replaced, so what it held in memory is gone and
    /// whatever the application mints when it starts is minted again
    /// ([`Self::app_process_generation`]).
    pub(super) fn restart_the_application_process(&mut self) {
        self.app_process_generation = self.app_process_generation.saturating_add(1);
    }

    /// Start the managed action `action_description` on this environment:
    /// Elastic Beanstalk is now updating it ("Updating: Environment is in the
    /// process of updating its configuration settings or application version"),
    /// which is what a client polling the environment sees until the action
    /// finishes, and the return to `Ready` is what the clock owes one
    /// [`STATUS_TRANSITION_SPAN`] later — the same span the action's own
    /// completion is due in, so the environment is available again exactly when
    /// the action has been carried out.
    ///
    /// The update is NOT reported as abortable: `AbortableOperationInProgress`
    /// covers the update a caller asked for, which `AbortEnvironmentUpdate`
    /// cancels, and a managed action is the service's own maintenance.
    ///
    /// Health goes `Grey`/`Pending` for the duration, as the model documents for
    /// an environment whose "health checks are suspended during an
    /// UpdateEnvironment or RestartEnvironment request".
    pub fn begin_managed_action(&mut self, request_id: &str, action_description: &str) {
        // Elastic Beanstalk carries the action out ON the environment's
        // instances — a platform update, a replacement of the instances
        // themselves — so it deploys them again.
        self.begin_deployment();
        self.status = STATUS_UPDATING.to_string();
        self.health = HEALTH_GREY.to_string();
        self.health_status = Some(HEALTH_STATUS_PENDING.to_string());
        self.date_updated = now();
        self.pending_status = Some(PendingStatus::completion_to_ready(
            request_id,
            format!("{action_description} completed successfully."),
        ).deploying_the_application());
    }

    /// Start the move to `Terminating`, with the move to `Terminated` due one
    /// [`STATUS_TRANSITION_SPAN`] from now. `request_id` is the request asking
    /// for the termination, which the completion event is then attributed to.
    pub fn begin_termination(&mut self, request_id: &str) {
        self.status = STATUS_TERMINATING.to_string();
        self.health = HEALTH_GREY.to_string();
        self.health_status = Some(HEALTH_STATUS_PENDING.to_string());
        self.abortable_operation_in_progress = false;
        self.date_updated = now();
        // Whatever deployment was in flight goes with the environment: there is
        // nothing left for it to land on.
        self.in_flight_deployment = None;
        self.pending_status = Some(PendingStatus {
            due_at: Instant::now() + STATUS_TRANSITION_SPAN,
            due_date: due_date(),
            status: STATUS_TERMINATED.to_string(),
            health: HEALTH_GREY.to_string(),
            // A terminated environment runs nothing, so it reports no health
            // status at all rather than one of the running values.
            health_status: None,
            abortable_operation_in_progress: false,
            request_id: request_id.to_string(),
            completion_message: "terminateEnvironment completed successfully.".to_string(),
            completion_severity: SEVERITY_INFO,
            // A termination deploys nothing: the instances the process ran on are
            // gone with the environment.
            deploys_the_application: false,
            // And there is no release coming up on them to wait for.
            waits_for_the_application: false,
            waits_until: Instant::now(),
        });
    }

    /// Start a rebuild: RebuildEnvironment "deletes and recreates all of the
    /// Amazon Web Services resources … for a specified environment and forces a
    /// restart", so Elastic Beanstalk is working on an environment that is
    /// already running — "Updating: Environment is in the process of updating its
    /// configuration settings or application version", the status every operation
    /// that acts on a RUNNING environment reports, since "Launching" is the
    /// status of "initial deployment" alone — and the move back to `Ready` is
    /// what the clock then owes, exactly as after CreateEnvironment.
    pub fn begin_rebuild(&mut self, request_id: &str) {
        // The rebuild "forces a restart": the environment is deployed onto the
        // resources it recreates below, which is a deployment of its own.
        self.begin_deployment();
        self.status = STATUS_UPDATING.to_string();
        self.health = HEALTH_GREY.to_string();
        self.health_status = Some(HEALTH_STATUS_PENDING.to_string());
        self.date_updated = now();
        // "Deletes and recreates all of the Amazon Web Services resources (for
        // example: the Auto Scaling group, load balancer, etc.) for a specified
        // environment": every resource the environment reported is replaced by
        // the one created in its place.
        self.provision_resources();
        self.pending_status = Some(
            PendingStatus::completion_to_ready(
                request_id,
                "rebuildEnvironment completed successfully.",
            )
            .deploying_the_application(),
        );
    }

    /// Start an application-server restart: Elastic Beanstalk is working on an
    /// environment that is already running, so it reports `Updating`
    /// ("Environment is in the process of updating its configuration settings or
    /// application version") until the restart finishes, with its health checks
    /// suspended — the model's `Health` doc gives that as the `Grey` case
    /// ("health checks are suspended during an UpdateEnvironment or
    /// RestartEnvironment request"). The status and the health the environment
    /// reported before the restart are what the clock owes back: a restart
    /// redeploys nothing, so the environment comes back exactly as it was.
    pub fn begin_app_server_restart(&mut self, request_id: &str) {
        let restored = PendingStatus {
            due_at: Instant::now() + STATUS_TRANSITION_SPAN,
            due_date: due_date(),
            status: self.status.clone(),
            health: self.health.clone(),
            health_status: self.health_status.clone(),
            // A restart neither starts nor ends a cancellable operation, so the
            // flag the environment reported is what it reports after it.
            abortable_operation_in_progress: self.abortable_operation_in_progress,
            request_id: request_id.to_string(),
            completion_message: "restartAppServer completed successfully.".to_string(),
            completion_severity: SEVERITY_INFO,
            // The process is replaced HERE, by the restart itself, not when the
            // environment comes back: "causes the environment to restart the
            // application container server running on each Amazon EC2 instance",
            // which the restart does to the instances it already has.
            deploys_the_application: false,
            // The restart has already replaced the process below, so the
            // environment's return waits for nothing.
            waits_for_the_application: false,
            waits_until: Instant::now(),
        };
        // The application container server on each instance is restarted: the
        // process those instances were running is replaced, while the instances
        // themselves are not.
        self.restart_the_application_process();
        self.status = STATUS_UPDATING.to_string();
        self.health = HEALTH_GREY.to_string();
        self.health_status = Some(HEALTH_STATUS_PENDING.to_string());
        self.date_updated = now();
        self.pending_status = Some(restored);
    }

    /// Start the cancellation of the in-progress update this environment
    /// reports: the environment moves to `Aborting` ("Environment is in the
    /// process of aborting a deployment"), stops reporting an abortable
    /// operation — the one in flight is already being cancelled — and the
    /// return to `Ready` is what the clock then owes, one
    /// [`STATUS_TRANSITION_SPAN`] later. `request_id` is the request asking for
    /// the cancellation, which the completion event is then attributed to.
    ///
    /// Health goes `Grey`/`Pending` for the duration, as the model documents
    /// for an environment whose "health checks are suspended during an
    /// UpdateEnvironment or RestartEnvironment request".
    pub fn begin_abort(&mut self, request_id: &str) {
        // "Cancels in-progress environment configuration update": the
        // configuration that update was deploying never reaches the
        // environment, so the draft it created stops waiting to be deployed and
        // becomes the draft of a deployment that did not happen — "failed: This
        // is a draft configuration that failed to deploy" — which "remains in
        // existence until it is deleted with"
        // `DeleteEnvironmentConfiguration`.
        if let Some(draft) = self
            .draft_configuration
            .as_mut()
            .filter(|draft| draft.is_pending())
        {
            draft.fail();
        }
        self.status = STATUS_ABORTING.to_string();
        self.health = HEALTH_GREY.to_string();
        self.health_status = Some(HEALTH_STATUS_PENDING.to_string());
        self.abortable_operation_in_progress = false;
        self.date_updated = now();
        // The deployment the update was carrying out is cancelled, so it is no
        // longer in flight: nothing of it lands, and the instances it had not
        // reached keep the process they were running.
        self.in_flight_deployment = None;
        self.pending_status = Some(PendingStatus::completion_to_ready(
            request_id,
            "abortEnvironmentUpdate completed successfully.",
        ));
    }

    /// Start the update `UpdateEnvironment` asks for: the environment moves to
    /// `Updating` ("Environment is in the process of updating its configuration
    /// settings or application version"), reports an abortable operation in
    /// progress — `AbortableOperationInProgress` is "true: There is an update in
    /// progress", which is what `AbortEnvironmentUpdate` then cancels — and the
    /// return to `Ready` is what the clock owes one [`STATUS_TRANSITION_SPAN`]
    /// later. `request_id` is the request asking for the update, which the
    /// completion event is then attributed to.
    ///
    /// `draft` is the configuration this update is deploying, for an update that
    /// changes the environment's configuration at all: "when updating the
    /// configuration settings to a new template or individual settings, a draft
    /// configuration is created". It becomes the environment's deployed
    /// configuration when the clock completes this update (see
    /// [`Self::materialize_due`]) — until then the environment keeps running the
    /// configuration it already had. An update that deploys no configuration
    /// change passes `None`, which leaves whatever draft the environment already
    /// carries where it is: a draft "remains in existence until it is deleted"
    /// by `DeleteEnvironmentConfiguration`.
    ///
    /// Health goes `Grey`/`Pending` for the duration, as the model documents for
    /// an environment whose "health checks are suspended during an
    /// UpdateEnvironment or RestartEnvironment request".
    ///
    /// `deployment` is how the configuration this update deploys has the
    /// deployment CARRIED OUT ([`version_deployment`]): the return to `Ready` is
    /// owed one [`STATUS_TRANSITION_SPAN`] per batch, rather than one span
    /// whatever the policy, and the record is what says whether the environment
    /// keeps answering while the deployment runs and whether its landing records
    /// a deployed release.
    pub fn begin_update(
        &mut self,
        request_id: &str,
        draft: Option<DraftConfiguration>,
        deployment: InFlightDeployment,
    ) {
        // The update deploys an application version or a configuration change,
        // which is what the deployment id counts.
        self.begin_deployment();
        if let Some(draft) = draft {
            self.draft_configuration = Some(draft);
        }
        self.status = STATUS_UPDATING.to_string();
        self.health = HEALTH_GREY.to_string();
        self.health_status = Some(HEALTH_STATUS_PENDING.to_string());
        self.abortable_operation_in_progress = true;
        self.date_updated = now();
        let completion = PendingStatus::completion_to_ready(
            request_id,
            "updateEnvironment completed successfully.",
        )
        .due_in(deployment.batches.duration());
        // A deployment that FAILS on the instances lands nothing: the process
        // they are running is not replaced, and the environment is available
        // again reporting the degraded health a failed deployment leaves it in
        // ([`PendingStatus::degraded`]).
        self.pending_status = Some(if deployment.fails() {
            completion.degraded()
        } else if deployment.version_label.is_some() {
            // A deployment landing a RELEASE reaches the instances only once
            // that release is RUNNING on them: starting it is the first batch's
            // own work, and the batches left are owed from there
            // ([`PendingStatus::waits_for_the_application`]).
            completion
                .deploying_the_application()
                .waiting_for_the_application(APPLICATION_START_GRACE)
        } else {
            // A deployment carrying no release of its own redeploys the one the
            // instances are already running, so there is no release to wait for
            // coming up: it takes its batches and nothing more.
            completion.deploying_the_application()
        });
        self.in_flight_deployment = Some(deployment);
    }

    /// Bring the Amazon Web Services resources this environment runs on in line
    /// with the configuration it now carries, KEEPING the identity of every
    /// resource the new configuration still calls for. See
    /// [`EnvironmentResources::reconfigure`]. An environment with no inventory —
    /// one the clock has terminated — has nothing to reconfigure.
    pub fn reconfigure_resources(&mut self) {
        // The inventory is taken out of the record so the reconfiguration can
        // read the rest of it; it goes straight back.
        if let Some(mut resources) = self.resources.take() {
            resources.reconfigure(
                &self.environment_id,
                self.tier.as_ref(),
                &self.option_settings,
            );
            self.resources = Some(resources);
        }
    }

    /// Deploy the configuration a `pending` draft holds, if this environment
    /// carries one: the deployment the update started has reached the
    /// environment, so that configuration is now the one it runs and is no
    /// longer a draft.
    ///
    /// A `failed` draft is left alone — its deployment was cancelled, and it
    /// "remains in existence until it is deleted" by
    /// `DeleteEnvironmentConfiguration`.
    pub(super) fn deploy_pending_draft(&mut self) {
        if self
            .draft_configuration
            .as_ref()
            .is_none_or(|draft| !draft.is_pending())
        {
            return;
        }
        let draft = self.draft_configuration.take().expect("checked above");
        self.option_settings = draft.option_settings;
        // The resources the environment runs on follow the configuration that
        // is now deployed; see [`Self::reconfigure_resources`].
        self.reconfigure_resources();
    }

    /// Whether the pending change this environment carries is a deployment whose
    /// release is still STARTING on the instances at `at` — and move both that
    /// change and the deployment's own batch schedule on where it is.
    ///
    /// A deployment reaches the instances when the release it carries is running
    /// there: until then nothing of it has reached them, so no batch of it has
    /// completed and its return to `Ready` is owed a further
    /// [`DeploymentBatches::duration`] from the moment it does. What this is FOR:
    /// a client that reads `Ready` again is answered by an application that is
    /// RUNNING, and the batched rollout it could sample is the rollout of a
    /// release that had started — rather than a window spent waiting for the
    /// first instance to come up.
    ///
    /// The wait ends at [`PendingStatus::waits_until`] whatever happened to the
    /// start, so a release that never comes up leaves the environment `Ready`
    /// instead of holding it for ever.
    pub(super) fn waits_for_the_application_at(&mut self, at: Instant, scope: &str) -> bool {
        let waits = self
            .pending_status
            .as_ref()
            .is_some_and(|pending| pending.waits_for_the_application && at < pending.waits_until);
        // The process the deployment is putting on the instances: the one the
        // environment runs once that deployment has landed.
        let outstanding = waits && {
            let starting = ProcessIdentity::of_generation(
                self,
                scope,
                self.app_process_generation.saturating_add(1),
            );
            application_process::process_start_outstanding(&starting)
        };
        if !outstanding {
            // The deployment has reached the instances — the release it carries
            // is running on the first batch of them, or there was nothing to
            // wait for at all — so its batch schedule is counted from here.
            if let Some(deployment) = self.in_flight_deployment.as_mut() {
                if deployment.reached_at.is_none() {
                    deployment.reached_at = Some(at);
                }
            }
            return false;
        }
        let owed = self
            .in_flight_deployment
            .as_ref()
            .map_or(STATUS_TRANSITION_SPAN, |deployment| {
                deployment.batches.remaining_duration()
            });
        if let Some(pending) = self.pending_status.as_mut() {
            pending.due_at = at + owed;
            pending.due_date = due_date_in(owed);
        }
        true
    }

    /// Apply the pending status change if the clock has already made it due, and
    /// answer the completion that change records (`None` when nothing was due).
    ///
    /// This is the one write a reporting operation performs: the change was owed
    /// at `due_at` whether or not anybody called, so materialising it on read
    /// cannot show a caller a state the clock had not already reached. The event
    /// is owed by the same instant, for the same reason, and is dated by it —
    /// never by the moment some later call noticed.
    ///
    /// A deployment that is still STARTING the release it carries on the
    /// instances has not reached them yet, so neither its completion nor its
    /// batches have begun: both move on while that start is outstanding
    /// ([`PendingStatus::waits_for_the_application`]). `scope` is the store's own
    /// process scope, which the process the deployment is starting is keyed by.
    pub(super) fn materialize_due(&mut self, at: Instant, scope: &str) -> Option<CompletedTransition> {
        // BEFORE the due instant is read, since a deployment still starting its
        // release has not reached the instances at all: the span its batches
        // take is owed from the moment it does.
        if self.waits_for_the_application_at(at, scope) {
            return None;
        }
        let pending = self.pending_status.as_ref()?;
        if pending.due_at > at {
            return None;
        }
        let pending = self.pending_status.take().expect("checked above");
        self.status = pending.status;
        self.health = pending.health;
        self.health_status = pending.health_status;
        self.abortable_operation_in_progress = pending.abortable_operation_in_progress;
        self.date_updated = pending.due_date;
        if pending.deploys_the_application {
            // The deployment has reached the instances, so each of them starts
            // the application again: the process they were running is replaced,
            // which is what a client sees in whatever the application mints at
            // start-up. A cancelled deployment lands nothing and so says
            // nothing here.
            self.restart_the_application_process();
        }
        if self.status == STATUS_READY {
            // The environment is available again, so the deployment that was in
            // flight has landed: a configuration waiting to be deployed is the
            // configuration it now runs. A deployment that was CANCELLED left
            // its draft `failed` rather than `pending`, so the abort's own
            // return to `Ready` deploys nothing.
            self.deploy_pending_draft();
        }
        if self.status == STATUS_TERMINATED {
            self.date_terminated = Some(pending.due_date);
            // The termination the clock has now completed deleted the
            // environment's Amazon Web Services resources with it, so there are
            // none left to report.
            self.resources = None;
        }
        // The deployment this change was carrying out is no longer in flight.
        // What its LANDING records is the deployment's own event
        // ([`version_deployment`]), ahead of the completion event of the call
        // that asked for it: the version that reached the instances, or the
        // FAILURE of a deployment that reached them with nothing the platform
        // could deploy.
        let deployment = self.in_flight_deployment.take();
        let failed = deployment
            .as_ref()
            .is_some_and(InFlightDeployment::fails);
        if failed {
            // Nothing of the deployment landed, so the instances go on running
            // the release they were running — which is the release the
            // environment reports again.
            self.version_label = deployment
                .as_ref()
                .and_then(|deployment| deployment.previous_version_label.clone());
        }
        let landed = deployment
            .filter(|_| pending.deploys_the_application || failed)
            .and_then(|deployment| deployment.landing_event());
        Some(CompletedTransition {
            request_id: pending.request_id,
            message: pending.completion_message,
            severity: pending.completion_severity,
            at: pending.due_date,
            subject: self.event_subject(),
            landed,
        })
    }
}
