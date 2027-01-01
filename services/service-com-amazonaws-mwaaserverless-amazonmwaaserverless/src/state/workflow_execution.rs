// SPDX-License-Identifier: CC0-1.0

//! The DAG a workflow run EXECUTES: the tasks the run's version declared, the order the
//! dependencies between them put those tasks in, and what the run therefore finishes as.
//!
//! `StartWorkflowRun` "creates a workflow run that executes the tasks defined in your
//! workflow definition", and a definition "defines the workflow structure using supported
//! Amazon Web Services operators and tasks" with "task dependencies" in it
//! (`smithy_query(query="doc", shape="CreateWorkflowRequest",
//! member="DefinitionS3Location")`). So a run is not a status that moves on its own: it is
//! the execution of the task graph its version froze, and the status it finishes in is the
//! one that execution produced.
//!
//! The plan is built ONCE, when the run is recorded, out of the definition that version
//! snapshotted — a version is immutable, so what it holds IS what the run executes, and a
//! plan built once is what makes two reads of the same run answer identically. Nothing is
//! slept on: the plan says what happens, at which dependency LEVEL and for how long, and
//! [`crate::state::WorkflowRun::settle`] materialises each level as the clock makes it
//! due.
//!
//! What a task's declared command READS is not frozen with it: the environment the run
//! executes with is resolved per run ([`super::airflow_variables`]), so a task's command
//! carries the values its Apache Airflow variables have for THIS run and the environment
//! the version configured.
//!
//! ## What the plan decides
//!
//! * A graph that can be ordered runs: every task declared in it gets one task instance,
//!   the tasks that wait for nothing run first, and a task runs once the tasks it
//!   declared as dependencies have finished. The run finishes in the modelled `SUCCESS`
//!   status with no `ErrorMessage`, which is the outcome `WorkflowRunDetail$ErrorMessage`
//!   documents ("This value is null if the run completed successfully") — unless one of
//!   its tasks declares work that cannot succeed, see below.
//! * WHETHER each task succeeds: a task's declaration states the work it performs, and a
//!   declared program the session performs to a non-zero status is work that did not
//!   succeed ([`super::declared_runtime`]) — including one whose call to another service that
//!   session really MADE and that service refused ([`super::run_object_cli`]). Such a task's
//!   instance ends `FAILED`, the
//!   tasks waiting on it never run (`UPSTREAM_FAILED`), and the run reaches the modelled
//!   `FAILED` status with an `ErrorMessage` naming the task it failed on
//!   ([`PlannedTask::failure`]). A declaration whose program this session does not perform
//!   states no outcome, so the task it declares is not failed on that ground: the
//!   operator's own work against the resources it names is the worker's, not this
//!   emulator's.
//! * WHETHER each task can RUN AT ALL: an operator named by an import path the execution
//!   environment cannot import ([`super::declared_operators`]) is one no worker can load, and a
//!   connection the definition overrode with one carrying no credential
//!   ([`super::declared_connections`]) is one no operator can authenticate with, so a task
//!   declaring either never runs and fails its run the same way.
//! * WHAT each task's execution writes: a task's declared command line is a program, and
//!   the lines that program wrote are the output the instance executing it delivers to its
//!   own log stream ([`PlannedTask::output`], [`super::run_logs`]) — the task-level output
//!   the configured log group holds.
//! * How LONG each task occupies, and so how long the run is executing: the span a task
//!   runs for is the one its own declaration states ([`super::declared_runtime`]), and the
//!   default span for a task that declares none ([`super::TASK_LEVEL_RUNS_FOR`]). The
//!   tasks at one level run together, so a level occupies the longest of them
//!   ([`ExecutionPlan::level_runs_for`]) and the run occupies the levels one after
//!   another — which is the window its `StartedOn`, `CompletedOn` and `Duration` report.
//! * Which of the values the definition DECLARES each instance reports: a value read out
//!   of the caller's definition is reported only when it is one the modelled member that
//!   carries it can hold, so an operator name outside that member is not reported at all
//!   and an undeclarable task identifier makes the graph unbuildable, because an instance
//!   names the task it executes.
//! * A graph that CANNOT be ordered is a workflow definition no run of it can execute: a
//!   task that depends on a task the definition does not declare, a dependency cycle, two
//!   tasks declaring one identifier, a task identifier outside what the modelled `TaskId`
//!   can carry, or more tasks than
//!   [`workflow_definition::MAX_DECLARED_TASKS`]. Such a run reaches the modelled `FAILED`
//!   status with an `ErrorMessage` naming the condition and the task it was found on, and
//!   holds no task instance: nothing of it ran.
//!
//! What a task's declared command line asks of ANOTHER SERVICE is really performed: the object
//! commands of the AWS CLI reach the account's own object store as the workflow's execution
//! role ([`super::run_object_cli`]), so the object a task writes is the object a later read of
//! that bucket answers with, and a call that service refuses is a task that failed. What an
//! operator does BEYOND those commands is the operator's own work against another service,
//! performed by the worker the real service runs it on; this emulator serves the orchestration
//! — admitting the run, building the graph, ordering it and recording an instance per task
//! through the modelled statuses — and carries out nothing else of it. Nothing here invents an
//! outcome for a task either: an instance reports the outcome of the orchestration it took part
//! in, the outcome of the calls its program really made, and the outcome the task's own
//! declaration states.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::airflow_variables::RunEnvironment;
use super::declared_connections::RunConnections;
use super::run_object_cli::RunObjectAccess;
use super::workflow_definition::{self, TaskDeclaration, MAX_DECLARED_TASKS};
use super::{declared_operators, declared_runtime, ConstrainedValue, M_OPERATOR_NAME, M_TASK_INSTANCE_ID};

/// The most characters a run's `ErrorMessage` carries: the modelled length of the
/// `GenericString` it targets (`smithy_query(query="shape", shape="WorkflowRunDetail")`
/// declares `ErrorMessage` 1..255).
const MAX_ERROR_MESSAGE_CHARS: usize = 255;

/// ONE task of a run's plan: the task the definition declared, and the dependency LEVEL
/// the run's instance of it runs at.
///
/// The plan names the DECLARED task only. The identifier the run's instance of it is
/// stored and reported under is not in the definition at all: it is minted per (run, task,
/// attempt) by the run that records the instance
/// ([`super::mint_task_instance_id`]), so a plan built from one definition serves every
/// run of it without two runs sharing an instance identifier.
#[derive(Debug, Clone)]
pub struct PlannedTask {
    /// `TaskId`: the task in the workflow definition this instance executes.
    pub task_id: String,
    /// `OperatorName`: the operator the definition declared for the task, by the NAME that
    /// declaration names it with (see [`reported_operator_name`]), when it declared one
    /// this service can report.
    pub operator_name: Option<String>,
    /// How many dependency levels deep this task sits: 0 for a task that waits for
    /// nothing, and otherwise one past the deepest task it waits for. Tasks at one level
    /// run together, because nothing between them has to wait.
    pub level: usize,
    /// How long this task's instance is `RUNNING` for: the wait its own declaration
    /// states ([`super::declared_runtime::declared_program`]), and the run's default span
    /// ([`super::TASK_LEVEL_RUNS_FOR`]) for a task whose declaration states none.
    pub runs_for: Duration,
    /// Why an execution of this task cannot succeed, when its own declaration says so:
    /// the reason the run reports for failing on it ([`clipped`] to what the modelled
    /// `ErrorMessage` can carry). `None` for a task whose declaration states no failing
    /// outcome, which is every task whose declared work this emulator does not perform.
    pub failure: Option<String>,
    /// What an execution of this task WRITES: the lines its declared program wrote when the
    /// session performed it ([`super::declared_runtime::declared_program`]), in the order
    /// it wrote them. They are the output the instance executing this task delivers to its
    /// own log stream ([`super::run_logs`]). Empty for a task that declares no command, for
    /// a program that wrote nothing, and for one this session did not perform.
    pub output: Vec<String>,
}

/// What every plan ONE REQUEST builds may spend together, performing the work the tasks of
/// those plans declare.
///
/// THE NUMBERS ARE THE EMULATOR'S, not a published service limit. Performing a task's declared
/// work is work a caller's own definition asks for — a session performing a program, statements
/// run on the SQL engine, the object calls either of them makes — and ONE request can ask for
/// several plans at once: a caller's `StartWorkflowRun` plans one run, while the firings a
/// workflow's trigger owes plan one run each ([`super::MAX_CATCHUP_FIRINGS_PER_CALL`]), each
/// plan holding up to [`workflow_definition::MAX_DECLARED_TASKS`] tasks. So the bound is on the
/// PRODUCT rather than on one task: this budget is created once per request, shared by every
/// plan that request builds, and spent as each statement runs and as each task is taken up.
/// Once it is spent, the work of the remaining tasks is NOT performed, which states no outcome
/// for them — the same answer this service gives for work it does not perform — rather than
/// failing them on a ground that is this process's and not the definition's.
#[derive(Debug)]
pub struct WorkBudget {
    /// The instant past which no further declared work is performed.
    until: Instant,
    /// How many declared statements are left to run.
    statements: AtomicUsize,
}

/// How long the declared work of ONE REQUEST's plans may take in all.
///
/// Set well past the work a definition's tasks realistically declare, and short enough that a
/// request cannot be held on another caller's definition.
pub const WORK_BUDGET: Duration = Duration::from_secs(2);

/// How many declared statements ONE REQUEST's plans may run in all.
pub const MAX_PERFORMED_STATEMENTS: usize = 256;

impl Default for WorkBudget {
    fn default() -> Self {
        Self::for_one_request()
    }
}

impl WorkBudget {
    /// The budget ONE request's plan builds share ([`WORK_BUDGET`],
    /// [`MAX_PERFORMED_STATEMENTS`]).
    #[must_use]
    pub fn for_one_request() -> Self {
        Self {
            until: Instant::now() + WORK_BUDGET,
            statements: AtomicUsize::new(MAX_PERFORMED_STATEMENTS),
        }
    }

    /// The budget a plan built for the ORCHESTRATION ALONE carries: no declared statement is
    /// run at all.
    ///
    /// What it is for: a run a workflow's own TRIGGER fires is recorded from inside this
    /// service's store, under its guard and on the thread of whichever request materialised
    /// the firing ([`super::ComAmazonawsMwaaserverlessAmazonmwaaserverlessState::fire_due_scheduled_runs`]).
    /// Running a caller's statements there would hold every other caller of this service out
    /// and block the thread serving an unrelated request, so such a plan is built with this
    /// budget and with no object store to reach: the run is admitted, its graph is ordered, its
    /// instances are recorded and its output is exported exactly as before, and the work its
    /// tasks declare against another service is performed by the path that has a thread of its
    /// own for it ([`crate::ops::start_workflow_run`]).
    #[must_use]
    pub fn orchestration_only() -> Self {
        Self {
            until: Instant::now() + WORK_BUDGET,
            statements: AtomicUsize::new(0),
        }
    }

    /// Whether this request may still perform declared work at all.
    #[must_use]
    pub fn has_time(&self) -> bool {
        Instant::now() < self.until
    }

    /// Charge ONE statement to the budget, and answer whether it may be run: `false` once the
    /// request has spent either half of the budget.
    pub fn spend_statement(&self) -> bool {
        if !self.has_time() {
            return false;
        }
        self.statements
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                left.checked_sub(1)
            })
            .is_ok()
    }
}

/// What a run executes: the plan built from its version's definition.
#[derive(Debug, Clone, Default)]
pub struct ExecutionPlan {
    /// One entry per task the definition declares, in declaration order.
    pub tasks: Vec<PlannedTask>,
    /// Why no execution of this plan can succeed, when none can — the definition's graph
    /// could not be built, or the run cannot carry the identity its version requires: the
    /// `ErrorMessage` the run reports when it fails. `None` for a plan that runs.
    pub build_error: Option<String>,
}

impl ExecutionPlan {
    /// The plan for a run of `definition` executing with `environment`.
    ///
    /// A version that snapshotted no definition content, and a definition that declares
    /// no task, both plan NO task: there is nothing to run and so nothing that can fail,
    /// which is a run that completes successfully.
    ///
    /// `environment` is what THIS run executes with ([`super::airflow_variables`]): the
    /// variables its version froze, and the Apache Airflow variables resolved for this run
    /// through the secrets backend that version configures. Each task's declared command is
    /// the program its execution performs, so the variables its template looks up are
    /// rendered into it before the program is read and the frozen variables are the
    /// environment that program is given.
    ///
    /// `access` is what the tasks' own programs REACH when they call another service, and who
    /// those calls are made by ([`super::run_object_cli`]): the account's own object store and
    /// the execution role the version froze. A plan built with `None` is one whose tasks reach
    /// nothing, so a command line that addresses another service is a command nothing ran.
    ///
    /// `budget` is what every plan THIS REQUEST builds may spend together ([`WorkBudget`]).
    pub fn of(
        definition: Option<&str>,
        environment: &RunEnvironment,
        access: Option<&RunObjectAccess>,
        budget: &WorkBudget,
    ) -> Self {
        let Some(definition) = definition else {
            return Self::default();
        };
        let declared = workflow_definition::declared_tasks(definition);
        if declared.past_ceiling {
            return Self::unexecutable(format!(
                "This workflow definition declares more than the {MAX_DECLARED_TASKS} tasks \
                 this emulator runs in one workflow run."
            ));
        }
        // The connections THIS run executes with: the ones the execution environment provides,
        // over the overrides its definition and its environment declare
        // ([`super::declared_connections`]) — what decides whether a task's own calls carry a
        // credential at all.
        let connections = RunConnections::of(Some(definition), environment.variables());
        match plan_tasks(&declared.tasks, environment, &connections, access, budget) {
            Ok(tasks) => Self {
                tasks,
                build_error: None,
            },
            Err(reason) => Self::unexecutable(reason),
        }
    }

    /// How many dependency levels the plan has: 0 for a plan with no task.
    pub fn levels(&self) -> usize {
        self.tasks
            .iter()
            .map(|task| task.level + 1)
            .max()
            .unwrap_or(0)
    }

    /// The tasks that run at `level`.
    pub fn tasks_at(&self, level: usize) -> impl Iterator<Item = &PlannedTask> {
        self.tasks.iter().filter(move |task| task.level == level)
    }

    /// How long `level` occupies: the longest span any task at it runs for, because the
    /// tasks at one level run together and the level is done when the last of them is.
    ///
    /// A level the plan holds no task at — which is every level of a plan with no task at
    /// all — occupies the default span, so a run with nothing to execute still passes
    /// through `RUNNING` ([`super::TASK_LEVEL_RUNS_FOR`]).
    pub fn level_runs_for(&self, level: usize) -> Duration {
        self.tasks_at(level)
            .map(|task| task.runs_for)
            .max()
            .unwrap_or(super::TASK_LEVEL_RUNS_FOR)
    }

    /// A plan NOTHING runs, and `reason` is what the run reports as the reason it failed:
    /// what [`Self::of`] answers for a definition whose graph could not be built, and what
    /// a firing whose version requires an identity context its run cannot carry produces
    /// (`super::origin_identity`).
    pub(super) fn unexecutable(reason: String) -> Self {
        Self {
            tasks: Vec::new(),
            build_error: Some(clipped(reason)),
        }
    }
}

/// Order the declared tasks: resolve the dependencies each one declares and give every
/// task the level it runs at, or report why this graph cannot be ordered.
///
/// A declaration this reader found no identifier in is not a task it can run — a task
/// instance is reported BY its identifier — so it takes no part in the graph, the same way
/// the schedule walk ignores a declaration it cannot name.
fn plan_tasks(
    declared: &[TaskDeclaration],
    environment: &RunEnvironment,
    connections: &RunConnections,
    access: Option<&RunObjectAccess>,
    budget: &WorkBudget,
) -> Result<Vec<PlannedTask>, String> {
    let named: Vec<(&str, &TaskDeclaration)> = declared
        .iter()
        .filter_map(|task| Some((task.task_id.as_deref()?, task)))
        .collect();

    let mut position: HashMap<&str, usize> = HashMap::with_capacity(named.len());
    for (index, (task_id, _)) in named.iter().enumerate() {
        if !reportable_task_id(task_id) {
            return Err(format!(
                "Task id {task_id:?} has to be made of at most 255 alphanumeric characters, \
                 dashes, dots and underscores, starting with an alphanumeric one."
            ));
        }
        if position.insert(*task_id, index).is_some() {
            return Err(format!(
                "Task id {task_id:?} has already been added to this workflow definition."
            ));
        }
    }

    // The dependencies, as positions in `named`. A dependency naming no declared task is
    // one no run can wait for, so the graph cannot be ordered.
    let mut upstream: Vec<Vec<usize>> = Vec::with_capacity(named.len());
    for (task_id, task) in &named {
        let mut edges = Vec::with_capacity(task.dependencies.len());
        for dependency in &task.dependencies {
            let Some(at) = position.get(dependency.as_str()) else {
                return Err(format!(
                    "Task {dependency:?}, declared as a dependency of task {task_id:?}, is not \
                     defined in this workflow definition."
                ));
            };
            edges.push(*at);
        }
        upstream.push(edges);
    }

    // Level by level: a task whose dependencies all have a level sits one past the
    // deepest of them, and a task that waits for nothing sits at level 0. The walk stops
    // when a pass places nothing, which is exactly when what is left depends on itself.
    let mut levels: Vec<Option<usize>> = vec![None; named.len()];
    loop {
        let mut placed = false;
        for index in 0..named.len() {
            if levels[index].is_some() {
                continue;
            }
            let mut level = 0;
            let mut ready = true;
            for at in &upstream[index] {
                match levels[*at] {
                    Some(above) => level = level.max(above + 1),
                    None => {
                        ready = false;
                        break;
                    }
                }
            }
            if ready {
                levels[index] = Some(level);
                placed = true;
            }
        }
        if !placed {
            break;
        }
    }

    if let Some(index) = levels.iter().position(Option::is_none) {
        let (task_id, _) = named[index];
        return Err(format!(
            "Cycle detected in this workflow definition. Faulty task: {task_id:?}."
        ));
    }

    // WHETHER THE DEFINITION CAN BE IMPORTED AT ALL: a worker loads the whole definition before
    // it runs any task of it, so an operator class no installed package provides
    // ([`super::declared_operators`]) is not one task's problem but the definition's — NO task
    // of it runs, and every one of them fails. The first such task in the plan's order is the
    // one the reason names, so two reads answer alike.
    let unimportable: Option<(&str, &str)> = named.iter().find_map(|(task_id, task)| {
        let operator = task.operator_name.as_deref()?;
        (!declared_operators::can_import(operator)).then_some((*task_id, operator))
    });

    Ok(named
        .iter()
        .zip(levels)
        .map(|((task_id, task), level)| {
            // Whether the connection this task NAMES carries a credential at all
            // ([`super::declared_connections`]): one the definition overrode with a connection
            // of another type carries none, so the work this task declares cannot be carried
            // out.
            let connected = task
                .connection_id
                .as_deref()
                .is_none_or(|connection_id| connections.carries_aws_credentials(connection_id));
            // What the work this task declares came to, once it was performed as this run
            // ([`performed_work`]) — nothing at all in a definition that cannot be imported,
            // none of whose tasks runs, and nothing once this request has spent the budget its
            // plans share ([`WorkBudget`]), which leaves the task's outcome unstated.
            let performed = if unimportable.is_none() && budget.has_time() {
                performed_work(task, task_id, environment, connections, access, budget)
            } else {
                TaskWork::default()
            };
            PlannedTask {
                task_id: (*task_id).to_string(),
                operator_name: task
                    .operator_name
                    .as_deref()
                    .and_then(reported_operator_name),
                level: if unimportable.is_some() {
                    // A definition nothing imported ran no task at all, so every instance of it
                    // fails at once rather than waiting for a task that never ran.
                    0
                } else {
                    level.unwrap_or_default()
                },
                runs_for: performed.runs_for.unwrap_or(super::TASK_LEVEL_RUNS_FOR),
                // WHY an execution of this task cannot succeed, in the order the conditions
                // arise: a definition the environment cannot import runs none of its tasks, a
                // task whose connection carries nothing never runs, and a task that ran reports
                // what its own work answered.
                failure: if let Some((declared_by, operator)) = unimportable {
                    Some(unimportable_operator_reason(declared_by, operator))
                } else if !connected {
                    Some(uncredentialled_connection_reason(
                        task_id,
                        task.connection_id.as_deref().unwrap_or_default(),
                    ))
                } else if performed.failed {
                    Some(task_failure_reason(task_id, performed.diagnostic.as_deref()))
                } else {
                    None
                },
                output: performed.output,
            }
        })
        .collect())
}

/// What performing ONE task's declared work came to: how long it states it took, whether it
/// completed, what refused it, and what it wrote.
#[derive(Debug, Clone, Default)]
struct TaskWork {
    /// How long the work states it took, and `None` for work that states no time at all.
    runs_for: Option<Duration>,
    /// Whether the work was performed and did not complete.
    failed: bool,
    /// What the work REPORTED it could not do, in the words of whatever refused it.
    diagnostic: Option<String>,
    /// The lines it wrote, which the instance executing the task delivers to its own log
    /// stream ([`super::run_logs`]).
    output: Vec<String>,
}

/// Perform the work `task` declares, as THIS run executes it.
///
/// A task declares its work in either of the two forms an Apache Airflow operator takes it in,
/// and a task declaring both performs both in that order:
///
/// * a COMMAND LINE, which is a program the session performs ([`super::declared_runtime`]) with
///   the programs the execution environment provides in it ([`super::run_object_cli`]);
/// * SQL, which is statements the analytics engine runs ([`super::declared_sql`]), one of which
///   may copy its result into Amazon S3.
///
/// Both are read as THIS run executes them: the values their templates look up carry the values
/// they have for this run, and the run it executes in is one of them
/// ([`super::airflow_variables::rendered_command`]).
///
/// WHO the calls either form makes are made by is the run's execution role, and WHETHER they
/// carry a credential at all is what the connection the task uses decides
/// ([`super::declared_connections::RunConnections::connection_of_task`]): a task whose
/// connection the definition overrode with one of another type makes its calls with none, and
/// the calls that need one then fail.
fn performed_work(
    task: &TaskDeclaration,
    task_id: &str,
    environment: &RunEnvironment,
    connections: &RunConnections,
    access: Option<&RunObjectAccess>,
    budget: &WorkBudget,
) -> TaskWork {
    let connection = RunConnections::connection_of_task(
        task.connection_id.as_deref(),
        task.operator_name.as_deref(),
    );
    let carries_credential = connections.carries_aws_credentials(&connection);
    let access = access.map(|access| {
        if carries_credential {
            access.clone()
        } else {
            access.without_credential()
        }
    });
    let mut performed = TaskWork::default();
    if let Some(command) = task.command.as_deref() {
        let declared = declared_runtime::declared_program(
            &super::airflow_variables::rendered_command(command, environment, task_id),
            &environment.task_variables(task_id),
            access
                .as_ref()
                .map(super::run_object_cli::object_programs),
        );
        performed.runs_for = declared.runs_for;
        performed.failed = declared.failed;
        performed.diagnostic = declared.diagnostic;
        performed.output = declared.output;
    }
    // A task that declares statements runs them too — unless its command line already failed,
    // after which nothing more of the task is performed.
    if let Some(sql) = task.sql.as_deref() {
        if !performed.failed {
            let ran = super::declared_sql::performed_statements(
                &super::airflow_variables::rendered_command(sql, environment, task_id),
                access.as_ref(),
                budget,
            );
            performed.failed = ran.failed;
            performed.diagnostic = ran.diagnostic;
            performed.output.extend(ran.output);
        }
    }
    performed
}

/// The `ErrorMessage` a run reports for failing on the task `task_id`: the task it failed
/// on, named, and what the task's own program REPORTED it could not do (`diagnostic`, the line
/// that program wrote on its standard error), because the reason a program answered failure is
/// the program's and not this service's to state. `None` for a program that reported nothing
/// there, which leaves the task named and nothing else.
///
/// Cut to what the modelled member can carry ([`clipped`]), so a long declared identifier
/// cannot push the reported reason past its declared length.
fn task_failure_reason(task_id: &str, diagnostic: Option<&str>) -> String {
    match diagnostic {
        Some(reported) => clipped(format!(
            "Task {task_id:?} of this workflow definition did not complete successfully: \
             {reported}"
        )),
        None => clipped(format!(
            "Task {task_id:?} of this workflow definition did not complete successfully."
        )),
    }
}

/// The `ErrorMessage` a run reports for failing on a task whose declared operator the execution
/// environment cannot import ([`declared_operators`]): the task, and the operator it declares.
fn unimportable_operator_reason(task_id: &str, operator: &str) -> String {
    clipped(format!(
        "Task {task_id:?} of this workflow definition declares the operator {operator:?}, which \
         this execution environment cannot import."
    ))
}

/// The `ErrorMessage` a run reports for failing on a task whose declared connection carries no
/// Amazon Web Services credentials ([`super::declared_connections`]): the task, and the
/// connection it uses.
fn uncredentialled_connection_reason(task_id: &str, connection_id: &str) -> String {
    clipped(format!(
        "Task {task_id:?} of this workflow definition uses the connection {connection_id:?}, \
         which carries no Amazon Web Services credentials."
    ))
}

/// Whether a declared task identifier is one this service can REPORT: an instance names
/// the task it executes in `TaskId`, and `TaskId` and `TaskInstanceId` both target the
/// modelled `IdString`, so the walk over either member's schema is the same check.
///
/// The check is the framework's own constraint walk over that member's schema
/// ([`super::validate_members`]), so the pattern and length are the model's rather than
/// this module's.
fn reportable_task_id(task_id: &str) -> bool {
    super::validate_members(&[(&M_TASK_INSTANCE_ID, ConstrainedValue::Text(task_id))]).is_empty()
}

/// The `OperatorName` a task instance reports for the operator its definition declared,
/// and `None` for a declaration this service cannot report at all.
///
/// `OperatorName` is "The name of the Apache Airflow operator used for this task
/// instance" (`smithy_query(query="shape",
/// shape="GetTaskInstanceResponse,TaskInstanceSummary")`), and an Apache Airflow DAG names
/// an operator either by that NAME alone (`BashOperator`) or by the fully qualified Python
/// import path of the class that implements it
/// (`airflow.providers.standard.operators.bash.BashOperator`). The name is the class at the
/// end of such a path, so a declaration written as one is reported by its last segment
/// ([`operator_class_name`]) and a declaration that is not an import path is reported as it
/// stands.
fn reported_operator_name(declared: &str) -> Option<String> {
    let name = operator_class_name(declared);
    reportable_operator_name(name).then(|| name.to_string())
}

/// The class name at the end of `declared` when `declared` is a dotted Python import path
/// — more than one segment, every one of them a Python identifier — and the whole of
/// `declared` otherwise.
///
/// The identifier check is what keeps a declared name that merely CARRIES a dot (one
/// written with punctuation or spaces, which the modelled `GenericString` admits) reported
/// whole: only a path whose every segment could be a Python module or class name names a
/// class at its end.
fn operator_class_name(declared: &str) -> &str {
    let segments: Vec<&str> = declared.split('.').collect();
    if segments.len() > 1 && segments.iter().all(|segment| is_python_identifier(segment)) {
        return segments.last().copied().unwrap_or(declared);
    }
    declared
}

/// Whether `text` could be one segment of a Python import path: a non-empty name of ASCII
/// letters, digits and underscores that does not start with a digit.
fn is_python_identifier(text: &str) -> bool {
    let mut characters = text.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|rest| rest.is_ascii_alphanumeric() || rest == '_')
}

/// Whether a declared operator name is one this service can REPORT:
/// `GetTaskInstanceResponse$OperatorName` and `TaskInstanceSummary$OperatorName` both
/// target the modelled `GenericString`, so one check covers both readers of the value.
///
/// The check is the same framework constraint walk [`reportable_task_id`] runs, over that
/// member's own schema ([`super::M_OPERATOR_NAME`]), so the length and pattern are the
/// model's rather than this module's. An unreportable value is not clipped into one that
/// fits: a cut operator name names a DIFFERENT operator than the definition declared,
/// where a cut reason ([`clipped`]) is still the reason. It is left out instead, the
/// conclusion the snapshot reader reaches for definition content the member that carries
/// it cannot hold — the task itself still runs, because an operator name is not what an
/// instance is reported BY.
fn reportable_operator_name(operator_name: &str) -> bool {
    super::validate_members(&[(&M_OPERATOR_NAME, ConstrainedValue::Text(operator_name))]).is_empty()
}

/// `message`, cut to what the modelled `ErrorMessage` can carry
/// ([`MAX_ERROR_MESSAGE_CHARS`]) on a character boundary, so a long task identifier in it
/// cannot push the reported reason past its declared length.
fn clipped(message: String) -> String {
    match message.char_indices().nth(MAX_ERROR_MESSAGE_CHARS) {
        Some((at, _)) => message[..at].to_string(),
        None => message,
    }
}

/// The key an Apache Airflow task's own RESULT is pushed to the cross-task exchange under.
///
/// An operator that pushes its result pushes it as the task's return value, and Apache
/// Airflow's `BashOperator` — the operator a declared command line runs under — pushes "the
/// last line written to stdout" of that command "when the bash command completes". So an
/// execution that RAN its declared program and completed carries what that program last
/// wrote, which is what `Xcom`, "cross-communication data exchanged between tasks in the
/// workflow execution" (`smithy_query(query="shape", shape="GetTaskInstanceResponse")`),
/// reports for the instance.
pub const XCOM_RETURN_VALUE_KEY: &str = "return_value";

/// The most characters ONE `Xcom` value carries: the modelled `GenericString` its map's
/// values target is `@length(1..255)` (`smithy_query(query="shape", shape="GenericMap")`).
const MAX_XCOM_VALUE_CHARS: usize = 255;

/// What an execution that completed PUSHES to the cross-task exchange: the last line its
/// declared program wrote, cut to what the modelled value can carry on a character boundary.
///
/// `None` for a program that wrote nothing and for a task that declared no command, which
/// pushed nothing — the modelled value cannot be empty either.
pub fn pushed_return_value(output: &[String]) -> Option<String> {
    let last = output.iter().rev().find(|line| !line.is_empty())?;
    Some(match last.char_indices().nth(MAX_XCOM_VALUE_CHARS) {
        Some((at, _)) => last[..at].to_string(),
        None => last.clone(),
    })
}
