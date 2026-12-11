// SPDX-License-Identifier: CC0-1.0

//! The published instance-type catalog entry this service ANSWERS with —
//! `InstanceTypeDetails` — and the answer that carries a page of them.
//!
//! WHY THIS MODULE EXISTS. `InstanceTypeDetails$AvailabilityZones` is "the supported
//! Availability Zones for the instance type", which the catalog reports only for a read
//! that asked for them (`RetrieveAZs`) — and a read that did not ask is answered the
//! member as a null rather than without it, which is what the recorded listing of this
//! catalog carries for every entry. A client that reads `entry.AvailabilityZones` can
//! then tell "this read asked for no zones" from "the member was not reported at all",
//! and one that checks the entry against the modelled shape finds the shape it expects.
//!
//! `#[smithy_macros::smithy(shape = ...)]` writes an optional member only where it holds
//! a value, so "present and null" cannot be expressed through the derive, and the entry
//! below carries its own serializer instead — on the same terms as the package records
//! beside it ([`super::package_records_wire`]).
//!
//! Every member is written against the member schema the generated `*_SCHEMA` static
//! already carries, looked up by the member name the model gives it
//! ([`super::member_schema`]), so no wire name and no member order lives in this crate a
//! second time.

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};

use super::member_schema::{member, write_flag, write_text, write_texts, write_texts_or_null};
use crate::ops::types::*;

/// `InstanceTypeDetails$AvailabilityZones` — the member written whatever the entry
/// holds, for the reason this module exists.
const AVAILABILITY_ZONES: &str = "AvailabilityZones";

/// One instance type of the published catalog as this service reports it: every member
/// `InstanceTypeDetails` declares, with `AvailabilityZones` written whatever the entry
/// holds.
pub struct InstanceTypeDetailsRecord<'a>(pub &'a InstanceTypeDetails);

impl SerializableStruct for InstanceTypeDetailsRecord<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let entry = self.0;
        let m = |name: &str| member(INSTANCE_TYPE_DETAILS_SCHEMA, "InstanceTypeDetails", name);
        // The model's own member order, so this answer is the derived one plus the
        // member the derive cannot write.
        write_text(s, m("InstanceType")?, &entry.instance_type)?;
        write_flag(s, m("EncryptionEnabled")?, entry.encryption_enabled)?;
        write_flag(s, m("CognitoEnabled")?, entry.cognito_enabled)?;
        write_flag(s, m("AppLogsEnabled")?, entry.app_logs_enabled)?;
        write_flag(
            s,
            m("AdvancedSecurityEnabled")?,
            entry.advanced_security_enabled,
        )?;
        write_flag(s, m("WarmEnabled")?, entry.warm_enabled)?;
        write_texts(s, m("InstanceRole")?, &entry.instance_role)?;
        write_texts_or_null(s, m(AVAILABILITY_ZONES)?, &entry.availability_zones)
    }
}

/// `ListInstanceTypeDetails`'s answer: one page of the catalog, and the token the next
/// page is asked for with.
pub struct ListInstanceTypeDetailsAnswer(pub ListInstanceTypeDetailsOutput);

impl SerializableStruct for ListInstanceTypeDetailsAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = |name: &str| {
            member(
                LIST_INSTANCE_TYPE_DETAILS_OUTPUT_SCHEMA,
                "ListInstanceTypeDetailsResponse",
                name,
            )
        };
        if let Some(page) = self.0.instance_type_details.as_deref() {
            let member = m("InstanceTypeDetails")?;
            s.write_list(member, &|items| {
                for entry in page {
                    items.write_struct(
                        INSTANCE_TYPE_DETAILS_SCHEMA,
                        &InstanceTypeDetailsRecord(entry),
                    )?;
                }
                Ok(())
            })?;
        }
        write_text(s, m("NextToken")?, &self.0.next_token)
    }
}
