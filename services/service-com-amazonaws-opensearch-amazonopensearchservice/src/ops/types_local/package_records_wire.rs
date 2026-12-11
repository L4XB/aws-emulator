// SPDX-License-Identifier: CC0-1.0

//! The package records this service ANSWERS with — `PackageDetails`,
//! `DomainPackageDetails` and `PackageVersionHistory` — and the answers that carry
//! them.
//!
//! WHY THIS MODULE EXISTS. Each of those records carries a member whose UNSET state this
//! service reports as a null rather than as an absence:
//!
//! * `ErrorDetails` is "Additional information if the package is in an error state. Null
//!   otherwise" — the sentence the model carries on both `PackageDetails` and
//!   `DomainPackageDetails`
//!   (`smithy_query(query="doc",shape="PackageDetails",member="ErrorDetails")`). A client
//!   decides whether a package or an association is in an error state by reading that
//!   member, so it is written on every answer: as the error's details where there are
//!   some, and as an explicit null where there are none.
//! * `PackageVersionHistory$CommitMessage` is "a message associated with the package
//!   version when it was uploaded", and a version nothing uploaded a message for is
//!   reported with the member null rather than dropped, which is what the recorded
//!   history of a package the service publishes carries.
//!
//! `#[smithy_macros::smithy(shape = ...)]` writes an optional member only where it holds
//! a value, so "present and null" cannot be expressed through the derive, and the records
//! below carry their own serializer instead.
//!
//! Nothing else about these answers is restated here. Each answer WRAPS the generated
//! output shape, and every member is written against the member schema the generated
//! `*_SCHEMA` static already carries, looked up by the member name the model gives it
//! ([`super::member_schema`]) — so no wire name, no shape id and no member order lives in
//! this crate a second time, and a model refresh keeps being the one place they come
//! from.
//!
//! WHERE THIS MODULE IS DECLARED: `src/service.rs`, reached as
//! [`crate::service::types_local`]. `src/ops/types/mod.rs` carries `@generated`, so a
//! model refresh rewrites it from the model and lists only the modules the generator
//! rendered, which would drop a hand-authored module's `mod` line and stop the crate
//! building.

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::Schema;

use super::member_schema::{
    member, write_instant, write_record, write_record_or_null, write_text, write_text_or_null,
    write_texts,
};
use crate::ops::types::*;

/// `PackageDetails$ErrorDetails` and `DomainPackageDetails$ErrorDetails` — the one
/// member of either record whose documentation defines its unset state as a null, and
/// so the one written whatever the record holds.
const ERROR_DETAILS: &str = "ErrorDetails";

/// `PackageVersionHistory$CommitMessage`, written on the same terms: a version carrying
/// no message is reported with the member null rather than without it.
const COMMIT_MESSAGE: &str = "CommitMessage";

/// One package as this service reports it: every member `PackageDetails` declares, with
/// `ErrorDetails` written whatever the record holds.
pub struct PackageDetailsRecord<'a>(pub &'a PackageDetails);

impl SerializableStruct for PackageDetailsRecord<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let record = self.0;
        let m = |name: &str| member(PACKAGE_DETAILS_SCHEMA, "PackageDetails", name);
        // The model's own member order, so this answer is the derived one plus the
        // member the derive cannot write.
        write_text(s, m("PackageID")?, &record.package_id)?;
        write_text(s, m("PackageName")?, &record.package_name)?;
        write_text(s, m("PackageType")?, &record.package_type)?;
        write_text(s, m("PackageDescription")?, &record.package_description)?;
        write_text(s, m("PackageStatus")?, &record.package_status)?;
        write_instant(s, m("CreatedAt")?, &record.created_at)?;
        write_instant(s, m("LastUpdatedAt")?, &record.last_updated_at)?;
        write_text(
            s,
            m("AvailablePackageVersion")?,
            &record.available_package_version,
        )?;
        write_record_or_null(s, m(ERROR_DETAILS)?, &record.error_details)?;
        write_text(s, m("EngineVersion")?, &record.engine_version)?;
        write_record(
            s,
            m("AvailablePluginProperties")?,
            &record.available_plugin_properties,
        )?;
        write_record(
            s,
            m("AvailablePackageConfiguration")?,
            &record.available_package_configuration,
        )?;
        write_texts(s, m("AllowListedUserList")?, &record.allow_listed_user_list)?;
        write_text(s, m("PackageOwner")?, &record.package_owner)?;
        write_record(
            s,
            m("PackageVendingOptions")?,
            &record.package_vending_options,
        )?;
        write_record(
            s,
            m("PackageEncryptionOptions")?,
            &record.package_encryption_options,
        )
    }
}

/// One package/domain association as this service reports it, on the same terms.
pub struct DomainPackageDetailsRecord<'a>(pub &'a DomainPackageDetails);

impl SerializableStruct for DomainPackageDetailsRecord<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let record = self.0;
        let m = |name: &str| member(DOMAIN_PACKAGE_DETAILS_SCHEMA, "DomainPackageDetails", name);
        write_text(s, m("PackageID")?, &record.package_id)?;
        write_text(s, m("PackageName")?, &record.package_name)?;
        write_text(s, m("PackageType")?, &record.package_type)?;
        write_instant(s, m("LastUpdated")?, &record.last_updated)?;
        write_text(s, m("DomainName")?, &record.domain_name)?;
        write_text(s, m("DomainPackageStatus")?, &record.domain_package_status)?;
        write_text(s, m("PackageVersion")?, &record.package_version)?;
        write_texts(
            s,
            m("PrerequisitePackageIDList")?,
            &record.prerequisite_package_id_list,
        )?;
        write_text(s, m("ReferencePath")?, &record.reference_path)?;
        write_record_or_null(s, m(ERROR_DETAILS)?, &record.error_details)?;
        write_record(
            s,
            m("AssociationConfiguration")?,
            &record.association_configuration,
        )
    }
}

/// One entry of a package's version history, with `CommitMessage` written whatever the
/// version holds.
pub struct PackageVersionHistoryRecord<'a>(pub &'a PackageVersionHistory);

impl SerializableStruct for PackageVersionHistoryRecord<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let record = self.0;
        let m = |name: &str| member(PACKAGE_VERSION_HISTORY_SCHEMA, "PackageVersionHistory", name);
        write_text(s, m("PackageVersion")?, &record.package_version)?;
        write_text_or_null(s, m(COMMIT_MESSAGE)?, &record.commit_message)?;
        write_instant(s, m("CreatedAt")?, &record.created_at)?;
        write_record(s, m("PluginProperties")?, &record.plugin_properties)?;
        write_record(s, m("PackageConfiguration")?, &record.package_configuration)
    }
}

/// Write the one package record an answer carries, where it carries one.
fn write_package_details(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    held: &Option<PackageDetails>,
) -> Result<(), SerdeError> {
    if let Some(record) = held {
        s.write_struct(member, &PackageDetailsRecord(record))?;
    }
    Ok(())
}

/// Write one page of package records.
fn write_package_details_list(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    page: &[PackageDetails],
) -> Result<(), SerdeError> {
    s.write_list(member, &|items| {
        for record in page {
            items.write_struct(PACKAGE_DETAILS_SCHEMA, &PackageDetailsRecord(record))?;
        }
        Ok(())
    })
}

/// Write the one association record an answer carries, where it carries one.
fn write_domain_package_details(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    held: &Option<DomainPackageDetails>,
) -> Result<(), SerdeError> {
    if let Some(record) = held {
        s.write_struct(member, &DomainPackageDetailsRecord(record))?;
    }
    Ok(())
}

/// Write one page of association records.
fn write_domain_package_details_list(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    page: &[DomainPackageDetails],
) -> Result<(), SerdeError> {
    s.write_list(member, &|items| {
        for record in page {
            items.write_struct(
                DOMAIN_PACKAGE_DETAILS_SCHEMA,
                &DomainPackageDetailsRecord(record),
            )?;
        }
        Ok(())
    })
}

/// `CreatePackage`'s answer: the created package's record.
pub struct CreatePackageAnswer(pub CreatePackageOutput);

impl SerializableStruct for CreatePackageAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = member(
            CREATE_PACKAGE_OUTPUT_SCHEMA,
            "CreatePackageResponse",
            "PackageDetails",
        )?;
        write_package_details(s, m, &self.0.package_details)
    }
}

/// `UpdatePackage`'s answer: the revised package's record.
pub struct UpdatePackageAnswer(pub UpdatePackageOutput);

impl SerializableStruct for UpdatePackageAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = member(
            UPDATE_PACKAGE_OUTPUT_SCHEMA,
            "UpdatePackageResponse",
            "PackageDetails",
        )?;
        write_package_details(s, m, &self.0.package_details)
    }
}

/// `DeletePackage`'s answer: the released package's record.
pub struct DeletePackageAnswer(pub DeletePackageOutput);

impl SerializableStruct for DeletePackageAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = member(
            DELETE_PACKAGE_OUTPUT_SCHEMA,
            "DeletePackageResponse",
            "PackageDetails",
        )?;
        write_package_details(s, m, &self.0.package_details)
    }
}

/// `DescribePackages`'s answer: one page of the packages visible to the account, and
/// the token the next page is asked for with.
pub struct DescribePackagesAnswer(pub DescribePackagesOutput);

impl SerializableStruct for DescribePackagesAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = |name: &str| {
            member(
                DESCRIBE_PACKAGES_OUTPUT_SCHEMA,
                "DescribePackagesResponse",
                name,
            )
        };
        if let Some(page) = self.0.package_details_list.as_deref() {
            write_package_details_list(s, m("PackageDetailsList")?, page)?;
        }
        write_text(s, m("NextToken")?, &self.0.next_token)
    }
}

/// `GetPackageVersionHistory`'s answer: the package the history belongs to, one page of
/// it, and the token the next page is asked for with.
pub struct GetPackageVersionHistoryAnswer(pub GetPackageVersionHistoryOutput);

impl SerializableStruct for GetPackageVersionHistoryAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = |name: &str| {
            member(
                GET_PACKAGE_VERSION_HISTORY_OUTPUT_SCHEMA,
                "GetPackageVersionHistoryResponse",
                name,
            )
        };
        write_text(s, m("PackageID")?, &self.0.package_id)?;
        if let Some(page) = self.0.package_version_history_list.as_deref() {
            let member = m("PackageVersionHistoryList")?;
            s.write_list(member, &|items| {
                for record in page {
                    items.write_struct(
                        PACKAGE_VERSION_HISTORY_SCHEMA,
                        &PackageVersionHistoryRecord(record),
                    )?;
                }
                Ok(())
            })?;
        }
        write_text(s, m("NextToken")?, &self.0.next_token)
    }
}

/// `AssociatePackage`'s answer: the association's record.
pub struct AssociatePackageAnswer(pub AssociatePackageOutput);

impl SerializableStruct for AssociatePackageAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = member(
            ASSOCIATE_PACKAGE_OUTPUT_SCHEMA,
            "AssociatePackageResponse",
            "DomainPackageDetails",
        )?;
        write_domain_package_details(s, m, &self.0.domain_package_details)
    }
}

/// `AssociatePackages`'s answer: one record per package the call put on the domain.
pub struct AssociatePackagesAnswer(pub AssociatePackagesOutput);

impl SerializableStruct for AssociatePackagesAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = member(
            ASSOCIATE_PACKAGES_OUTPUT_SCHEMA,
            "AssociatePackagesResponse",
            "DomainPackageDetailsList",
        )?;
        if let Some(page) = self.0.domain_package_details_list.as_deref() {
            write_domain_package_details_list(s, m, page)?;
        }
        Ok(())
    }
}

/// `DissociatePackage`'s answer: the association the call took off the domain.
pub struct DissociatePackageAnswer(pub DissociatePackageOutput);

impl SerializableStruct for DissociatePackageAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = member(
            DISSOCIATE_PACKAGE_OUTPUT_SCHEMA,
            "DissociatePackageResponse",
            "DomainPackageDetails",
        )?;
        write_domain_package_details(s, m, &self.0.domain_package_details)
    }
}

/// `DissociatePackages`'s answer: one record per package the call took off the domain.
pub struct DissociatePackagesAnswer(pub DissociatePackagesOutput);

impl SerializableStruct for DissociatePackagesAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = member(
            DISSOCIATE_PACKAGES_OUTPUT_SCHEMA,
            "DissociatePackagesResponse",
            "DomainPackageDetailsList",
        )?;
        if let Some(page) = self.0.domain_package_details_list.as_deref() {
            write_domain_package_details_list(s, m, page)?;
        }
        Ok(())
    }
}

/// `ListPackagesForDomain`'s answer: one page of a domain's associations.
pub struct ListPackagesForDomainAnswer(pub ListPackagesForDomainOutput);

impl SerializableStruct for ListPackagesForDomainAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = |name: &str| {
            member(
                LIST_PACKAGES_FOR_DOMAIN_OUTPUT_SCHEMA,
                "ListPackagesForDomainResponse",
                name,
            )
        };
        if let Some(page) = self.0.domain_package_details_list.as_deref() {
            write_domain_package_details_list(s, m("DomainPackageDetailsList")?, page)?;
        }
        write_text(s, m("NextToken")?, &self.0.next_token)
    }
}

/// `ListDomainsForPackage`'s answer: one page of the domains a package is on.
pub struct ListDomainsForPackageAnswer(pub ListDomainsForPackageOutput);

impl SerializableStruct for ListDomainsForPackageAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = |name: &str| {
            member(
                LIST_DOMAINS_FOR_PACKAGE_OUTPUT_SCHEMA,
                "ListDomainsForPackageResponse",
                name,
            )
        };
        if let Some(page) = self.0.domain_package_details_list.as_deref() {
            write_domain_package_details_list(s, m("DomainPackageDetailsList")?, page)?;
        }
        write_text(s, m("NextToken")?, &self.0.next_token)
    }
}
