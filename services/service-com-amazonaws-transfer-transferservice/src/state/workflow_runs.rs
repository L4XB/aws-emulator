// SPDX-License-Identifier: CC0-1.0

//! The RUNS a workflow holds: one record per execution, and the store they live in.
//!
//! A custom workflow step hands its target resource an `ExecutionId`, a `WorkflowId`
//! and a `Token`, and the step stays pending until `SendWorkflowStepState` reports an
//! outcome for that token. An execution exists only while a workflow runs over an
//! uploaded file, so this is the state that callback is resolved against — and the
//! record `ListExecutions` and `DescribeExecution` report from.
//!
//! The records are written by the one thing that starts a run — a file arriving on a
//! server whose `WorkflowDetails` attaches the workflow
//! ([`super::connector_delivery`]) — and the store they live in is BOUNDED here, per
//! workflow and in total, with the runs a workflow no longer needs released rather than
//! held for the life of the process.

use ::std::collections::BTreeMap;

use super::{
    ComAmazonawsTransferTransferserviceState, CUSTOM_STEP_STATUS_FAILURE,
    CUSTOM_STEP_STATUS_SUCCESS, EXECUTION_STATUS_COMPLETED, EXECUTION_STATUS_EXCEPTION,
    EXECUTION_STATUS_IN_PROGRESS, MAX_EXECUTIONS_PER_WORKFLOW, MAX_STORED_EXECUTIONS,
};
use crate::ops::types::FileLocation as ExecutionFileLocation;
use crate::ops::types::ServiceMetadata as ExecutionServiceMetadata;

/// One workflow execution's custom-step callbacks, keyed by `(WorkflowId,
/// ExecutionId)`.
#[derive(Debug, Clone, Default)]
pub struct WorkflowExecution {
    pub workflow_id: String,
    pub execution_id: String,
    /// "the file location when the execution begins" (`ListedExecution`
    /// `InitialFileLocation`) — the uploaded file the run started on. `None` for a run
    /// recorded with no file location, which reports none rather than an empty
    /// structure.
    pub initial_file_location: Option<ExecutionFileLocation>,
    /// "the session details that are associated with a workflow": the server, user and
    /// session the upload that started this run arrived on. `None` when the record
    /// carries none.
    pub service_metadata: Option<ExecutionServiceMetadata>,
    /// The outcome reported for each pending custom step, by the `Token` that step was
    /// handed: `None` until its callback arrives, then the `CustomStepStatus` it
    /// carried. A token this map does not hold addresses no custom step of this
    /// execution.
    pub step_states: BTreeMap<String, Option<String>>,
    /// Local managed file operations have no custom-step callback tokens.
    pub managed: Option<super::managed_files::State>,
}

impl WorkflowExecution {
    /// A managed S3 sequence remains active until its actual storage calls finish.
    /// Custom runs continue to derive status from their callback tokens.
    pub fn reported_status(&self) -> &'static str {
        use super::managed_files::State;
        if let Some(phase) = self.managed {
            return match phase {
                State::Running => EXECUTION_STATUS_IN_PROGRESS,
                State::Completed => EXECUTION_STATUS_COMPLETED,
                State::Failed => EXECUTION_STATUS_EXCEPTION,
            };
        }
        let reported_failure = self
            .step_states
            .values()
            .any(|outcome| outcome.as_deref() == Some(CUSTOM_STEP_STATUS_FAILURE));
        let every_step_succeeded = self
            .step_states
            .values()
            .all(|outcome| outcome.as_deref() == Some(CUSTOM_STEP_STATUS_SUCCESS));
        if reported_failure {
            EXECUTION_STATUS_EXCEPTION
        } else if every_step_succeeded {
            EXECUTION_STATUS_COMPLETED
        } else {
            EXECUTION_STATUS_IN_PROGRESS
        }
    }

    /// Whether this run is still RUNNING: it has not reached an `ExecutionStatus` a
    /// workflow run never leaves.
    ///
    /// `COMPLETED` ("the execution of the workflow succeeded") and `EXCEPTION` ("an
    /// exception was encountered") are the end of a run — nothing can move a run out of
    /// either — while `IN_PROGRESS` and `HANDLING_EXCEPTION` are both windows a run is
    /// still inside. This is the ONE predicate every reader of this service's runs is
    /// scoped by, because the whole execution plane reports the runs a workflow is still
    /// running: `ListExecutions` "lists all in-progress executions for the specified
    /// workflow" and `DescribeExecution` "only returns details for in-progress
    /// workflows", so a run that has reached a terminal status is a record neither
    /// reports any more. It is also what the bounded store reclaims first.
    pub fn is_running(&self) -> bool {
        is_running_status(self.reported_status())
    }
}

/// Whether an `ExecutionStatus` is one a run is still inside, rather than one it never
/// leaves — [`WorkflowExecution::is_running`] read off a status a caller already derived,
/// so a reader that reports the status AND is scoped by it cannot disagree with itself.
pub fn is_running_status(status: &str) -> bool {
    status != EXECUTION_STATUS_COMPLETED && status != EXECUTION_STATUS_EXCEPTION
}

impl ComAmazonawsTransferTransferserviceState {
    /// The executions stored for `workflow_id`, in `ListExecutions` paging order.
    ///
    /// A RANGE scan over that workflow's contiguous run of the execution map, on the
    /// same rule as [`Self::users_of`]. EVERY stored record, whatever status it is in:
    /// a reader that reports only the runs still going is scoped by
    /// [`Self::running_executions_of`].
    pub fn executions_of<'a>(
        &'a self,
        workflow_id: &'a str,
    ) -> impl Iterator<Item = &'a WorkflowExecution> + 'a {
        use ::std::ops::Bound;
        let lower = (workflow_id.to_string(), String::new());
        self.workflow_executions
            .range((Bound::Included(lower), Bound::Unbounded))
            .take_while(move |((wid, _), _)| wid == workflow_id)
            .map(|(_, execution)| execution)
    }

    /// The executions `workflow_id` is still RUNNING, in `ListExecutions` paging order.
    ///
    /// The execution plane reports the runs a workflow is still running and not the ones
    /// that have finished — `ListExecutions` "lists all in-progress executions for the
    /// specified workflow" — so this is the projection its listing pages, and
    /// [`WorkflowExecution::is_running`] is what each record is judged by. A run a
    /// callback has settled stays in the store (its recorded outcome is what answers a
    /// replay of its token) and simply stops being reported.
    pub fn running_executions_of<'a>(
        &'a self,
        workflow_id: &'a str,
    ) -> impl Iterator<Item = &'a WorkflowExecution> + 'a {
        self.executions_of(workflow_id)
            .filter(|execution| execution.is_running())
    }

    /// Whether `workflow_id` can take another execution, RECLAIMING finished runs when
    /// a bound has been reached.
    ///
    /// The execution store is bounded twice — per workflow
    /// ([`MAX_EXECUTIONS_PER_WORKFLOW`]) and in total ([`MAX_STORED_EXECUTIONS`]) — so
    /// a caller that keeps uploading cannot grow it without end. At a bound, the runs
    /// whose custom-step callbacks have FINISHED are released first: `DescribeExecution`
    /// "only returns details for in-progress workflows", so a finished run is a record
    /// nothing addresses any more, and releasing it is what lets the next upload run.
    /// `false` when even that leaves no room, and then no execution is started: a
    /// record the store cannot hold is not written, exactly as every other `MAX_*` bound
    /// in [`crate::state`] refuses rather than growing.
    ///
    /// Called by the one writer that starts a run ([`super::connector_delivery`]), under
    /// the same lock the record is inserted through.
    pub fn take_execution_capacity(&mut self, workflow_id: &str) -> bool {
        if !self.has_execution_capacity(workflow_id) {
            self.workflow_executions
                .retain(|_, execution| execution.is_running());
        }
        self.has_execution_capacity(workflow_id)
    }

    /// Whether both execution bounds have room for one more run of `workflow_id`.
    fn has_execution_capacity(&self, workflow_id: &str) -> bool {
        self.workflow_executions.len() < MAX_STORED_EXECUTIONS
            && self.executions_of(workflow_id).count() < MAX_EXECUTIONS_PER_WORKFLOW
    }

    /// Release every execution of `workflow_id`.
    ///
    /// A deleted workflow has no runs: an execution is addressed by its
    /// `(WorkflowId, ExecutionId)` pair, so once the workflow is gone nothing can
    /// resolve one of its records, and `DeleteWorkflow` releases them with it — the
    /// same rule `DeleteConnector` follows for a connector's accepted transfers.
    pub fn release_executions_of(&mut self, workflow_id: &str) {
        self.workflow_executions
            .retain(|(wid, _), _| wid != workflow_id);
    }
}
