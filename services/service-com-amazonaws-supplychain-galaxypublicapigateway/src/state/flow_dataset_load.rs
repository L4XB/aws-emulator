// SPDX-License-Identifier: CC0-1.0

//! What a LOAD of records into a data-lake dataset owes the flows that read that dataset, and
//! which dataset an accepted event's load wrote.
//!
//! RULE: a flow a caller writes runs when the data at one of its sources changes
//! ([`super::FLOW_TRIGGER_TYPE_SOURCE_CHANGE`]), and for a DATASET source the data at the
//! source is the records of the data-lake dataset it names — so every load of records into
//! that dataset is a change at that source and begins one run of each flow reading it. The
//! flow WRITE sees only the first of those changes, the records the dataset already held when
//! the flow came to read it ([`ServiceState::start_due_flow_runs`]); the loads made afterwards
//! are changes the write cannot see, exactly as the objects put under an S3 source's prefix
//! are ([`super::flow_s3_ingestion`]). All of them reach the store through the one site that
//! records a run ([`ServiceState::begin_flow_run`]).
//!
//! This service's loaders of a dataset are `SendDataIntegrationEvent`, whose accepted event is
//! loaded either into the dataset its own request names or into the dataset the service keeps
//! for its event type ([`super::ENTITY_EVENT_DATASETS`]) — which is why
//! [`ServiceState::event_loaded_dataset_arn`] answers for both and the runs follow from the
//! load the send reported rather than from the event type — and the run of a flow whose TARGET
//! is a dataset, whose load the flow's own following makes
//! ([`ServiceState::load_due_flow_target_datasets`]). A load is a load whichever of them made
//! it, so both begin the runs it owes through this one site.

use ::std::time::SystemTime;

use super::{
    dataset_key, entity_event_dataset_name,
    ComAmazonawsSupplychainGalaxypublicapigatewayState as ServiceState, DataLakeDatasetRecord,
    DataIntegrationFlowExecutionSourceInfo, FlowSourceChange,
    DATA_INTEGRATION_EVENT_TYPE_DATASET, FLOW_ENDPOINT_TYPE_DATASET, SERVICE_DATASET_NAMESPACE,
};
use crate::ops::types::DataIntegrationFlowDatasetSource;

/// The source one run over the data-lake dataset `arn` names reports: that dataset, by the ARN
/// the DATASET itself carries, which is the full form the execution shape's `datasetIdentifier`
/// is patterned on — whichever of the admitted forms a flow's own configuration spelled.
///
/// Stated once here, so the run a flow write begins over a dataset
/// ([`ServiceState::flow_source_run_info`]) and the run a load into that dataset begins
/// ([`ServiceState::begin_flow_runs_for_dataset_load`]) report one source.
#[must_use]
pub fn dataset_run_info(arn: &str) -> DataIntegrationFlowExecutionSourceInfo {
    DataIntegrationFlowExecutionSourceInfo {
        source_type: FLOW_ENDPOINT_TYPE_DATASET.to_string(),
        s3_source: None,
        dataset_source: Some(DataIntegrationFlowDatasetSource {
            dataset_identifier: arn.to_string(),
        }),
    }
}

impl ServiceState {
    /// The dataset of `instance_id`'s data lake that an event of the ENTITY type `event_type`
    /// is loaded into, or `None` when that lake holds no such dataset — or when the type names
    /// its own target instead ([`DATA_INTEGRATION_EVENT_TYPE_DATASET`]).
    ///
    /// Addressed exactly as every dataset of this store is — the instance, the namespace and
    /// the name — so the dataset such a load writes is one THIS instance's lake holds and a
    /// dataset of another instance's lake is no destination for it.
    #[must_use]
    pub fn entity_event_dataset(
        &self,
        instance_id: &str,
        event_type: &str,
    ) -> Option<&DataLakeDatasetRecord> {
        let dataset_name = entity_event_dataset_name(event_type)?;
        self.datasets.get(&dataset_key(
            instance_id,
            SERVICE_DATASET_NAMESPACE,
            dataset_name,
        ))
    }

    /// The dataset of `instance_id`'s data lake that an accepted event LOADED its records
    /// into, by the ARN that dataset itself carries — `None` when the load wrote no dataset of
    /// this lake, which is the same thing the load reports as failed.
    ///
    /// The one resolution of "which dataset did this event's records go into", for both ways an
    /// event names one: an event of the type that names its own target dataset loads into the
    /// dataset `dataset_target_identifier` resolves to ([`ServiceState::instance_dataset`], so
    /// either admitted spelling of the identifier and only this instance's lake), and an event
    /// of any other type loads into the dataset the service keeps for that type
    /// ([`Self::entity_event_dataset`]), which no request addresses.
    #[must_use]
    pub fn event_loaded_dataset_arn(
        &self,
        instance_id: &str,
        event_type: &str,
        dataset_target_identifier: Option<&str>,
    ) -> Option<String> {
        if event_type == DATA_INTEGRATION_EVENT_TYPE_DATASET {
            return self
                .instance_dataset(instance_id, dataset_target_identifier?)
                .map(|dataset| dataset.arn.clone());
        }
        self.entity_event_dataset(instance_id, event_type)
            .map(|dataset| dataset.arn.clone())
    }

    /// Begin the runs a load of records into the dataset `dataset_identifier` names owes the
    /// flows of `instance_id` that READ that dataset, at `now`, and report how many began.
    ///
    /// The load is data written into the source ([`FlowSourceChange::DataWrittenIn`]), so each
    /// load begins one run of each reading flow however many runs that flow already holds over
    /// the dataset — a dataset loaded twenty times over is twenty changes at the source. One
    /// load is ONE change, so a flow whose definition names the same dataset at two of its
    /// sources still gets one run from it, exactly as the flow write gives it one.
    ///
    /// A flow READS the dataset when one of its DATASET sources resolves to it
    /// ([`Self::flow_source_run_info`]), which is resolved against the lake of the flow's own
    /// instance and reads either admitted spelling of the identifier — so a flow of another
    /// instance reads nothing of this lake and begins nothing. A dataset this lake does not
    /// hold is no dataset to have been loaded, and begins nothing either.
    ///
    /// Called from a WRITE that loads a dataset (`SendDataIntegrationEvent`) and from the task
    /// following the flow whose run loaded one ([`Self::load_due_flow_target_datasets`]) — never
    /// from a call that merely reports what the store holds.
    pub fn begin_flow_runs_for_dataset_load(
        &mut self,
        instance_id: &str,
        dataset_identifier: &str,
        now: SystemTime,
    ) -> usize {
        let Some(loaded) = self.instance_dataset(instance_id, dataset_identifier) else {
            return 0;
        };
        let loaded_arn = loaded.arn.clone();
        let source_info = dataset_run_info(&loaded_arn);
        // The flows that read the loaded dataset, NAMED first so the runs below are not
        // recorded while this store's flows are borrowed.
        let readers: Vec<String> = self
            .instance_flows_from(instance_id, "")
            .filter(|flow| {
                flow.sources.iter().any(|source| {
                    self.flow_source_run_info(instance_id, source)
                        .and_then(|info| info.dataset_source)
                        .is_some_and(|dataset| dataset.dataset_identifier == loaded_arn)
                })
            })
            .map(|flow| flow.name.clone())
            .collect();
        let mut started = 0;
        for flow_name in readers {
            if self.begin_flow_run(
                instance_id,
                &flow_name,
                source_info.clone(),
                FlowSourceChange::DataWrittenIn,
                now,
            ) {
                started += 1;
            }
        }
        started
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a run over a data-lake dataset reports that dataset by the ARN it carries, and
    /// names no S3 object — the same source a run the flow write began reports.
    #[test]
    fn a_run_over_a_dataset_reports_that_dataset() {
        // Rows differ along the dataset the run read: the namespace it lives in (the service's
        // own `asc` namespace, into which an entity event's records go, beside a namespace a
        // caller made) and the name it carries.
        let rows: &[(&str, &str)] = &[
            (
                "a dataset of a caller's namespace",
                "arn:aws:scn:us-east-1:000000000000:instance/\
                 11111111-1111-1111-1111-111111111111/namespaces/warehouse/datasets/orders",
            ),
            (
                "a dataset the service keeps for an entity event type",
                "arn:aws:scn:eu-west-2:000000000000:instance/\
                 22222222-2222-2222-2222-222222222222/namespaces/asc/datasets/inv_level",
            ),
        ];
        for (case, arn) in rows {
            let info = dataset_run_info(arn);
            assert_eq!(
                info.source_type, FLOW_ENDPOINT_TYPE_DATASET,
                "case {case:?}: expected the DATASET source type, got {:?}",
                info.source_type
            );
            let named = info
                .dataset_source
                .as_ref()
                .map(|source| source.dataset_identifier.clone());
            assert_eq!(
                named,
                Some((*arn).to_string()),
                "case {case:?}: expected the dataset read, got {named:?}"
            );
            assert!(
                info.s3_source.is_none(),
                "case {case:?}: a run over a dataset names no object, got {:?}",
                info.s3_source
            );
        }
    }
}
