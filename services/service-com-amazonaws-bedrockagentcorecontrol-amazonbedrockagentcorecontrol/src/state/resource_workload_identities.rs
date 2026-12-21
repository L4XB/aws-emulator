// SPDX-License-Identifier: CC0-1.0

//! The workload identity a RESOURCE of this account runs under: the one an agent runtime's,
//! a gateway's and a payment manager's create each report in `workloadIdentityDetails`.
//!
//! A create that reports such an identity MINTS it, so the identity is written into the
//! account's workload-identity directory — the one store this service resolves an identity by
//! name from, which this plane's own `GetWorkloadIdentity` and `ListWorkloadIdentities` report
//! and which the AgentCore identity plane's token mints resolve a `workloadName` against.
//! Reporting the ARN without writing the record would publish an identifier nothing of this
//! account answers to, and a workload token could never be obtained under it.
//!
//! The identity is minted 1:1 with the resource and named by the resource's own identifier,
//! which is the name [`workload_identity_arn`] ends the ARN in, so the name a later caller
//! reads out of that ARN is the name the directory holds it under.
//!
//! The store this writes into grows by at most one record per resource created, so it stays
//! bounded by the resource families' own ceilings ([`MAX_AGENT_RUNTIMES`], [`MAX_GATEWAYS`],
//! [`MAX_PAYMENT_MANAGERS`]) — each checked before its create reaches this — beside the
//! identities [`MAX_WORKLOAD_IDENTITIES`] bounds a caller's own creates to.

use super::*;

impl ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState {
    /// Mint the workload identity `name` for the resource a create is minting, and answer the
    /// `workloadIdentityDetails` that resource reports it under.
    ///
    /// A name the directory already holds keeps the record it holds: an identity is addressed
    /// by its name alone, so there is one identity under a name, and a resource's create does
    /// not rewrite what a caller's own `CreateWorkloadIdentity` put there.
    pub fn materialise_workload_identity(
        &mut self,
        region: &str,
        name: &str,
        at: SystemTime,
    ) -> WorkloadIdentityDetails {
        let workload_identity_arn = workload_identity_arn(region, name);
        self.workload_identities
            .entry(name.to_string())
            .or_insert_with(|| WorkloadIdentityRecord {
                name: name.to_string(),
                workload_identity_arn: workload_identity_arn.clone(),
                // An identity minted for a resource holds no return URL of its own: only a
                // create or an update of the identity itself supplies one.
                allowed_resource_oauth2_return_urls: Vec::new(),
                // The tags a create carries are the RESOURCE's, which that resource's own
                // record holds; this identity is tagged by nothing until the tag plane
                // writes on it.
                tags: BTreeMap::new(),
                created_at: at,
                updated_at: at,
            });
        WorkloadIdentityDetails {
            workload_identity_arn,
        }
    }
}
