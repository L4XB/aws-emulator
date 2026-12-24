// SPDX-License-Identifier: CC0-1.0

//! The SCALING half of the service scheduler: the passes that bring a service, and one
//! task set of a service, to the task count it is asked for.
//!
//! Split out of the store's own module so each file groups one concern; the behaviour is
//! the scheduler's and unchanged.

use super::*;

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Place or stop tasks so the service holds exactly the `desiredCount` tasks it
    /// wants, from `definition`.
    ///
    /// This is the ECS service scheduler's job — the `CreateService` doc: "Runs and
    /// maintains your desired number of tasks from a specified task definition" — and it
    /// runs both on the call that CHANGES what the service wants and on the clock pass that
    /// keeps the count the caller asked for
    /// ([`Self::maintain_service_task_counts`]): maintaining it is continuous work, so a
    /// task that stopped is replaced without a further call. A task of a superseded
    /// deployment is no longer wanted, so a new deployment replaces the task set it
    /// inherited.
    ///
    /// A placement the cluster cannot satisfy places NOTHING: the desired count is what the
    /// caller asked for and does not move because the scheduler could not meet it, and WHY
    /// the placement was not made is written onto the service's event stream by the
    /// scheduler's own pass ([`Self::report_placement_shortfalls`]) rather than by the call
    /// that gave it the work.
    ///
    /// A service that holds tasks of a SUPERSEDED deployment is mid-rollout, and the two
    /// percentages of its deployment configuration bound what one pass may do to it
    /// ([`super::rolling_update`]): the replacements the new deployment wants are started
    /// up to the ceiling `maximumPercent` allows, and the tasks they replace are stopped
    /// only down to the floor `minimumHealthyPercent` holds — so a pass that cannot stop
    /// them yet leaves them running and the pass after the replacements come up does.
    ///
    /// `Err` means the placement would push this emulator past [`MAX_TASKS`]; nothing is
    /// changed in that case.
    pub fn scale_service(
        &mut self,
        key: &(String, String),
        definition: &TaskDefinitionRecord,
        region: &str,
        now: SystemTime,
    ) -> Result<(), TaskCapacityExceeded> {
        let Some(service) = self.services.get(key).cloned() else {
            return Ok(());
        };
        if !service.places_tasks() {
            return Ok(());
        }
        let placement = service_placement(&service);

        // Task ids are minted from a fixed-width monotonic counter and the ARN ends with
        // the id, so sorting the ARNs orders the task set oldest first.
        let mut wanted: Vec<String> = self
            .tasks
            .values()
            .filter(|task| {
                task.cluster_name == service.cluster_name
                    && task.service_name.as_deref() == Some(service.name.as_str())
                    && task.desired_status == STATUS_RUNNING
                    && task.is_active()
            })
            .map(|task| task.task_arn.clone())
            .collect();
        wanted.sort();

        // Reconcile host identity before counting replicas. A host leaving
        // the pool must lose its own task, even if another host just joined.
        // Defer all writes until after the global task limit check below.
        let mut displaced = Vec::new();
        if service.scheduling_strategy == SCHEDULING_DAEMON {
            let mut available = self.daemon_service_hosts(
                &service.cluster_name,
                Some(definition),
                &service.placement_constraints,
            );
            wanted.retain(|arn| {
                let keep = self.tasks.get(arn)
                    .and_then(|task| task.container_instance_arn.as_ref())
                    .is_some_and(|host| available.remove(host));
                if !keep {
                    displaced.push(arn.clone());
                }
                keep
            });
        }

        let (superseded, live): (Vec<String>, Vec<String>) = wanted.into_iter().partition(|arn| {
            self.tasks
                .get(arn)
                .and_then(|task| task.started_by.clone())
                .as_deref()
                != Some(service.deployment_id.as_str())
        });
        let desired = usize::try_from(service.desired_count).unwrap_or(0);
        // The tasks being replaced, split by whether they have reached `RUNNING`: the floor
        // is a limit on the tasks that "must remain in the RUNNING state", so stopping one
        // that is still coming up spends none of it.
        let (replaced_running, replaced_coming_up): (Vec<String>, Vec<String>) =
            superseded.into_iter().partition(|arn| {
                self.tasks
                    .get(arn)
                    .is_some_and(|task| task.last_status == STATUS_RUNNING)
            });
        // The tasks the FLOOR counts: the service's tasks that have reached `RUNNING` and that
        // the load balancer — where the service uses one — has returned a healthy status for,
        // whichever deployment placed them
        // ([`super::load_balancer_target_health`]). They are the service's tasks either way,
        // and a task those checks have not passed is not one the floor holds the scheduler to
        // keeping.
        let counted_running = live
            .iter()
            .chain(replaced_running.iter())
            .filter(|arn| {
                self.tasks
                    .get(*arn)
                    .is_some_and(|task| self.counts_towards_minimum_healthy(task))
            })
            .count();
        // What this pass may start and what it may stop, under the two percentages the
        // service's deployment configuration states ([`super::rolling_update`]): the
        // ceiling bounds the replacements, so they are started BEFORE the tasks they
        // replace are stopped, and the floor bounds those stops, so the tasks left running
        // never fall below the share the caller asked to keep.
        let room = rolling_update_room(
            &service.deployment_configuration,
            service.desired_count,
            TaskSetCounts {
                current: live.len(),
                wanted: live.len() + replaced_running.len() + replaced_coming_up.len(),
                running: counted_running,
            },
        );
        // A replacement the scheduler has just cleared capacity for is launched one step
        // after the stop that cleared it ([`Self::awaiting_cleared_capacity`]), so a
        // ceiling with no surge room takes the service below its desired count while that
        // capacity is filled rather than swapping one task for another in one instant.
        //
        // And a service whose launches keep being LOST before the task ever runs is one the
        // scheduler is deliberately slowing down ([`super::service_launch_throttle`]): until
        // the span those losses earned has passed, this pass places nothing for that service,
        // while everything else the pass does for it — retiring the tasks a rollout replaces,
        // scaling it in — is unchanged.
        let placements = if self.awaiting_cleared_capacity(&service, now)
            || self.launch_attempts_throttled(&service, now)
        {
            0
        } else {
            room.placements
        };
        // The policy every placement of this pass is made under, built ONCE: the constraints
        // that narrow which container instances are candidates — the service's own and the
        // ones the revision it runs carries, since a constraint list is a conjunction
        // ([`super::revision_placement_constraints`]) — and the strategy that orders the
        // candidates left ([`super::PlacementPolicy`], whose `memberOf` expressions are
        // prepared when it is built, so a pass placing several tasks reads that text once).
        let group = format!("service:{}", service.name);
        let constraints = service_placement_constraints(&service, definition);
        let policy =
            PlacementPolicy::of(&constraints, &service.placement_strategy).for_group(&group);
        // What the service's own placement constraints leave room for: a service whose
        // constraints ask for distinct instances places at most one task of its group per
        // container instance, so a pass places as many as there are free hosts and the
        // scheduler comes back for the rest when more capacity registers
        // ([`Self::constrained_placement_room`]).
        let placements = self.constrained_placement_room(
            &service.cluster_name,
            &group,
            placement.launch_type.as_deref(),
            &policy,
            &PlacementNeeds::of_revision(definition),
            placements,
        );
        // Nothing is changed when the placement would not fit: the cap is checked before
        // the first task is touched.
        if self.tasks.len() + placements > MAX_TASKS {
            return Err(TaskCapacityExceeded);
        }
        if !displaced.is_empty() {
            let reason = format!(
                "Service {} task running on instance that does not satisfy Daemon service placement constraints",
                service.name
            );
            for arn in displaced {
                self.stop_service_task(&arn, now, &reason);
            }
        }
        // "The scheduler may start four new tasks before stopping the four older tasks
        // (provided that the cluster resources required to do this are available)": the
        // replacements come first, and a cluster with nowhere to put them places nothing.
        // WHY it placed nothing is the scheduler's own account of a pass it has made, so it
        // is written by that pass and not by the call that gave it the work
        // ([`Self::report_placement_shortfalls`]).
        if placements > 0 && self.placement_capacity_reason(&service, &placement).is_none() {
            // The strategy a service places through is a DISTRIBUTION over its providers
            // rather than one of them, so each task is routed through the provider the next
            // placement is owed to, counted from the tasks the service already holds
            // ([`next_strategy_placement`]).
            let strategy = service.capacity_provider_strategy.clone();
            let mut distribution = strategy_distribution(
                &strategy,
                live.iter()
                    .filter_map(|arn| self.tasks.get(arn))
                    .filter_map(|task| task.capacity_provider_name.as_deref()),
            );
            for _ in 0..placements {
                let mut routed = placement.clone();
                if let Some(index) = next_strategy_placement(&strategy, &distribution) {
                    distribution[index] += 1;
                    routed.capacity_provider_name =
                        Some(strategy[index].capacity_provider.clone());
                }
                self.place_service_task(&service, definition, &routed, &policy, region, now);
            }
        }
        // A task whose replacement has come up is retired one step after the pass that
        // first found room for it ([`retirement_step`]), so the two overlap for that span
        // and a client polling the service observes the surge the ceiling allows.
        let retirement = retirement_step(room, service.retirement_due_at, now);
        if let Some(stored) = self.services.get_mut(key) {
            stored.retirement_due_at = retirement.due;
        }
        // A task of a superseded deployment is one the service no longer wants, so the
        // rollout replaces it — unless its caller has taken it out of the scheduler's reach
        // ([`Self::retire_unprotected_service_tasks`]), or the floor still needs it running.
        // The stop is the SCHEDULER's, so it carries the scheduler's one sentence, built from
        // the deployment that started each retired task rather than from the one replacing it
        // ([`super::service_scheduler_task_reports`]).
        //
        // A rollout that SHIFTS traffic retires none of them before its clean-up stage: the
        // revision being replaced is what production is served out of while the new one is
        // verified and baked ([`Self::holds_unshifted_task_set`]).
        if self.holds_unshifted_task_set(&service) {
            if live.len() > desired {
                // Scaling the service in still applies to the task set the rollout placed.
                self.retire_unprotected_service_tasks(
                    live.iter().rev().map(String::as_str),
                    live.len() - desired,
                    &service.deployment_id,
                    now,
                );
            }
            return Ok(());
        }
        self.retire_unprotected_service_tasks(
            replaced_coming_up.iter().rev().map(String::as_str),
            replaced_coming_up.len(),
            &service.deployment_id,
            now,
        );
        if retirement.retire {
            self.retire_unprotected_service_tasks(
                replaced_running.iter().rev().map(String::as_str),
                room.running_stops,
                &service.deployment_id,
                now,
            );
        }
        if live.len() > desired {
            // Scaling in stops the newest tasks of the deployment first: nothing here
            // runs on a container instance or in an Availability Zone, so there is no
            // placement balance to break the tie, and newest-first is deterministic. The
            // same scheduler stop, so the same sentence.
            self.retire_unprotected_service_tasks(
                live.iter().rev().map(String::as_str),
                live.len() - desired,
                &service.deployment_id,
                now,
            );
        }
        Ok(())
    }

    /// Place or stop tasks so `task_set` holds exactly the `computedDesiredCount` tasks
    /// it wants, from `definition`.
    ///
    /// The same scheduler work [`Self::scale_service`] does, for the task set of a
    /// service whose deployment controller is not the ECS one: the `Service$taskSets` doc
    /// describes those as "a set of Amazon ECS tasks in either an CodeDeploy or an
    /// `EXTERNAL` deployment", and how many tasks the set wants is the
    /// `TaskSet$computedDesiredCount` the service's desired count and this scale come to.
    /// It runs on the call that CHANGES what the task set wants, never on a read.
    pub fn scale_task_set(
        &mut self,
        key: &(String, String, String),
        definition: &TaskDefinitionRecord,
        region: &str,
        now: SystemTime,
    ) -> Result<(), TaskCapacityExceeded> {
        let Some(task_set) = self.task_sets.get(key).cloned() else {
            return Ok(());
        };
        let Some(service) = self
            .services
            .get(&(task_set.cluster_name.clone(), task_set.service_name.clone()))
            .cloned()
        else {
            return Ok(());
        };
        let placement = task_set_placement(&task_set);
        let desired = usize::try_from(self.computed_desired_count(&task_set)).unwrap_or(0);

        let mut live: Vec<String> = self
            .tasks
            .values()
            .filter(|task| {
                task.cluster_name == task_set.cluster_name
                    && task.started_by.as_deref() == Some(task_set.id.as_str())
                    && task.desired_status == STATUS_RUNNING
                    && task.is_active()
            })
            .map(|task| task.task_arn.clone())
            .collect();
        live.sort();

        let to_place = desired.saturating_sub(live.len());
        // The same policy the service's own scheduler places under, built ONCE for this pass
        // ([`service_placement_constraints`], [`super::PlacementPolicy`]).
        let group = format!("service:{}", service.name);
        let constraints = service_placement_constraints(&service, definition);
        let policy =
            PlacementPolicy::of(&constraints, &service.placement_strategy).for_group(&group);
        // The same room the service's own scheduler is held to: a task set of a service
        // whose constraints ask for distinct instances places at most one task of the group
        // per container instance ([`Self::constrained_placement_room`]).
        let to_place = self.constrained_placement_room(
            &task_set.cluster_name,
            &group,
            placement.launch_type.as_deref(),
            &policy,
            &PlacementNeeds::of_revision(definition),
            to_place,
        );
        if self.tasks.len() + to_place > MAX_TASKS {
            return Err(TaskCapacityExceeded);
        }
        if live.len() > desired {
            // The same selection rule the service's own scale-in follows: a task its caller
            // has protected is passed over ([`Self::stop_unprotected_service_tasks`]).
            self.stop_unprotected_service_tasks(
                live.iter().rev().map(String::as_str),
                live.len() - desired,
                now,
                &format!("Scaling activity initiated by task set {}", task_set.id),
            );
            return Ok(());
        }
        if to_place > 0 {
            if let Some(shortfall) = self.placement_capacity_reason(&service, &placement) {
                let service_key = (task_set.cluster_name.clone(), task_set.service_name.clone());
                self.record_placement_failure(&service_key, shortfall.reason, now);
                return Ok(());
            }
        }
        // The same distribution the service's own scheduler places under: a task set's
        // strategy is a distribution over its providers, so each placement is routed through
        // the provider the next one is owed to ([`next_strategy_placement`]).
        let strategy = task_set.capacity_provider_strategy.clone();
        let mut distribution = strategy_distribution(
            &strategy,
            live.iter()
                .filter_map(|arn| self.tasks.get(arn))
                .filter_map(|task| task.capacity_provider_name.as_deref()),
        );
        for _ in 0..to_place {
            let mut routed = placement.clone();
            if let Some(index) = next_strategy_placement(&strategy, &distribution) {
                distribution[index] += 1;
                routed.capacity_provider_name = Some(strategy[index].capacity_provider.clone());
            }
            self.place_service_task(&service, definition, &routed, &policy, region, now);
        }
        Ok(())
    }
}
