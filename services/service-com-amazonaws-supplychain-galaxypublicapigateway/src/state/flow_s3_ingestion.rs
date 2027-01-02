// SPDX-License-Identifier: CC0-1.0

//! What TRIGGERS a data-integration flow that reads an Amazon S3 source, the runs that trigger
//! begins, and the OBJECTS those runs' successes owe the flow's S3 target.
//!
//! RULE: a flow a caller writes runs when the data at one of its sources changes
//! ([`super::FLOW_TRIGGER_TYPE_SOURCE_CHANGE`]), and for an S3 source the change is an OBJECT
//! appearing under `s3://<bucketName>/<prefix>/` — which is what that source's own `prefix`
//! member documents as the trigger for ingestion. The flow WRITE cannot see such a change: it
//! stores a bucket and a prefix, while a run over an S3 source reports the object it read
//! (`DataIntegrationFlowS3Source` requires a `key`), and the objects arrive afterwards,
//! whenever their owner puts them. So this module FOLLOWS each S3 source of each live flow and
//! begins one run per object it comes to hold, exactly as the write begins one run per data-lake
//! dataset a flow comes to read ([`ServiceState::start_due_flow_runs`]). Both reach the store
//! through the one site that records a run ([`ServiceState::begin_flow_run`]).
//!
//! The objects are Amazon S3's, not this service's to invent: they are listed where S3 holds
//! them, the way any emulated service reaches another — the AWS SDK over the emulator's own
//! in-process transport, through the operation callback
//! ([`smithy_server_runtime::OperationContext::callback`]), which opens no socket, resolves no
//! name and reaches nothing outside this process. WHICH objects a bucket-and-prefix source
//! holds is the shared reading every ingesting service of this emulator goes through
//! ([`::service_common::ingestion_source::list_source_keys`]), so no two of them disagree about
//! it. A listing nothing ANSWERED establishes nothing, so it begins no run and ends no
//! following.
//!
//! Nothing a READER of a flow or of its runs does begins a run: the following runs in a task of
//! its own, started by the flow write that defined the source and stopped by the delete that
//! takes the flow away, so what a reporting call answers is what that task has already
//! recorded.
//!
//! That same task is what CARRIES OUT what a run's success owes the flow's target
//! ([`super::flow_target_write`]): the OBJECT an S3 target receives, because writing one is a
//! call into Amazon S3 and only a holder of the in-process transport can await it, and the LOAD
//! a data-lake dataset target takes, because making one begins a run of every flow reading that
//! dataset and a run begins here rather than on whichever call ran the clock's pass. So a flow
//! whose target is either of those is followed here whether or not it reads an S3 source at all
//! — which is what carries a chain of flows joined through one dataset, each run beginning the
//! next, with no client polling anything.

use ::std::sync::Arc;
use ::std::time::{Duration, SystemTime};

use ::service_common::ingestion_source::{list_source_keys, Source, SourceListing};
use ::smithy_server_runtime::EmbeddedEmulator;

use super::{
    flow_key, service_state, write_due_flow_target_objects,
    ComAmazonawsSupplychainGalaxypublicapigatewayState as ServiceState,
    DataIntegrationFlowExecutionSourceInfo, FlowKey, FlowSourceChange, FLOW_ENDPOINT_TYPE_S3,
};
use crate::ops::types::{
    DataIntegrationFlowS3Source, DataIntegrationFlowS3SourceConfiguration,
};

/// How long a flow's following waits between two listings of one of its sources while objects
/// keep arriving.
///
/// A span this emulator chooses, not a duration the service documents: AWS publishes no
/// interval at which an S3-sourced flow picks its objects up. It paces the only
/// unbounded-in-TIME work this service does — a flow is followed for as long as it exists —
/// so it is what bounds the rate at which one flow drives work, and the loop yields here
/// every round, which is what lets the very call that deletes the flow stop the task: the
/// next round finds no flow and returns. Short, so a client that puts an object and then
/// polls the flow's runs finds the run it is waiting for.
const SOURCE_POLL_PAUSE: Duration = Duration::from_millis(200);

/// The longest a flow's following waits between two listings once its sources have stopped
/// producing runs.
///
/// A quiet flow is the ordinary case — a process holds its flows for its whole life, and most
/// of that life nothing is put under their prefixes — so the pause GROWS while a round begins
/// no run and drops back to [`SOURCE_POLL_PAUSE`] as soon as one does. That is what keeps the
/// steady-state cost of a store full of flows proportional to this span rather than to the
/// short one, while an arriving object is still picked up within it.
const IDLE_POLL_PAUSE: Duration = Duration::from_secs(2);

/// The key prefix the objects that TRIGGER an ingestion of `prefix` sit under.
///
/// "To trigger data ingestion, S3 files need to be put under `s3://<bucketName>/<prefix>/`" —
/// the documented trigger is the FOLDER the prefix names, so the listing is narrowed by that
/// folder's own prefix: a configuration that already spelled the trailing delimiter and one
/// that left it off name the same folder, and an object whose key merely STARTS with the
/// prefix without sitting under it ("ordersheet.csv" beside "orders/") is not under it and
/// triggers nothing.
#[must_use]
pub fn ingestion_prefix(prefix: &str) -> String {
    match prefix.strip_suffix('/') {
        Some(folder) => format!("{folder}/"),
        None => format!("{prefix}/"),
    }
}

/// The source one run over the object `key` of bucket `bucket` reports: the S3 object itself,
/// which is what `DataIntegrationFlowS3Source` carries and what the run's reported
/// `arguments.s3SourceLocations` is projected from
/// ([`super::DataIntegrationFlowExecutionRecord::to_wire`]).
#[must_use]
pub fn s3_object_run_info(bucket: &str, key: &str) -> DataIntegrationFlowExecutionSourceInfo {
    DataIntegrationFlowExecutionSourceInfo {
        source_type: FLOW_ENDPOINT_TYPE_S3.to_string(),
        s3_source: Some(DataIntegrationFlowS3Source {
            bucket_name: bucket.to_string(),
            key: key.to_string(),
        }),
        dataset_source: None,
    }
}

impl ServiceState {
    /// The S3 source configurations flow `flow_name` of `instance_id` reads, or `None` when
    /// this store holds no such flow.
    ///
    /// Read from the flow's STORED definition on every round, so a flow pointed at another
    /// bucket or prefix by an update is followed at the source it now reads and at no other.
    #[must_use]
    pub fn flow_s3_sources(
        &self,
        instance_id: &str,
        flow_name: &str,
    ) -> Option<Vec<DataIntegrationFlowS3SourceConfiguration>> {
        let flow = self.flow(instance_id, flow_name)?;
        Some(
            flow.sources
                .iter()
                .filter(|source| source.source_type == FLOW_ENDPOINT_TYPE_S3)
                .filter_map(|source| source.s3_source.clone())
                .collect(),
        )
    }

    /// What one round of following flow `flow_name` of `instance_id` reads: the Region its S3
    /// sources are read IN, and the source configurations it reads.
    ///
    /// `None` when this store holds no such flow, or holds no instance under that id — either
    /// way there is nothing left to follow.
    ///
    /// THE REGION IS THE INSTANCE'S ([`ComAmazonawsSupplychainGalaxypublicapigatewayState::instance_region`]),
    /// never the Region a call was signed for: a data-integration flow is a resource inside its
    /// instance exactly as a namespace or a dataset is, so it is addressed where that instance
    /// lives ([`super::InstanceRecord::region`]) and one instance's flows are never followed
    /// under two Regions. Read here, from the store, on every round and beside the sources, so
    /// no write of the flow can hand the following a Region of its own.
    #[must_use]
    pub fn flow_s3_following(
        &self,
        instance_id: &str,
        flow_name: &str,
    ) -> Option<(String, Vec<DataIntegrationFlowS3SourceConfiguration>)> {
        let sources = self.flow_s3_sources(instance_id, flow_name)?;
        let region = self.instance_region(instance_id)?;
        Some((region.to_string(), sources))
    }

    /// Begin one run of flow `flow_name` of `instance_id` over each of the objects `keys` of
    /// `bucket` the flow has not already read, at `now`, and report how many began.
    ///
    /// Each object is one change at the source, so each gets its own run — and an object the
    /// flow has READ is data the flow already holds, which is what makes a second listing of
    /// an unchanged source begin nothing ([`ServiceState::begin_flow_run`] puts that question
    /// of [`super::FlowSourceChange::DataAlreadyHeld`] to the flow's read ledger
    /// ([`ServiceState::flow_has_read`]), which the cap on the runs the store REPORTS does not
    /// evict from — so following a source whose objects outnumber that cap still begins each
    /// object's run once and then goes quiet).
    ///
    /// WHAT A RUN ACCOUNTS FOR: the OBJECT it read, which is what the modelled execution
    /// reports of its source (`DataIntegrationFlowS3Source`, and the locations the run's
    /// `arguments` carries). What the run's data then does at the other end of the pipeline is
    /// the flow's TARGET's ([`super::flow_target_write`]): a run's success is the instant its
    /// data is at that target, so the write into it is made from the settlement rather than
    /// from here, and this site records only the run.
    pub fn begin_flow_s3_runs(
        &mut self,
        instance_id: &str,
        flow_name: &str,
        bucket: &str,
        keys: &[String],
        now: SystemTime,
    ) -> usize {
        let mut started = 0;
        for key in keys {
            if self.begin_flow_run(
                instance_id,
                flow_name,
                s3_object_run_info(bucket, key),
                FlowSourceChange::DataAlreadyHeld,
                now,
            ) {
                started += 1;
            }
        }
        started
    }

    /// Hold the task following the S3 sources of the flow `key` names, so one flow is
    /// followed by exactly one task and that task stays abortable for as long as the flow is
    /// held.
    ///
    /// A task registered for a flow that already had one REPLACES it, and the handle it
    /// replaces is aborted rather than left running — which is what keeps an update from
    /// adding a second follower of one flow. The handles of tasks that have already ENDED are
    /// let go of here, so this map holds no more entries than there are flows being followed.
    pub fn register_flow_watcher(&mut self, key: FlowKey, task: ::tokio::task::JoinHandle<()>) {
        self.flow_watchers.retain(|_, held| !held.is_finished());
        if let Some(replaced) = self.flow_watchers.insert(key, task) {
            replaced.abort();
        }
    }

    /// Stop following the S3 sources of flow `flow_name` of `instance_id`, if a task is still
    /// held for it — what a delete does, and what a write that leaves the flow reading no S3
    /// source at all does, so no ingestion goes on for a source no flow reads.
    pub fn abort_flow_watcher(&mut self, instance_id: &str, flow_name: &str) {
        if let Some(task) = self.flow_watchers.remove(&flow_key(instance_id, flow_name)) {
            task.abort();
        }
    }

    /// [`Self::abort_flow_watcher`] for every flow of `instance_id` — what the removal of an
    /// instance does, since a flow does not outlive the instance it is addressed by.
    pub fn abort_instance_flow_watchers(&mut self, instance_id: &str) {
        let followed: Vec<FlowKey> = self
            .flow_watchers
            .keys()
            .filter(|(instance, _)| instance == instance_id)
            .cloned()
            .collect();
        for key in followed {
            if let Some(task) = self.flow_watchers.remove(&key) {
                task.abort();
            }
        }
    }
}

/// Follow flow `flow_name` of `instance_id`: beginning a run for each object that comes to sit
/// under one of its S3 sources, making each load and writing each object its target comes to be
/// owed, for as long as that flow exists.
///
/// Returns at once: the following is work the flow OWES for the rest of its life, and the
/// objects it reads belong to another service, which the call that starts this cannot wait on
/// while it holds this store. The caller hands over its own clone of the in-process callback,
/// so the sources are read over this emulator's own transport, and REGISTERS the handle this
/// returns ([`ServiceState::register_flow_watcher`]).
///
/// It hands over no Region: WHERE the sources are read is the flow's own property, read from
/// the store on every round ([`ServiceState::flow_s3_following`]).
pub fn watch_flow_s3_sources<Eng: Send + Sync + 'static>(
    engine: Arc<Eng>,
    callback: EmbeddedEmulator,
    instance_id: String,
    flow_name: String,
) -> ::tokio::task::JoinHandle<()> {
    ::tokio::spawn(async move {
        follow(&engine, &callback, &instance_id, &flow_name).await;
    })
}

/// What a flow WRITE owes the ends of the flow it just stored: a flow that READS an S3 source, or
/// whose target is owed the work a run's success makes — an object written into Amazon S3, or a
/// load made into a data-lake dataset — is followed from now on, and one owed none of those is
/// followed no longer.
///
/// Called with the store already held, which is what makes the decision and the registration
/// one step: the ends judged here are the ones the write persisted.
pub fn watch_written_flow<Eng: Send + Sync + 'static>(
    store: &mut ServiceState,
    engine: &Arc<Eng>,
    callback: &EmbeddedEmulator,
    instance_id: &str,
    flow_name: &str,
) {
    let reads_objects = store
        .flow_s3_sources(instance_id, flow_name)
        .is_some_and(|sources| !sources.is_empty());
    if !reads_objects
        && !store.flow_writes_objects(instance_id, flow_name)
        && !store.flow_loads_dataset(instance_id, flow_name)
    {
        store.abort_flow_watcher(instance_id, flow_name);
        return;
    }
    let task = watch_flow_s3_sources(
        Arc::clone(engine),
        callback.clone(),
        instance_id.to_string(),
        flow_name.to_string(),
    );
    store.register_flow_watcher(flow_key(instance_id, flow_name), task);
}

/// One round after another: the transitions the clock owes this flow's runs, the loads and
/// objects its settled runs owe its target, what the flow's sources hold now, and the runs the
/// objects there are owed — until the flow is gone, or its definition leaves it owed none of
/// that.
///
/// The store guard is taken twice per source and held across no await: the listing is made
/// with nothing locked, and the runs the answer owes are recorded under the guard. The loads a
/// dataset target is owed are MADE under the guard, which is where they begin the runs they owe
/// the flows reading that dataset; the writes an S3 target is owed are TAKEN under the guard and
/// made with nothing locked, since each is a call into another service.
///
/// The wait between rounds grows from [`SOURCE_POLL_PAUSE`] towards [`IDLE_POLL_PAUSE`] while
/// a round neither begins a run nor writes an object, and drops back as soon as one does, so a
/// flow nothing is being put under and nothing is running costs a listing every
/// [`IDLE_POLL_PAUSE`] rather than one every short pause for the life of the process.
async fn follow<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &EmbeddedEmulator,
    instance_id: &str,
    flow_name: &str,
) {
    let Some(state) = service_state(&**engine) else {
        return;
    };
    let mut pause = SOURCE_POLL_PAUSE;
    loop {
        // The pause comes first, so the write that started this task has released the store
        // before the first round takes it.
        ::tokio::time::sleep(pause).await;
        // The Region these sources are read in, and the sources themselves, both come out of
        // the store: the Region is the flow's instance's ([`ServiceState::flow_s3_following`]),
        // so it is a property of the flow rather than of whichever call last wrote it. Which
        // END of the flow is in Amazon S3 is read under the same guard, so a round acts on the
        // definition as it stands now.
        let (region, sources, writes_objects, loads_dataset, loaded) = {
            let mut store = state.lock();
            // The clock's own work first: a run of this flow whose terminal status was owed
            // before this round is owed it whether or not anybody called, and what that
            // settlement leaves for this round to carry out is the work its target is owed.
            // Reading it here is what makes a pipeline run through without a client polling it.
            store.materialize_due_transitions(SystemTime::now());
            // The loads this flow's settled runs owe its dataset target, MADE here: each is a
            // change at the data of that dataset and so begins one run of each flow of the
            // instance reading it, which is why it is made by this following rather than by the
            // call that happened to settle the run.
            let loaded = store.load_due_flow_target_datasets(instance_id, flow_name);
            match store.flow_s3_following(instance_id, flow_name) {
                // A flow that is gone — deleted, or taken with its instance — owes nothing
                // further, which is how the delete stops this task.
                None => return,
                Some((region, sources)) => (
                    region,
                    sources,
                    store.flow_writes_objects(instance_id, flow_name),
                    store.flow_loads_dataset(instance_id, flow_name),
                    loaded,
                ),
            }
        };
        let region = region.as_str();
        // A flow owed none of this round's work at all has nothing to list, nothing to load and
        // nothing to write: an update may have taken every such end away, and then this task is
        // owed nothing further.
        if sources.is_empty() && !writes_objects && !loads_dataset {
            return;
        }
        let mut began = 0;
        for source in &sources {
            let listing = list_source_keys(
                callback,
                region,
                &Source {
                    bucket: source.bucket_name.clone(),
                    // The flow's configuration names no expected owner for its source.
                    owner: None,
                    key_prefix: Some(ingestion_prefix(&source.prefix)),
                },
            )
            .await;
            // A source nothing holds yet, one the object store says is not there, and one no
            // answer came back about are the same thing here: no object has appeared, so no
            // run is owed, and the next round asks again.
            let SourceListing::Keys(keys) = listing else {
                continue;
            };
            if keys.is_empty() {
                continue;
            }
            began += state.lock().begin_flow_s3_runs(
                instance_id,
                flow_name,
                &source.bucket_name,
                &keys,
                SystemTime::now(),
            );
        }
        // ... and the other end: the objects the runs that have settled since the last round
        // owe this flow's S3 target, which is where their data belongs once they succeeded.
        let written =
            write_due_flow_target_objects(&state, callback, region, instance_id, flow_name).await;
        pause = if began > 0 || written > 0 || loaded > 0 {
            SOURCE_POLL_PAUSE
        } else {
            (pause * 2).min(IDLE_POLL_PAUSE)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the objects that trigger an ingestion are the ones under the FOLDER the source's
    /// prefix names, so the listing is narrowed by that prefix with its trailing delimiter —
    /// however the configuration spelled it.
    #[test]
    fn the_trigger_prefix_is_the_folder_the_configured_prefix_names() {
        // Rows differ along how the configured prefix spells the folder: a plain label, one
        // that already carries the delimiter, a nested path either way, and the forms the
        // modelled `@pattern ^[/A-Za-z0-9._-]+$` also admits (a leading delimiter, dots and
        // dashes).
        let rows: &[(&str, &str, &str)] = &[
            ("a plain label", "orders", "orders/"),
            ("a label with the delimiter", "orders/", "orders/"),
            ("a nested path", "raw/orders", "raw/orders/"),
            ("a nested path with the delimiter", "raw/orders/", "raw/orders/"),
            ("a leading delimiter", "/orders", "/orders/"),
            ("dots and dashes", "raw.inbound-2026", "raw.inbound-2026/"),
        ];
        for (case, configured, expected) in rows {
            let actual = ingestion_prefix(configured);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a run over an S3 source reports the OBJECT it read — the source type, the bucket
    /// and the key — and names no dataset.
    #[test]
    fn a_run_over_an_object_reports_that_object() {
        let rows: &[(&str, &str, &str)] = &[
            ("an object under a folder", "supply-landing", "orders/2026-01-01.csv"),
            ("an object nested deeper", "supply-landing", "orders/2026/01/01.json"),
            ("a key carrying the admitted punctuation", "my.landing-1", "orders/a_b-c(1).csv"),
        ];
        for (case, bucket, key) in rows {
            let info = s3_object_run_info(bucket, key);
            assert_eq!(
                info.source_type, FLOW_ENDPOINT_TYPE_S3,
                "case {case:?}: expected the S3 source type, got {:?}",
                info.source_type
            );
            let reported = info
                .s3_source
                .as_ref()
                .map(|source| (source.bucket_name.clone(), source.key.clone()));
            assert_eq!(
                reported,
                Some(((*bucket).to_string(), (*key).to_string())),
                "case {case:?}: expected the object read, got {reported:?}"
            );
            assert!(
                info.dataset_source.is_none(),
                "case {case:?}: a run over an object names no dataset, got {:?}",
                info.dataset_source
            );
        }
    }
}
