// SPDX-License-Identifier: CC0-1.0

//! The dataflows of a contact's pass, as a read of that contact reports them.
//!
//! One concern of [`super`]: the `DataflowDetail` one dataflow edge of a contact's wiring
//! is described by ([`dataflow_detail`]), the end of a dataflow one `ConfigArn` of that
//! edge names ([`dataflow_end`]) and the `dataflowId` that dataflow is addressed by
//! ([`dataflow_id`]).

use super::*;

/// What one end of a dataflow edge reports, before it is placed in the `Source` or the
/// `Destination` the edge wired it to — the two shapes carry the same three facts about
/// the config, under a region member each names differently.
pub(super) struct DataflowEnd {
    pub(super) config_type: String,
    pub(super) config_id: String,
    pub(super) config_details: Option<ConfigDetails>,
    pub(super) region: String,
}

/// One dataflow edge of `contact`'s pass as a `DataflowDetail`: its first `ConfigArn` is
/// the dataflow's SOURCE and its second the DESTINATION (a `DataflowEdge` is a list of
/// exactly two — `smithy_query(query="shape", shape="DataflowEdge")`).
///
/// Each end is described by the parameters THIS contact's pass is flown with
/// ([`ComAmazonawsGroundstationGroundstationState::contact_config_data`]), so a config
/// updated after the contact was scheduled does not move what it reports.
///
/// `dataflowId` is the id that dataflow is addressed by ([`dataflow_id`]), and
/// `errorMessage` carries nothing: no dataflow has run in this emulator, so none has
/// failed.
pub(super) fn dataflow_detail(
    state: &ComAmazonawsGroundstationGroundstationState,
    contact: &Contact,
    position: usize,
    edge: &[String],
) -> DataflowDetail {
    let source = edge
        .first()
        .and_then(|arn| dataflow_end(state, contact, arn))
        .map(|end| Source {
            config_type: Some(end.config_type),
            config_id: Some(end.config_id),
            config_details: end.config_details,
            dataflow_source_region: Some(end.region),
        });
    let destination = edge
        .get(1)
        .and_then(|arn| dataflow_end(state, contact, arn))
        .map(|end| Destination {
            config_type: Some(end.config_type),
            config_id: Some(end.config_id),
            config_details: end.config_details,
            dataflow_destination_region: Some(end.region),
        });
    DataflowDetail {
        source,
        destination,
        error_message: None,
        dataflow_id: Some(dataflow_id(contact, position, edge)),
    }
}

/// The `Uuid` the dataflow at `position` of the wiring `contact`'s pass is flown through
/// is addressed by — "the UUID of the dataflow" (`smithy_query(query="shape",
/// shape="DataflowDetail")`).
///
/// DERIVED from the contact that flies the dataflow and from the edge that defines it —
/// its place in that contact's wiring and the `ConfigArn` of each of its ends
/// ([`derived_uuid`]) — rather than minted while the answer is being built:
///
/// * a dataflow is addressed by one id for as long as it is wired the way it is, so every
///   read of a contact's dataflows reports the same ids and asking changes nothing a later
///   caller sees;
/// * each dataflow of one pass gets an id of its own, even where a wiring joins the same
///   two configs twice; and
/// * two contacts flown through the same wiring each fly dataflows of their own, so
///   neither is addressed by the other's ids.
fn dataflow_id(contact: &Contact, position: usize, edge: &[String]) -> String {
    let position = position.to_string();
    let mut parts = vec![contact.contact_id.as_str(), position.as_str()];
    parts.extend(edge.iter().map(String::as_str));
    derived_uuid(&parts)
}

/// The end of a dataflow the `ConfigArn` `arn` names, or `None` when `arn` addresses no
/// config at all.
///
/// The type and the id are the ARN's own ([`config_arn_parts`]), so an edge is reported by
/// the config it names rather than echoed back whole. The details are built from the
/// parameters `contact`'s pass is flown with
/// ([`ComAmazonawsGroundstationGroundstationState::contact_config_data`]) — the config's
/// own until an update of it replaced them — for the
/// three capability types `ConfigDetails` has a member for — "additional details for a
/// `Config`, if type is `dataflow-endpoint` or `antenna-downlink-demod-decode`", plus
/// `s3RecordingDetails` (`smithy_query(query="shape", shape="ConfigDetails")`) — and absent
/// for every other type, which that union can say nothing about:
///
/// * `dataflow-endpoint`: the endpoint of this account the config names, as the dataflow
///   endpoint group that holds it stored it; absent when no group holds one by that name,
///   since there is then no endpoint to describe.
/// * `antenna-downlink-demod-decode`: the output node the EDGE is wired to, which is the
///   node segment of the ARN it named ([`config_arn_node`]); absent when the edge named the
///   config as a whole.
/// * `s3-recording`: the bucket the config records to, and the key template it records
///   under — the config's own `prefix`, which is the template the keys of that recording
///   are built from.
///
/// The region is where that end of the dataflow sits: a `dataflow-endpoint` config may
/// place its endpoint in a region of its own (`dataflowEndpointRegion`), and every other
/// end is at the region the contact itself was reserved in.
pub(super) fn dataflow_end(
    state: &ComAmazonawsGroundstationGroundstationState,
    contact: &Contact,
    arn: &str,
) -> Option<DataflowEnd> {
    let (config_type, config_id) = config_arn_parts(arn)?;
    let contact_region = contact.region.as_str();
    let config_data = state.contact_config_data(contact, arn);

    let config_details = match config_data {
        Some(ConfigTypeData::dataflowEndpointConfig(endpoint_config)) => state
            .dataflow_endpoint(&endpoint_config.dataflow_endpoint_name)
            .map(ConfigDetails::endpointDetails),
        Some(ConfigTypeData::antennaDownlinkDemodDecodeConfig(_)) => {
            config_arn_node(arn).map(|output_node| {
                ConfigDetails::antennaDemodDecodeDetails(AntennaDemodDecodeDetails {
                    output_node: Some(output_node),
                })
            })
        }
        Some(ConfigTypeData::s3RecordingConfig(recording)) => {
            Some(ConfigDetails::s3RecordingDetails(S3RecordingDetails {
                bucket_arn: Some(recording.bucket_arn.clone()),
                key_template: recording.prefix.clone(),
            }))
        }
        _ => None,
    };

    let region = match config_data {
        Some(ConfigTypeData::dataflowEndpointConfig(endpoint_config)) => endpoint_config
            .dataflow_endpoint_region
            .clone()
            .unwrap_or_else(|| contact_region.to_string()),
        _ => contact_region.to_string(),
    };

    Some(DataflowEnd {
        config_type,
        config_id,
        config_details,
        region,
    })
}
