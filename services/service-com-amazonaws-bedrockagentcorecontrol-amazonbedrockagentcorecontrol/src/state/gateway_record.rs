// SPDX-License-Identifier: CC0-1.0

//! What ONE gateway record REPORTS: the statuses the clock drives it through, what its
//! children hold it back from, and the projections every read of a gateway renders it by.
//!
//! Moved here from [`crate::state`] unchanged, so the record's data and the questions asked
//! of it live beside each other and the module root stays readable. The module holds the
//! record's own inherent impl alone, so a handler reaches these methods on the record exactly
//! as it did before and nothing is re-exported.

use super::*;

impl GatewayRecord {
    /// Whether a deletion has been accepted for this gateway: it reports
    /// `DELETING` and the clock owes its removal.
    pub fn is_deleting(&self) -> bool {
        self.removal_due_at.is_some()
    }

    /// Whether any target is still ATTACHED to this gateway — a child the
    /// gateway cannot be destroyed out from under.
    ///
    /// A target whose own deletion has already been accepted is on its way out
    /// on the clock and is no longer attached: the caller has already asked for
    /// it to go, so it does not hold the gateway back.
    pub fn has_attached_targets(&self) -> bool {
        self.targets.values().any(|target| !target.is_deleting())
    }

    /// The status this gateway reports at `now`: the transition the clock owes
    /// materialised, or the transient status until it comes due.
    pub fn status_at(&self, now: SystemTime) -> &str {
        if now < self.settles_at {
            &self.transient_status
        } else {
            &self.settled_status
        }
    }

    /// The Region this gateway was created in, read off its own ARN — the one
    /// field of the record that carries it
    /// (`arn:aws:bedrock-agentcore:{region}:{account}:gateway/{gatewayId}`).
    ///
    /// What ties a gateway to the endpoint HOST it answers on: that host carries
    /// the Region, so a gateway created in one Region is not reachable through
    /// another Region's host.
    pub fn region(&self) -> Option<&str> {
        ::service_common::arn::region_of(&self.gateway_arn, ARN_SERVICE)
    }

    /// The endpoint this gateway ANNOUNCES to the client that made this request:
    /// the address this emulator ANSWERS on for that client
    /// ([`published_gateway_url`]), derived from the gateway's own id, the Region
    /// of its ARN and the protocol it speaks.
    ///
    /// Composed per REPORT rather than stored, because which address this emulator
    /// answers on is a property of the asking client and not of the gateway: a
    /// create answered for one kind of client would otherwise hand every later
    /// reader that client's address, which for a reader that resolves none of
    /// AWS's own hostnames is an address it cannot dial. Every operation that
    /// announces the endpoint therefore announces one its own caller can reach,
    /// and a client that reads one gateway twice from the same endpoint sees one
    /// URL.
    pub fn announced_url(&self, parts: &::http::request::Parts, served_base: &str) -> String {
        published_gateway_url(
            parts,
            served_base,
            self.region().unwrap_or_default(),
            &self.gateway_id,
            self.protocol_type.as_deref(),
        )
    }

    /// This gateway as `CreateGateway`'s response envelope, publishing the endpoint
    /// the gateway is assigned ([`Self::announced_url`]).
    ///
    /// `CreateGatewayResponse` and `GetGatewayResponse` declare the SAME members,
    /// so both envelopes are rendered from the one stored record here rather than
    /// in either handler: a member the create reports and the read does not (or
    /// reports differently) would be a difference no stored state justifies.
    pub fn create_output(
        &self,
        now: SystemTime,
        parts: &::http::request::Parts,
        served_base: &str,
    ) -> CreateGatewayOutput {
        CreateGatewayOutput {
            gateway_arn: self.gateway_arn.clone(),
            gateway_id: self.gateway_id.clone(),
            gateway_url: Some(self.announced_url(parts, served_base)),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            status: self.status_at(now).to_string(),
            // Reported only for a status that HAS a reason; a gateway this
            // emulator drives reaches READY, which has none.
            status_reasons: None,
            name: self.name.clone(),
            description: self.description.clone(),
            role_arn: Some(self.role_arn.clone()),
            protocol_type: self.protocol_type.clone(),
            protocol_configuration: self.protocol_configuration.clone(),
            authorizer_type: self.authorizer_type.clone(),
            authorizer_configuration: self.authorizer_configuration.clone(),
            kms_key_arn: self.kms_key_arn.clone(),
            // `UpdateGateway` is the only call of this service that carries a
            // custom transform or a WAF configuration, so a gateway reports what
            // the last update stored it with, and none until one does.
            custom_transform_configuration: self.custom_transform_configuration.clone(),
            interceptor_configurations: self.interceptor_configurations.clone(),
            policy_engine_configuration: self.policy_engine_configuration.clone(),
            workload_identity_details: self.workload_identity_details.clone(),
            exception_level: self.exception_level.clone(),
            // No member of any request this service models names a web ACL, so a
            // gateway is associated with none.
            web_acl_arn: None,
            waf_configuration: self.waf_configuration.clone(),
            domain_override: self.domain_override.clone(),
            workload_identity_template_arn: self.workload_identity_template_arn.clone(),
        }
    }

    /// This gateway as `GetGateway`'s response envelope — the same members
    /// [`Self::create_output`] renders, read off the same record.
    pub fn get_output(
        &self,
        now: SystemTime,
        parts: &::http::request::Parts,
        served_base: &str,
    ) -> GetGatewayOutput {
        let created = self.create_output(now, parts, served_base);
        GetGatewayOutput {
            gateway_arn: created.gateway_arn,
            gateway_id: created.gateway_id,
            gateway_url: created.gateway_url,
            created_at: created.created_at,
            updated_at: created.updated_at,
            status: created.status,
            status_reasons: created.status_reasons,
            name: created.name,
            description: created.description,
            role_arn: created.role_arn,
            protocol_type: created.protocol_type,
            protocol_configuration: created.protocol_configuration,
            authorizer_type: created.authorizer_type,
            authorizer_configuration: created.authorizer_configuration,
            kms_key_arn: created.kms_key_arn,
            custom_transform_configuration: created.custom_transform_configuration,
            interceptor_configurations: created.interceptor_configurations,
            policy_engine_configuration: created.policy_engine_configuration,
            workload_identity_details: created.workload_identity_details,
            exception_level: created.exception_level,
            web_acl_arn: created.web_acl_arn,
            waf_configuration: created.waf_configuration,
            domain_override: created.domain_override,
            workload_identity_template_arn: created.workload_identity_template_arn,
        }
    }

    /// This gateway as `UpdateGateway`'s response envelope — the same members
    /// [`Self::create_output`] renders, so an update reports exactly the record it
    /// just wrote and a later `GetGateway` cannot differ from it.
    pub fn update_output(
        &self,
        now: SystemTime,
        parts: &::http::request::Parts,
        served_base: &str,
    ) -> UpdateGatewayOutput {
        let created = self.create_output(now, parts, served_base);
        UpdateGatewayOutput {
            gateway_arn: created.gateway_arn,
            gateway_id: created.gateway_id,
            gateway_url: created.gateway_url,
            created_at: created.created_at,
            updated_at: created.updated_at,
            status: created.status,
            status_reasons: created.status_reasons,
            name: created.name,
            description: created.description,
            role_arn: created.role_arn,
            protocol_type: created.protocol_type,
            protocol_configuration: created.protocol_configuration,
            authorizer_type: created.authorizer_type,
            authorizer_configuration: created.authorizer_configuration,
            kms_key_arn: created.kms_key_arn,
            custom_transform_configuration: created.custom_transform_configuration,
            interceptor_configurations: created.interceptor_configurations,
            policy_engine_configuration: created.policy_engine_configuration,
            workload_identity_details: created.workload_identity_details,
            exception_level: created.exception_level,
            web_acl_arn: created.web_acl_arn,
            waf_configuration: created.waf_configuration,
            domain_override: created.domain_override,
            workload_identity_template_arn: created.workload_identity_template_arn,
        }
    }

    /// This gateway as one entry of a gateway listing (`GatewaySummary`), with the
    /// status the clock owes it at `now` — the same status `GetGateway` reports,
    /// off the same record, so a listing cannot drift from a read.
    pub fn summary(&self, now: SystemTime) -> GatewaySummary {
        GatewaySummary {
            gateway_id: self.gateway_id.clone(),
            name: self.name.clone(),
            status: self.status_at(now).to_string(),
            description: self.description.clone(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            authorizer_type: self.authorizer_type.clone(),
            protocol_type: self.protocol_type.clone(),
            workload_identity_template_arn: self.workload_identity_template_arn.clone(),
        }
    }
}
