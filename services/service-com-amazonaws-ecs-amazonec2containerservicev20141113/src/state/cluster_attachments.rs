// SPDX-License-Identifier: CC0-1.0

//! What a CLUSTER reports as its ATTACHMENTS: the resources Amazon ECS provisioned for the
//! capacity providers associated with it.
//!
//! # The rule this module implements
//!
//! `Cluster$attachments`: "The resources attached to a cluster. When using a capacity provider
//! with a cluster, the capacity provider and associated resources are returned as cluster
//! attachments." The resource Amazon ECS provisions for a capacity provider over a caller's
//! Auto Scaling group is the managed scaling plan it holds on that group — the Amazon
//! ECS-owned target-tracking policy of [`super::managed_scaling_policy`] and the CloudWatch
//! alarms it is driven by — so:
//!
//! > a cluster reports ONE attachment per associated capacity provider Amazon ECS holds a
//! > managed scaling plan for, naming that provider and that plan, and reports none for a
//! > provider it provisioned nothing for.
//!
//! A provider whose managed scaling is off is provisioned nothing ("If managed scaling is off,
//! the user must manage the scaling of the Auto Scaling group"), so it attaches nothing; and an
//! association taken away, a provider deleted or its managed scaling turned off takes the
//! attachment with the plan it named.
//!
//! The attachment is therefore DERIVED from the plan that really exists: the reconciliation
//! below is handed the plans the managed-scaling pass holds in Amazon EC2 Auto Scaling's own
//! store, so a cluster never reports an attachment for a policy `DescribePolicies` would not
//! resolve. `Cluster$attachmentsStatus` is the state of that update rather than the attachment
//! itself ([`super::ClusterRecord::start_attachments_update`]), and is unchanged here.

use super::*;

/// `Attachment$type` of the managed scaling plan a capacity provider's association with a
/// cluster creates: the Auto Scaling plan Amazon ECS manages the group's capacity with, which
/// is what AWS reports such an attachment as. The member's own doc leaves the set open ("the
/// type of the attachment, such as `ElasticNetworkInterface`, `Service Connect`, and
/// `AmazonElasticBlockStorage`").
pub const ATTACHMENT_TYPE_AUTO_SCALING_PLAN: &str = "asp";

/// `Attachment$status` of such an attachment: the plan has been created, which is one of the
/// member's own values ("valid values are `PRECREATED`, `CREATED`, `ATTACHING`, `ATTACHED`,
/// `DETACHING`, `DETACHED`, `DELETED`, and `FAILED`").
pub const ATTACHMENT_STATUS_CREATED: &str = "CREATED";

/// The detail naming the capacity provider the plan was provisioned for.
pub const ATTACHMENT_DETAIL_CAPACITY_PROVIDER_NAME: &str = "capacityProviderName";

/// The detail naming the plan itself: the scaling policy Amazon ECS manages the group's
/// capacity with, as Amazon EC2 Auto Scaling holds it.
pub const ATTACHMENT_DETAIL_SCALING_PLAN_NAME: &str = "scalingPlanName";

/// ONE managed scaling plan Amazon ECS has provisioned: which cluster it was provisioned for,
/// which capacity provider it scales, and the name Amazon EC2 Auto Scaling holds it under.
///
/// Read off the policies the managed-scaling pass actually wrote
/// ([`super::settle_managed_scaling_policies`]), which is what keeps the attachment a cluster
/// reports and the policy that service reports in step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvisionedScalingPlan {
    /// The Region the cluster lives in — clusters are keyed by Region, so the plan names the
    /// pair rather than a bare name ([`super::cluster_scope`]).
    pub cluster_region: String,
    /// The cluster the provider reserves capacity for.
    pub cluster_name: String,
    /// The capacity provider the plan scales for.
    pub provider_name: String,
    /// The scaling policy Amazon ECS manages, by name.
    pub scaling_plan_name: String,
}

/// ONE attachment a cluster holds, as this store keeps it: the identity Amazon ECS minted for
/// it, and what it attaches.
///
/// The id is kept rather than recomputed, because `Attachment$id` is "the unique identifier for
/// the attachment": a plan that is re-targeted stays the same attachment, so a client reading
/// the cluster twice reads one identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusterAttachmentRecord {
    /// `Attachment$id`.
    pub id: String,
    /// The capacity provider this attachment is for.
    pub capacity_provider_name: String,
    /// The managed scaling plan it names.
    pub scaling_plan_name: String,
}

impl ClusterAttachmentRecord {
    /// This record as the modelled [`Attachment`] a describe reports.
    pub fn as_attachment(&self) -> Attachment {
        Attachment {
            id: Some(self.id.clone()),
            r#type: Some(ATTACHMENT_TYPE_AUTO_SCALING_PLAN.to_string()),
            status: Some(ATTACHMENT_STATUS_CREATED.to_string()),
            details: Some(vec![
                KeyValuePair {
                    name: Some(ATTACHMENT_DETAIL_CAPACITY_PROVIDER_NAME.to_string()),
                    value: Some(self.capacity_provider_name.clone()),
                },
                KeyValuePair {
                    name: Some(ATTACHMENT_DETAIL_SCALING_PLAN_NAME.to_string()),
                    value: Some(self.scaling_plan_name.clone()),
                },
            ]),
        }
    }
}

impl ClusterRecord {
    /// The resources attached to this cluster. `Cluster$attachments`: "When using a capacity
    /// provider with a cluster, the capacity provider and associated resources are returned as
    /// cluster attachments" — which, for a provider over a caller's Auto Scaling group, is the
    /// managed scaling plan Amazon ECS provisioned for it. A provider nothing was provisioned
    /// for attaches nothing, so the list is DERIVED from the plans this store holds rather than
    /// invented.
    pub fn attachments(&self) -> Vec<Attachment> {
        self.capacity_provider_attachments
            .iter()
            .map(ClusterAttachmentRecord::as_attachment)
            .collect()
    }
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Bring every cluster's attachments into line with the managed scaling plans Amazon ECS
    /// holds, `provisioned` being ALL of them for this account.
    ///
    /// Total rather than incremental, like the pass that hands it those plans: a cluster no
    /// plan was provisioned for reports no attachment, whatever it reported before, so an
    /// association removed or a provider retired takes its attachment away. An attachment that
    /// already states what its plan says keeps the identity it was minted with, so repeating
    /// the pass changes nothing a client can read.
    pub fn settle_cluster_attachments(&mut self, provisioned: &[ProvisionedScalingPlan]) {
        let keys: Vec<(String, String)> = self.clusters.keys().cloned().collect();
        for key in keys {
            let mut wanted: Vec<&ProvisionedScalingPlan> = provisioned
                .iter()
                .filter(|plan| plan.cluster_region == key.0 && plan.cluster_name == key.1)
                .collect();
            // One attachment per provider, in a settled order, so what a read reports does
            // not depend on how the pass happened to collect the plans.
            wanted.sort_by(|left, right| left.provider_name.cmp(&right.provider_name));
            let mut records: Vec<ClusterAttachmentRecord> = Vec::with_capacity(wanted.len());
            for plan in wanted {
                // The attachment this cluster already holds for the provider, if any: its id
                // is the one Amazon ECS minted, and the plan it names is rewritten onto it.
                let held = self.clusters.get(&key).and_then(|cluster| {
                    cluster
                        .capacity_provider_attachments
                        .iter()
                        .find(|held| held.capacity_provider_name == plan.provider_name)
                        .map(|held| held.id.clone())
                });
                let id = match held {
                    Some(id) => id,
                    None => self.next_attachment_id(),
                };
                records.push(ClusterAttachmentRecord {
                    id,
                    capacity_provider_name: plan.provider_name.clone(),
                    scaling_plan_name: plan.scaling_plan_name.clone(),
                });
            }
            if let Some(cluster) = self.clusters.get_mut(&key) {
                cluster.capacity_provider_attachments = records;
            }
        }
    }
}
