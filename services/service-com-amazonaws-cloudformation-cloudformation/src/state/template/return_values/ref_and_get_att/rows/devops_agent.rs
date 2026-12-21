// SPDX-License-Identifier: CC0-1.0

//! The Amazon Web Services DevOps Agent family's stand-in return values, carried in a file of
//! their own so that family's rows live together and [`super`] stays inside the line bound this
//! project holds a file to.

use super::*;

/// The DevOps Agent type names, the ARN forms and the attributes those rows are keyed by, which
/// live beside the arms that provision each resource.
use crate::state::provisioner::devops_agent_resources;

/// The stand-in `Ref` and `Fn::GetAtt` values of the DevOps Agent AGENT SPACE, of the
/// ASSOCIATION inside one and of the PRIVATE CONNECTION, computed off the table's own frame so
/// none of the three types' locals sit in it.
///
/// The AGENT SPACE: "Ref returns the AgentSpaceId" — the type's primary identifier and the
/// handle every agent-space API of that service takes — and `Fn::GetAtt` reads that id, the
/// space's ARN and the two instants of that service's clock. That service MINTS the id:
/// `CreateAgentSpace` takes the space's name, description and locale and no identifier at all,
/// answering an `agentSpaceId` of its own, so the id and the ARN here are STAND-INS of those
/// forms.
///
/// The ASSOCIATION: its `Ref` returns the pair that identifies a binding — the agent space it is
/// in and the `associationId` that service minted — and `Fn::GetAtt` reads that id, the space
/// holding it, the validation status that service reports it in and the two instants of its
/// clock. The space is a `Ref` the declaration states rather than anything these rules compute,
/// so the stand-in carries the space the declaration named beside an id derived from the
/// association's own name.
///
/// The PRIVATE CONNECTION: "Ref returns the Name" — the identity every call of that service on
/// one is addressed by, which is the name the declaration states — and `Fn::GetAtt` reads the
/// ARN built around it and the type the declared mode puts the connection in, both of which ARE
/// values these naming rules compute, beside the status that service settles its asynchronous
/// creation at, which is not.
///
/// Every other published attribute is one no naming rule can compute, so each stands here as
/// the document a not-yet-created resource publishes ([`service_assigned_document`]), and
/// `super::provisioning` re-points what is published here at what the create really answered
/// ([`super::provisioner::Provisioner::DevOpsAgentAgentSpace`] and the two arms beside it).
pub(super) fn devops_agent_stand_in(
    resource_type: &str,
    name: &str,
    region: &str,
    properties: &Value,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let (identity, published, computed) = match resource_type {
        devops_agent_resources::DEVOPSAGENT_AGENT_SPACE => {
            let agent_space_id = generated_uuid(resource_type, name);
            let arn = devops_agent_resources::devops_agent_space_arn(region, &agent_space_id);
            (
                agent_space_id.clone(),
                devops_agent_resources::DEVOPSAGENT_AGENT_SPACE_ATTRIBUTES,
                vec![
                    (devops_agent_resources::DEVOPSAGENT_ARN_ATTRIBUTE, arn),
                    (
                        devops_agent_resources::DEVOPSAGENT_AGENT_SPACE_ID_ATTRIBUTE,
                        agent_space_id,
                    ),
                ],
            )
        }
        devops_agent_resources::DEVOPSAGENT_ASSOCIATION => {
            let agent_space_id = properties
                .get(devops_agent_resources::DEVOPSAGENT_AGENT_SPACE_ID_ATTRIBUTE)
                .map(crate::state::provisioner::attribute_text)
                .unwrap_or_default();
            let association_id = generated_uuid(resource_type, name);
            (
                devops_agent_resources::association_identity(&agent_space_id, &association_id),
                devops_agent_resources::DEVOPSAGENT_ASSOCIATION_ATTRIBUTES,
                vec![
                    (
                        devops_agent_resources::DEVOPSAGENT_ASSOCIATION_ID_ATTRIBUTE,
                        association_id,
                    ),
                    (
                        devops_agent_resources::DEVOPSAGENT_AGENT_SPACE_ID_ATTRIBUTE,
                        agent_space_id,
                    ),
                ],
            )
        }
        _ => {
            let arn = devops_agent_resources::devops_agent_private_connection_arn(region, name);
            let mut computed = vec![(devops_agent_resources::DEVOPSAGENT_ARN_ATTRIBUTE, arn)];
            if let Some(connection_type) = declared_connection_type(properties) {
                computed.push((
                    devops_agent_resources::DEVOPSAGENT_TYPE_ATTRIBUTE,
                    connection_type,
                ));
            }
            (
                name.to_string(),
                devops_agent_resources::DEVOPSAGENT_PRIVATE_CONNECTION_ATTRIBUTES,
                computed,
            )
        }
    };
    for (attribute, value) in &computed {
        attributes.insert((*attribute).to_string(), value.clone());
    }
    for attribute in published
        .iter()
        .filter(|attribute| !computed.iter().any(|(computed, _)| computed == *attribute))
    {
        attributes.insert(
            (*attribute).to_string(),
            service_assigned_document(name, attribute),
        );
    }
    (identity, attributes)
}

/// The `PrivateConnectionType` the declared mode puts a connection in, or `None` for a
/// declaration that states no mode this emulator recognises.
///
/// The mode is a union of two members — "Service manages the Resource Gateway lifecycle" and
/// "Caller manages their own resource configuration" — and the type is which of the two the
/// declaration carries, so it is a value these naming rules compute rather than one that
/// service decides.
fn declared_connection_type(properties: &Value) -> Option<String> {
    let configuration = properties
        .get(DEVOPSAGENT_CONNECTION_CONFIGURATION_PROPERTY)?
        .as_object()?;
    if configuration.contains_key(DEVOPSAGENT_SERVICE_MANAGED_MEMBER) {
        return Some(DEVOPSAGENT_SERVICE_MANAGED_TYPE.to_string());
    }
    configuration
        .contains_key(DEVOPSAGENT_SELF_MANAGED_MEMBER)
        .then(|| DEVOPSAGENT_SELF_MANAGED_TYPE.to_string())
}

/// The property a private connection states its mode in, the two members that mode's union
/// carries as a template spells them, and the `PrivateConnectionType` each one puts the
/// connection in (the model's own `PrivateConnectionType` enum, `SERVICE_MANAGED` |
/// `SELF_MANAGED`).
const DEVOPSAGENT_CONNECTION_CONFIGURATION_PROPERTY: &str = "ConnectionConfiguration";
const DEVOPSAGENT_SERVICE_MANAGED_MEMBER: &str = "ServiceManaged";
const DEVOPSAGENT_SELF_MANAGED_MEMBER: &str = "SelfManaged";
const DEVOPSAGENT_SERVICE_MANAGED_TYPE: &str = "SERVICE_MANAGED";
const DEVOPSAGENT_SELF_MANAGED_TYPE: &str = "SELF_MANAGED";
