// SPDX-License-Identifier: CC0-1.0

//! How many job queues one SERVICE ENVIRONMENT serves: exactly one.
//!
//! A queue whose work runs through a service environment is the quota-management queue for
//! that environment — it is where the environment's capacity is shared out — so the
//! environment is attached to ONE such queue, and a create or an update that would attach a
//! second to the same environment is refused before anything is written, naming the
//! environment and the queue already holding it. Recorded behaviour: the second
//! `CreateJobQueue` ordering an attached environment answers the modelled `ClientException`
//! (HTTP 400) and no queue is created.

use super::*;

/// How AWS Batch states that the service environment a request orders already serves another
/// quota-management job queue: the environment's ARN and the ARN of the queue it is attached
/// to, both as this service holds them.
pub fn service_environment_already_attached_message(
    service_environment_arn: &str,
    job_queue_arn: &str,
) -> String {
    format!(
        "Service environment {service_environment_arn} is already attached to another quota \
         management job queue {job_queue_arn}."
    )
}

impl ComAmazonawsBatchAwsbatchv20160810State {
    /// The detail a request ordering these service environments is refused with, and `None`
    /// when every entry names an environment no OTHER queue is attached to.
    ///
    /// `order` is the RESOLVED order — each entry already normalised to the ARN of the
    /// environment it names ([`Self::resolve_service_environment_order`]) — and
    /// `reconfigured` is the queue the request reconfigures, whose own attachment is not a
    /// second one (a create reconfigures none). The entries are read in request order, so
    /// the refusal names the first environment that is already attached.
    pub fn service_environment_attached_elsewhere(
        &self,
        order: &[ServiceEnvironmentOrder],
        reconfigured: Option<&str>,
    ) -> Option<String> {
        for entry in order {
            let attached = self.job_queues.values().find(|queue| {
                Some(queue.name.as_str()) != reconfigured
                    && queue
                        .service_environment_order
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .any(|held| held.service_environment == entry.service_environment)
            });
            if let Some(queue) = attached {
                return Some(service_environment_already_attached_message(
                    &entry.service_environment,
                    &queue.arn,
                ));
            }
        }
        None
    }
}
