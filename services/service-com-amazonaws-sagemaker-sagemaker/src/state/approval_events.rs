// SPDX-License-Identifier: CC0-1.0

//! EventBridge delivery for approval decisions on versioned model packages.
//! https://docs.aws.amazon.com/sagemaker/latest/dg/automating-sagemaker-with-eventbridge.html
//! This models approval changes, without serializing the package's private
//! inference environment, model card, or other unrelated registration data.

use super::ModelPackage;
use aws_sdk_eventbridge::types::PutEventsRequestEntry;
use aws_smithy_types::{date_time::Format, DateTime};
use smithy_server_runtime::EmbeddedEmulator;

pub(crate) struct Approval {
    region: String,
    entry: PutEventsRequestEntry,
}

impl Approval {
    /// Capture the committed version and decision while holding the package lock.
    pub(crate) fn of(package: &ModelPackage) -> Option<Self> {
        let arn = service_common::arn::parse(&package.arn)?;
        let modified = DateTime::from(package.last_modified_time);
        let detail = serde_json::json!({
            "ModelPackageGroupName": package.group_name.as_deref()?,
            "ModelPackageVersion": package.version?,
            "ModelPackageArn": package.arn,
            "ModelPackageStatus": package.status,
            "ModelApprovalStatus": package.model_approval_status.as_deref()?,
            "CreationTime": DateTime::from(package.creation_time).fmt(Format::DateTime).ok()?,
            "LastModifiedTime": modified.fmt(Format::DateTime).ok()?,
            "UpdatedModelPackageFields": ["ModelApprovalStatus"],
        });
        let entry = PutEventsRequestEntry::builder()
            .event_bus_name("default")
            .source("aws.sagemaker")
            .detail_type("SageMaker Model Package State Change")
            .resources(&package.arn)
            .time(modified)
            .detail(detail.to_string())
            .build();
        Some(Self {
            region: arn.region.to_owned(),
            entry,
        })
    }

    /// The callback is local and runs only after a successful update releases the store.
    pub(crate) async fn publish(self, callback: &EmbeddedEmulator) {
        let client = service_common::eventbridge_client::eventbridge_client(callback, &self.region);
        let sent = client.put_events().entries(self.entry).send().await;
        if !matches!(sent, Ok(ref response) if response.failed_entry_count() == 0) {
            tracing::debug!(
                "Model package approval event was not accepted by the default event bus"
            );
        }
    }
}
