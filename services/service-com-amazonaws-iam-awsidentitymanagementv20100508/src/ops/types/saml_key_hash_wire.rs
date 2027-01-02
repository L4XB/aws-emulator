// SPDX-License-Identifier: CC0-1.0

//! The response a read of a SAML provider answers with, as the WIRE carries it: the element its
//! KEY HASHES travel under, and the entry each one pairs.
//!
//! WHY THIS MODULE EXISTS. `#[smithy_macros::smithy(shape = ...)]` derives a structure's
//! `Schema`, its member schemas and its serializer from the on-disk model, and the element each
//! member occupies on the awsQuery wire is that member's `@xmlName`, else its member name. IAM
//! serves the key hashes of a SAML provider under `SAMLKeyHash` — one `<member>` per identity
//! provider issuer — while the model declares the member as `SAMLKeyHashes` and gives it no
//! `@xmlName` (`smithy_query(query="shape", shape="GetSAMLProviderResponse")`), so the derive
//! puts the list under an element no client of this API reads. A `Schema` renames an element
//! through `with_xml_name`, which cannot be reached through the derive without the trait being in
//! the model — so this module emits for `GetSAMLProviderResponse` the same items the derive emits
//! (one member schema per member, at the index the model gives it, the struct `SCHEMA`, the
//! `GET_SAML_PROVIDER_OUTPUT_SCHEMA` static the operation names and `SerializableStruct`), with
//! that one element named as IAM names it on the wire. A model refresh that carries the
//! `@xmlName` only has to put the derive back.
//!
//! WHAT IS DELIBERATELY ABSENT, for the same reason the derive's own output would be inert here:
//! the constraint traits (the validating walk runs on operation INPUTS only, and this structure is
//! output-only), the `@http` chain (baked on only for an operation's input), `@jsonName` (no
//! member of this shape declares one, and this service speaks awsQuery), and a deserializer
//! (nothing reads this response back off the wire). The list layout the XML writer reads is the
//! Smithy default for every list here — wrapped, with `member` items — which is what a member
//! carrying no layout trait already gets.
//!
//! Nothing here decides a VALUE: every member is written from what the store holds for the
//! provider the request named (`crate::ops::get_saml_provider`), and the hashes themselves are
//! derived from the stored metadata document when it is uploaded
//! (`crate::state::saml_key_hashes`).

#[allow(unused_imports)]
use super::*;

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};

smithy_macros::smithy_model!("smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json");

/// The namespace this service's shapes sit in.
const MODEL_NAMESPACE: &str = "com.amazonaws.iam";

/// The element IAM carries a SAML provider's key hashes under on the awsQuery wire — the element
/// the recorded response names them by, which is one character short of the member the model
/// declares for them.
const KEY_HASH_ELEMENT: &str = "SAMLKeyHash";

/// One issuer of a SAML provider's metadata document with the hashes of the signing keys that
/// document publishes for it.
#[smithy_macros::smithy(shape = "com.amazonaws.iam#SAMLKeyHashEntry")]
#[derive(Debug, Clone, Default)]
pub struct SAMLKeyHashEntry {
    /// "The issuer URL of the SAML identity provider that the key hashes are associated with"
    /// (`SAMLKeyHashEntry$IssuerURL`).
    pub issuer_url: Option<String>,
    /// "The list of key hashes for the SAML identity provider issuer"
    /// (`SAMLKeyHashEntry$KeyHashes`).
    pub key_hashes: Option<Vec<String>>,
}

/// "Contains the response to a successful GetSAMLProvider request" (`GetSAMLProviderResponse`).
///
/// Every member is the model's own, at the index the model gives it; only the element the key
/// hashes travel under departs from the member name, and it departs from it the way IAM's own
/// wire does ([`KEY_HASH_ELEMENT`]).
#[derive(Debug, Clone, Default)]
pub struct GetSAMLProviderOutput {
    pub saml_provider_uuid: Option<String>,
    pub saml_metadata_document: Option<String>,
    pub context_provider: Option<ContextProvider>,
    /// "The key hashes associated with the SAML provider, grouped by identity provider issuer"
    /// (`GetSAMLProviderResponse$SAMLKeyHashes`): one entry per issuer the stored metadata
    /// document names, empty for a document that publishes no key to identify. Reported either
    /// way, because the member is the report of what the document publishes.
    pub saml_key_hashes: Option<Vec<SAMLKeyHashEntry>>,
    pub create_date: Option<::aws_smithy_types::DateTime>,
    pub valid_until: Option<::aws_smithy_types::DateTime>,
    pub tags: Option<Vec<Tag>>,
    pub assertion_encryption_mode: Option<String>,
    pub private_key_list: Option<Vec<SAMLPrivateKey>>,
    pub identity_center_instance_arn: Option<String>,
    pub identity_store_arn: Option<String>,
}

impl GetSAMLProviderOutput {
    /// One member of this response, as the codegen emits a member schema: its shape id, its wire
    /// name, its shape type and its index in the model's member list.
    const fn member(
        id: &'static str,
        name: &'static str,
        shape_type: ShapeType,
        index: usize,
    ) -> Schema {
        Schema::new_member(
            ShapeId::from_static(id, MODEL_NAMESPACE, name),
            shape_type,
            name,
            index,
        )
    }

    pub const M_SAML_PROVIDER_UUID: Schema = Self::member(
        "com.amazonaws.iam#GetSAMLProviderResponse$SAMLProviderUUID",
        "SAMLProviderUUID",
        ShapeType::String,
        0,
    );
    pub const M_SAML_METADATA_DOCUMENT: Schema = Self::member(
        "com.amazonaws.iam#GetSAMLProviderResponse$SAMLMetadataDocument",
        "SAMLMetadataDocument",
        ShapeType::String,
        1,
    );
    pub const M_CONTEXT_PROVIDER: Schema = Self::member(
        "com.amazonaws.iam#GetSAMLProviderResponse$ContextProvider",
        "ContextProvider",
        ShapeType::Structure,
        2,
    );
    /// The key hashes, under the element IAM serves them as rather than under the member name the
    /// model spells — the one departure in this shape ([`KEY_HASH_ELEMENT`]).
    pub const M_SAML_KEY_HASHES: Schema = Self::member(
        "com.amazonaws.iam#GetSAMLProviderResponse$SAMLKeyHashes",
        "SAMLKeyHashes",
        ShapeType::List,
        3,
    )
    .with_xml_name(KEY_HASH_ELEMENT);
    pub const M_CREATE_DATE: Schema = Self::member(
        "com.amazonaws.iam#GetSAMLProviderResponse$CreateDate",
        "CreateDate",
        ShapeType::Timestamp,
        4,
    );
    pub const M_VALID_UNTIL: Schema = Self::member(
        "com.amazonaws.iam#GetSAMLProviderResponse$ValidUntil",
        "ValidUntil",
        ShapeType::Timestamp,
        5,
    );
    pub const M_TAGS: Schema = Self::member(
        "com.amazonaws.iam#GetSAMLProviderResponse$Tags",
        "Tags",
        ShapeType::List,
        6,
    );
    pub const M_ASSERTION_ENCRYPTION_MODE: Schema = Self::member(
        "com.amazonaws.iam#GetSAMLProviderResponse$AssertionEncryptionMode",
        "AssertionEncryptionMode",
        ShapeType::String,
        7,
    );
    pub const M_PRIVATE_KEY_LIST: Schema = Self::member(
        "com.amazonaws.iam#GetSAMLProviderResponse$PrivateKeyList",
        "PrivateKeyList",
        ShapeType::List,
        8,
    );
    pub const M_IDENTITY_CENTER_INSTANCE_ARN: Schema = Self::member(
        "com.amazonaws.iam#GetSAMLProviderResponse$IdentityCenterInstanceArn",
        "IdentityCenterInstanceArn",
        ShapeType::String,
        9,
    );
    pub const M_IDENTITY_STORE_ARN: Schema = Self::member(
        "com.amazonaws.iam#GetSAMLProviderResponse$IdentityStoreArn",
        "IdentityStoreArn",
        ShapeType::String,
        10,
    );

    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.iam#GetSAMLProviderResponse",
            MODEL_NAMESPACE,
            "GetSAMLProviderResponse",
        ),
        ShapeType::Structure,
        &[
            &Self::M_SAML_PROVIDER_UUID,
            &Self::M_SAML_METADATA_DOCUMENT,
            &Self::M_CONTEXT_PROVIDER,
            &Self::M_SAML_KEY_HASHES,
            &Self::M_CREATE_DATE,
            &Self::M_VALID_UNTIL,
            &Self::M_TAGS,
            &Self::M_ASSERTION_ENCRYPTION_MODE,
            &Self::M_PRIVATE_KEY_LIST,
            &Self::M_IDENTITY_CENTER_INSTANCE_ARN,
            &Self::M_IDENTITY_STORE_ARN,
        ],
    );
}

/// The schema the `GetSAMLProvider` operation names as its output, under the name the codegen
/// gives it, so the generated `impl Operation` resolves it unchanged.
pub static GET_SAML_PROVIDER_OUTPUT_SCHEMA: &Schema = &GetSAMLProviderOutput::SCHEMA;

impl SerializableStruct for GetSAMLProviderOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        if let Some(value) = self.saml_provider_uuid.as_ref() {
            s.write_string(&Self::M_SAML_PROVIDER_UUID, value.as_str())?;
        }
        if let Some(value) = self.saml_metadata_document.as_ref() {
            s.write_string(&Self::M_SAML_METADATA_DOCUMENT, value.as_str())?;
        }
        if let Some(value) = self.context_provider.as_ref() {
            s.write_struct(&Self::M_CONTEXT_PROVIDER, value)?;
        }
        if let Some(value) = self.saml_key_hashes.as_ref() {
            s.write_list(&Self::M_SAML_KEY_HASHES, &|items| {
                for entry in value.iter() {
                    items.write_struct(&SAMLKeyHashEntry::SCHEMA, entry)?;
                }
                Ok(())
            })?;
        }
        if let Some(value) = self.create_date.as_ref() {
            s.write_timestamp(&Self::M_CREATE_DATE, value)?;
        }
        if let Some(value) = self.valid_until.as_ref() {
            s.write_timestamp(&Self::M_VALID_UNTIL, value)?;
        }
        if let Some(value) = self.tags.as_ref() {
            s.write_list(&Self::M_TAGS, &|items| {
                for tag in value.iter() {
                    items.write_struct(&Tag::SCHEMA, tag)?;
                }
                Ok(())
            })?;
        }
        if let Some(value) = self.assertion_encryption_mode.as_ref() {
            s.write_string(&Self::M_ASSERTION_ENCRYPTION_MODE, value.as_str())?;
        }
        if let Some(value) = self.private_key_list.as_ref() {
            s.write_list(&Self::M_PRIVATE_KEY_LIST, &|items| {
                for key in value.iter() {
                    items.write_struct(&SAMLPrivateKey::SCHEMA, key)?;
                }
                Ok(())
            })?;
        }
        if let Some(value) = self.identity_center_instance_arn.as_ref() {
            s.write_string(&Self::M_IDENTITY_CENTER_INSTANCE_ARN, value.as_str())?;
        }
        if let Some(value) = self.identity_store_arn.as_ref() {
            s.write_string(&Self::M_IDENTITY_STORE_ARN, value.as_str())?;
        }
        Ok(())
    }
}
