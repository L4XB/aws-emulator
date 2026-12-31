// SPDX-License-Identifier: CC0-1.0

//! Run the crawler actions of a conditional workflow gate through the ordinary
//! StartCrawler implementation. Keep only the identity of the resulting crawl.
//! Looking up the last crawl by name would also count unrelated manual starts.
use super::*;
use crate::ops::{
    start_crawler::StartCrawler,
    types::{Crawl, StartCrawlerInput},
};
use std::sync::{Arc, Weak};

#[derive(Debug, Clone)]
enum Launch {
    Pending,
    Starting(Weak<()>),
    Started(String),
    Refused,
}

#[derive(Debug, Clone)]
pub(super) struct WorkflowCrawl {
    region: String,
    name: String,
    launch: Launch,
}

impl WorkflowCrawl {
    pub(super) fn pending(region: &str, name: &str) -> Self {
        Self {
            region: region.into(),
            name: name.into(),
            launch: Launch::Pending,
        }
    }

    fn claim(&mut self, lease: &Arc<()>) -> bool {
        match &self.launch {
            Launch::Pending => {}
            Launch::Starting(owner) if owner.upgrade().is_none() => {}
            _ => return false,
        }
        self.launch = Launch::Starting(Arc::downgrade(lease));
        true
    }

    fn record<'a>(&self, state: &'a ComAmazonawsGlueAwsglueState) -> Option<&'a CrawlRecord> {
        let Launch::Started(id) = &self.launch else {
            return None;
        };
        state
            .crawler(&self.name)?
            .crawls()
            .find(|r| r.crawl_id == *id)
    }

    fn status(&self, state: &ComAmazonawsGlueAwsglueState) -> &'static str {
        match &self.launch {
            Launch::Pending => "WAITING",
            Launch::Starting(_) => "RUNNING",
            Launch::Refused => "ERROR",
            Launch::Started(_) => match self.record(state) {
                None => "ERROR",
                Some(row) if row.stopped && row.finished_at.is_none() => "CANCELLING",
                Some(row) if row.finished_at.is_none() => "RUNNING",
                Some(row) if row.stopped => "CANCELLED",
                Some(row) if row.status == LAST_CRAWL_STATUS_SUCCEEDED => "SUCCEEDED",
                Some(_) => "FAILED",
            },
        }
    }

    pub(super) fn in_flight(&self, state: &ComAmazonawsGlueAwsglueState) -> bool {
        matches!(self.status(state), "WAITING" | "RUNNING" | "CANCELLING")
    }

    pub(super) fn count(
        &self,
        state: &ComAmazonawsGlueAwsglueState,
        stats: &mut WorkflowRunStatistics,
    ) {
        let field = match self.status(state) {
            "WAITING" => &mut stats.waiting_actions,
            "RUNNING" | "CANCELLING" => &mut stats.running_actions,
            "CANCELLED" => &mut stats.stopped_actions,
            "SUCCEEDED" => &mut stats.succeeded_actions,
            "FAILED" => &mut stats.failed_actions,
            _ => &mut stats.errored_actions,
        };
        *field = field.saturating_add(1);
    }
}

impl ComAmazonawsGlueAwsglueState {
    pub(super) fn project_crawls(
        &self,
        region: &str,
        run: &WorkflowRunEntry,
        graph: &mut WorkflowGraph,
    ) {
        for node in graph.nodes.iter_mut().flatten() {
            let Some(details) = &mut node.crawler_details else {
                continue;
            };
            for action in &run.action_crawls {
                if action.region != region || node.name.as_ref() != Some(&action.name) {
                    continue;
                }
                let Some(row) = action.record(self) else {
                    continue;
                };
                details.crawls.get_or_insert_with(Vec::new).push(Crawl {
                    state: Some(action.status(self).into()),
                    started_on: Some(to_date_time(row.started_at)),
                    completed_on: row.finished_at.map(to_date_time),
                    error_message: row.error_message.clone(),
                    ..Default::default()
                });
            }
        }
    }
}

/// A script may have satisfied a conditional predicate in this very request.
/// Claim each action under the guard, then release the guard for the data walk.
/// Dropping a cancelled request releases the claim before any crawl is recorded.
pub(crate) async fn perform_workflow_crawls<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    state: &::engine::ServiceState<ComAmazonawsGlueAwsglueState>,
    region: &str,
    names: &[String],
) {
    let lease = Arc::new(());
    let mut owed = Vec::new();
    {
        let mut store = state.lock();
        let now = SystemTime::now();
        for name in names {
            store.settle_due_workflow_runs(region, name, now);
            let Some(workflow) = store.workflow_mut(name) else {
                continue;
            };
            for run in &mut workflow.runs {
                if run.is_terminal() || run.is_stopping() {
                    continue;
                }
                for (i, action) in run.action_crawls.iter_mut().enumerate() {
                    if action.region == region && action.claim(&lease) {
                        owed.push((name, run.id.clone(), i, action.name.clone()));
                    }
                }
            }
        }
    }
    let crawler = StartCrawler::new(engine.clone());
    for (workflow, run_id, i, name) in owed {
        let result = crawler.begin(StartCrawlerInput { name }, ctx).await;
        let mut store = state.lock();
        if let Some(action) = store
            .workflow_mut(workflow)
            .and_then(|w| w.run_mut(&run_id))
            .and_then(|run| run.action_crawls.get_mut(i))
        {
            action.launch = match result {
                Ok(id) => Launch::Started(id),
                Err(_) => Launch::Refused,
            };
        }
    }
}
