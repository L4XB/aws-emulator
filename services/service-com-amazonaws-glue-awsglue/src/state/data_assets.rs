// SPDX-License-Identifier: CC0-1.0

//! The metadata records of this service's data-asset surface: form types, asset types,
//! assets, glossaries and glossary terms, with the refusals each miss answers with.

use super::*;

/// The two modelled shapes of an asset's ITERABLE forms this module's records are built from:
/// the entry a read of the asset reports one in, and one item inside one. The shapes `state.rs`
/// itself imports do not include these, so they are named here, beside the records that hold
/// them ([`AssetIterableForm`]).
use crate::ops::types::{IterableFormEntry, IterableFormItem};

/// Whether an `UpdateWorkflow` request names a member of the workflow to change at all.
///
/// Every member of that request other than the `Name` addressing the workflow is optional,
/// so a request carrying none of them asks for no change: nothing is written, so the
/// workflow's `LastModifiedOn` stays where the last write that did change something put it
/// — the same way an `UpdateCrawler` naming no member leaves its crawler's `LastUpdated`
/// alone ([`crawler_update_names_a_change`]). Written as an exhaustive destructuring so a
/// member added to the request shape cannot be silently left out of the answer.
pub fn workflow_update_names_a_change(input: &UpdateWorkflowInput) -> bool {
    let UpdateWorkflowInput {
        name: _,
        description,
        default_run_properties,
        max_concurrent_runs,
    } = input;

    description.is_some() || default_run_properties.is_some() || max_concurrent_runs.is_some()
}

/// The refusal BODY the metadata catalog behind this API's front end writes for a refusal whose
/// class is the WHOLE statement: the document with no member at all, `{}`, which states that
/// the refusal states no sentence — RECORDED: the attachment delete of a name the asset holds
/// nothing under reaches an SDK as that document rather than as no text at all. A refusal that
/// DOES state a sentence writes that sentence as the one member of the same document
/// ([`catalog_refusal_document`]).
pub fn empty_catalog_refusal_document() -> String {
    ::serde_json::json!({}).to_string()
}

/// The refusal BODY that catalog writes for a refusal that DOES state a sentence: the document
/// whose one member states it, `{"Message":"<sentence>"}`.
///
/// RECORDED: for the operations of this surface whose refusals travel out through the front end
/// that carries the catalog's answer ([`crate::service::metadata_front_door`]), the text an SDK
/// surfaces is that whole DOCUMENT and not the bare sentence — the catalog behind that front end
/// answers in a document of its own, and the front end carries that document out as the text of
/// its own refusal. The document stating no member at all
/// ([`empty_catalog_refusal_document`]) is the same document for a refusal whose class is the
/// whole statement, which is what pins the form: the two differ only in whether the sentence is
/// there to state. The operations of the same catalog recorded stating the bare sentence in that
/// member state the wording below directly instead.
///
/// `sentence` is the text's one variable part and is the sentence the catalog stated
/// ([`form_type_not_found_message`] and every other wording below).
pub fn catalog_refusal_document(sentence: &str) -> String {
    ::serde_json::json!({ "Message": sentence }).to_string()
}

/// The message the catalog's metadata form type surface refuses an identifier it holds no
/// form type under with: the value of that refusal's `EntityNotFoundException$Message`.
///
/// The SENTENCE the catalog states, which the front end serving this surface carries out as the
/// one member of the refusal document it reports in `$.Message`
/// ([`catalog_refusal_document`]).
///
/// `identifier` is the text's one variable part and is taken from the request.
///
/// One copy, shared by every operation that resolves a form type identifier
/// ([`ComAmazonawsGlueAwsglueState::form_type_by_reference`]), so two of them cannot
/// disagree about how the one miss is worded.
pub fn form_type_not_found_message(identifier: &str) -> String {
    format!("Metadata form type {identifier} not found.")
}

/// The message the catalog's business glossary surface refuses an identifier it holds no
/// glossary under with: the value of that refusal's `EntityNotFoundException$Message`.
///
/// Worded the way this surface words a miss, exactly as the form type one above does
/// ([`form_type_not_found_message`]): the wording is the sentence itself, and the resource
/// is named as the service names it, a business glossary.
///
/// `identifier` is the text's one variable part and is taken from the request.
///
/// One copy, shared by every operation that resolves a `GlossaryId`
/// ([`ComAmazonawsGlueAwsglueState::glossary`]) — the glossary's own reader, the update that
/// renames one and the term create that puts a term inside one — so none of them can disagree
/// about how the one miss is worded.
pub fn glossary_not_found_message(identifier: &str) -> String {
    format!("Business glossary {identifier} not found.")
}

/// The message every refusal of a glossary NAME this account already holds a glossary
/// under carries: the value of that refusal's `AlreadyExistsException$Message`.
///
/// Worded the way this surface words every refusal about an entity
/// ([`glossary_not_found_message`], [`form_type_not_found_message`]): the wording is the
/// sentence itself. It names the glossary the write asked for, in single quotes, which is its
/// one variable part.
///
/// One copy, shared by the create that would mint a second glossary under a stored name
/// and the update that would rename one onto it, so the two cannot disagree about how the
/// one collision is worded.
pub fn glossary_already_exists_message(name: &str) -> String {
    format!("A glossary with name '{name}' already exists.")
}

/// The message every refusal of a glossary TERM name the addressed glossary already holds
/// a term under carries: the value of that refusal's `AlreadyExistsException$Message`.
///
/// Worded the way this surface words a name collision one level up
/// ([`glossary_already_exists_message`]): the sentence names the resource kind the collision
/// is about — a glossary term — the name the write asked for, and the GLOSSARY it asked for
/// it in, because a term's name identifies it within one glossary and is free in every
/// other. Both variable parts come from the request.
pub fn glossary_term_already_exists_message(glossary: &str, name: &str) -> String {
    format!("A glossary term with name '{name}' already exists in glossary '{glossary}'.")
}

/// A stored form type: the schema for structured metadata `PutFormType` registers in the
/// Data Catalog.
///
/// Every member of the modelled form type is held here — its id, its name, its schema and
/// the instant it was last written — and nothing else: the model gives a form type no
/// status or owner. The name and the schema come from the request, the id is derived from
/// the name (see [`Self::id`]) and the instant is the clock's.
#[derive(Debug, Clone)]
pub struct FormTypeEntry {
    /// `FormTypeId`: the identifier a client addresses this form type by, which is the
    /// form type's own NAME.
    ///
    /// Not an opaque per-record id: the catalog can word a refusal for a form type it no
    /// longer holds with that form type's name while all it was given is the identifier,
    /// so the identifier it hands out carries the name. `FormTypeName`'s `length 1..128`
    /// sits inside `FormTypeId`'s `length 1..256`, so every name is a usable identifier,
    /// and because the name is also the namespace's key, two form types never share one
    /// identifier and an update under a name keeps the identifier an earlier put reported.
    pub id: String,
    /// The form type's name, which is also its key in
    /// [`ComAmazonawsGlueAwsglueState::form_types`].
    pub name: String,
    /// "The Smithy IDL schema definition for the form type", stored exactly as sent: the
    /// catalog reports back the schema text the client wrote, not a re-rendering of it.
    pub schema: String,
    /// "The timestamp at which the form type was last updated" (`FormTypeItem$UpdatedAt`):
    /// the instant the put that last stored this record was served, so a read of the form
    /// type and a listing of it report one instant and an update moves it.
    pub updated_at: SystemTime,
}

impl FormTypeEntry {
    /// The record a put stores for a name this store does not hold yet: the request's
    /// name and schema, under a freshly minted id, stamped with the instant the put was
    /// served.
    pub fn new(name: String, schema: String, updated_at: SystemTime) -> Self {
        Self {
            id: name.clone(),
            name,
            schema,
            updated_at,
        }
    }
}

/// `FormTypeName`'s modelled `@pattern` and `@length` bounds, as the model writes them
/// (`smithy_query(query="shape",shape="FormTypeName")`: pattern `^[A-Z]\w*$`,
/// `length 1..128`) — held here exactly as declared, because a refusal of this member
/// quotes the expression the way the model spells it.
///
/// `pub` because the refusal layer in front of this service states WHICH of its expressions are
/// published that way and reads this one off here (`crate::service::PUBLISHED_AS_DECLARED`), so
/// the expression has ONE home whichever layer states the clause.
pub const FORM_TYPE_NAME_PATTERN: &str = r"^[A-Z]\w*$";

/// See [`FORM_TYPE_NAME_PATTERN`].
const FORM_TYPE_NAME_MAX_CHARS: i64 = 128;

/// See [`FORM_TYPE_NAME_PATTERN`].
const FORM_TYPE_NAME_MIN_CHARS: i64 = 1;

/// Whether `name` satisfies the expression [`FORM_TYPE_NAME_PATTERN`] declares: it opens
/// with an upper-case letter and carries nothing but letters, digits and underscores after
/// it, which is what `[A-Z]\w*` admits over the whole value.
fn matches_form_type_name_pattern(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|character| character.is_ascii_uppercase())
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

/// Every requirement of `FormTypeName` the `Name` of a form type write breaks — empty when the
/// name is one this surface admits.
///
/// Checked HERE, and not at the framework boundary, because this surface answers a name it
/// will not take with its OWN client-input error rather than with the cross-service
/// `ValidationException` (`skip_validation` on `PutFormTypeRequest` in `src/ops/types/`),
/// the same division every other member Glue judges itself follows. The requirements are
/// the member's own, so the clauses a refusal states are the clauses the boundary would
/// have stated for the same value — in the ORDER this service states a member's clauses in,
/// which the renderer below applies to every report alike
/// ([`stated_business_metadata_constraint`]).
fn form_type_name_violations(name: &str) -> Vec<::smithy_server_runtime::Violation> {
    let path = ::aws_smithy_schema_server::constraints::path::member("Name");
    let characters = i64::try_from(name.chars().count()).unwrap_or(i64::MAX);
    let mut broken = Vec::new();
    if characters < FORM_TYPE_NAME_MIN_CHARS {
        broken.push(::smithy_server_runtime::ViolationKind::MinLength(
            FORM_TYPE_NAME_MIN_CHARS,
        ));
    }
    if characters > FORM_TYPE_NAME_MAX_CHARS {
        broken.push(::smithy_server_runtime::ViolationKind::MaxLength(
            FORM_TYPE_NAME_MAX_CHARS,
        ));
    }
    if !matches_form_type_name_pattern(name) {
        broken.push(::smithy_server_runtime::ViolationKind::Pattern(
            FORM_TYPE_NAME_PATTERN.to_string(),
        ));
    }
    broken
        .into_iter()
        .map(|kind| ::smithy_server_runtime::Violation {
            path: path.clone(),
            kind,
            value: None,
            sensitive: false,
        })
        .collect()
}

/// The message the form type surface refuses a `Name` outside what `FormTypeName` admits
/// with — the value of that refusal's `InvalidInputException$Message` — or `None` when the
/// name is one it admits.
///
/// RECORDED shape: AWS's own constraint report over the requirements the name broke
/// ([`stated_business_metadata_constraint`]) — the member path, the requirement, the value
/// WITHHELD and a `@pattern` quoted exactly as the model declares it, anchors included.
pub fn malformed_form_type_name_message(name: &str) -> Option<String> {
    stated_business_metadata_constraint(form_type_name_violations(name))
}

/// One constraint report as the business-metadata surface states it: the shared renderer's
/// envelope and clauses, in THIS surface's dialect.
///
/// The envelope, the clause and every requirement are the shared renderer's
/// (`service_common::validation_message`), so a report this surface states reads like the
/// one the boundary states for the same violation. The two choices are this surface's and
/// are what its recordings show: the clause WITHHOLDS the value — it names the member and
/// the requirement and quotes nothing of what was sent — and a `@pattern` is quoted as the
/// model declares it, anchoring pair included, rather than in the unanchored rendering the
/// catalog surface's refusals quote.
///
/// The clauses about ONE member are stated in this service's own order
/// ([`crate::service::in_glue_clause_order`]): a value that broke the expression its member
/// declares and a bound on it at once states the expression first, exactly as a report the
/// framework's own boundary walk found does.
///
/// `None` for no violation at all, so a caller cannot state an empty report.
fn stated_business_metadata_constraint(
    violations: Vec<::smithy_server_runtime::Violation>,
) -> Option<String> {
    if violations.is_empty() {
        return None;
    }
    let stated = ::service_common::validation_message::aws_validation_refusal_withholding_with(
        &::smithy_server_runtime::Refusal::Invalid(crate::service::in_glue_clause_order(
            &violations,
        )),
        |pattern| pattern.to_string(),
        |_| true,
    )?;
    Some(stated.message)
}

/// The prefix a catalog-qualified identifier opens with: the catalog the entity lives in
/// is this emulator's own Data Catalog, which is named for the service and the account
/// that holds it.
///
/// One half of [`catalog_qualified_id`]; see that function for the whole form.
pub const CATALOG_QUALIFIER_PREFIX: &str = "glue_";

/// What separates the catalog an entity lives in from the entity's own name inside it.
pub const CATALOG_QUALIFIER_SEPARATOR: &str = "::";

/// The catalog-qualified identifier of a business-catalog entity called `name`:
/// `glue_<accountId>::<name>`, i.e. the catalog that holds it and its name within that
/// catalog, which is the form a READ of such an entity reports its id in.
///
/// Derived, not minted: every caller that knows the account and the name derives the same
/// identifier, so two reads of one entity report one id and a cross-reference built from
/// that id resolves ([`asset_type_name_from_qualified_id`] reads the name back out of it).
/// The account is this emulator's own ([`::engine::emulator_account_id`]), the only account
/// whose catalog it serves.
pub fn catalog_qualified_id(name: &str) -> String {
    format!(
        "{CATALOG_QUALIFIER_PREFIX}{}{CATALOG_QUALIFIER_SEPARATOR}{name}",
        ::engine::emulator_account_id()
    )
}

/// The name inside the catalog that `identifier` names, when it is the catalog-qualified
/// form [`catalog_qualified_id`] builds for the account this emulator serves, or `None`
/// when it is not that form at all.
///
/// This is what lets an entity be ADDRESSED by the identifier a read of it reported: the
/// qualified id is not stored, so resolving one is reading the name back out of it.
pub fn asset_type_name_from_qualified_id(identifier: &str) -> Option<&str> {
    let qualifier = format!(
        "{CATALOG_QUALIFIER_PREFIX}{}{CATALOG_QUALIFIER_SEPARATOR}",
        ::engine::emulator_account_id()
    );
    identifier
        .strip_prefix(&qualifier)
        .filter(|name| !name.is_empty())
}

/// A stored asset type: the structure of an asset the Data Catalog DEFINES, as the set of
/// forms an asset of that type includes.
///
/// Every member of the modelled asset type is held here — its id, its name and its forms
/// — and nothing else: the model gives an asset type no status, owner or timestamp. The
/// id is derived from the name (see [`Self::id`]).
///
/// The surface is read-only: the model binds `GetAssetType` and `ListAssetTypes` and no
/// operation that writes one ("lists the asset types DEFINED in Glue Data Catalog"), so
/// what this store holds is whatever the catalog itself defines and no request adds to it.
#[derive(Debug, Clone)]
pub struct AssetTypeEntry {
    /// `AssetTypeId` as a read of an asset type reports it: the asset type's NAME.
    ///
    /// Not an opaque per-record id: `AssetTypeName`'s `length 1..128` sits inside
    /// `AssetTypeId`'s `length 1..256`, so every name is a usable identifier — exactly as
    /// a form type's is ([`FormTypeEntry::id`]). A read of the asset type reports the same
    /// identity in its catalog-qualified form ([`Self::qualified_id`]), and both forms
    /// address this record ([`ComAmazonawsGlueAwsglueState::asset_type_by_reference`]).
    pub id: String,
    /// The asset type's name, which is also its key in
    /// [`ComAmazonawsGlueAwsglueState::asset_types`].
    pub name: String,
    /// "The forms that make up the asset type, keyed by form name", each value the
    /// identifier of the form type that defines that form's schema
    /// (`AssetTypeFormOutput$FormTypeId`, the structure's only member), so a read reports
    /// the form type each form of the asset type is defined by.
    /// Ordered by form name, so two reads of one asset type report the forms in one order.
    pub forms: BTreeMap<String, String>,
}

impl AssetTypeEntry {
    /// The record this store holds for an asset type the Data Catalog defines, under the
    /// identifier that name derives.
    pub fn new(name: String, forms: BTreeMap<String, String>) -> Self {
        Self {
            id: name.clone(),
            name,
            forms,
        }
    }

    /// The record for an asset type the SERVICE itself defines, whose identity is the
    /// namespace-qualified id the catalog publishes it under ([`BUILT_IN_ASSET_TYPES`])
    /// rather than one derived from the name.
    pub fn built_in(id: &str, name: &str, forms: BTreeMap<String, String>) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            forms,
        }
    }

    /// This asset type's identity in the qualified form a READ of it reports: the record's
    /// own id where that id already names the namespace that defines the type
    /// ([`qualified_type_namespace`], which is the form the service's built-in types carry),
    /// and `glue_<accountId>::<name>` ([`catalog_qualified_id`]) for a type of THIS account's
    /// catalog, whose record holds its bare name as its id.
    ///
    /// Derived each time rather than stored, so it cannot drift from the record, and the
    /// catalog's own reference to the asset type — the `Type` a read of an asset reports —
    /// is the same text. `AssetTypeName` admits no `:` at all
    /// (`smithy_query(query="shape",shape="AssetTypeName")`: pattern
    /// `^(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*$`), so an id carrying a namespace separator is
    /// never one [`Self::new`] derived from a name.
    pub fn qualified_id(&self) -> String {
        match qualified_type_namespace(&self.id) {
            Some(_) => self.id.clone(),
            None => catalog_qualified_id(&self.name),
        }
    }

    /// This record's forms as the modelled `AssetTypeFormOutputMap`, which is what every
    /// operation that reports an asset type answers with.
    pub fn forms_map(&self) -> HashMap<String, AssetTypeFormOutput> {
        self.forms
            .iter()
            .map(|(form_name, form_type_id)| {
                (
                    form_name.clone(),
                    AssetTypeFormOutput {
                        form_type_id: Some(form_type_id.clone()),
                    },
                )
            })
            .collect()
    }
}

/// The asset types the SERVICE defines, which every account's catalog therefore holds: the
/// `(id, name)` of each, keyed by the name the listing orders them by.
///
/// "Lists the asset types defined in Glue Data Catalog" (`ListAssetTypes`) — the model binds
/// no operation that writes one, so the types a client can enumerate are the catalog's own.
/// RECORDED: a listing of a fresh account reports the service's built-in types, among them the
/// Data Catalog table and the reference link below, each under a namespace-qualified id
/// (`amazon.glue::Table`, `amazon::ReferenceLink`) — which is also the `AssetTypeId` a recorded
/// `PutAsset` names its asset as an instance of. Only the types a recording shows are listed
/// here.
///
/// Each carries NO forms: `AssetTypeItem` is the pair of members a listing reports
/// (`smithy_query(query="shape",shape="AssetTypeItem")`) and no recording of this surface
/// states the form list of a type the service defines, so nothing is invented for it — a form
/// a read reported would name a form type no client registered.
const BUILT_IN_ASSET_TYPE_IDENTITIES: [(&str, &str); 2] =
    [("amazon.glue::Table", "Table"), ("amazon::ReferenceLink", "ReferenceLink")];

/// The records [`BUILT_IN_ASSET_TYPE_IDENTITIES`] names, keyed by name — the order a listing
/// of them walks ([`ComAmazonawsGlueAwsglueState::defined_asset_types`]).
///
/// Built once per process and held as reference data rather than written into the store: no
/// request adds to, changes or removes an asset type the service defines, so there is nothing
/// for a write to keep in step with and a read of a fresh account reports them exactly as one
/// of an account that has been written to.
pub static BUILT_IN_ASSET_TYPES: ::std::sync::LazyLock<BTreeMap<String, AssetTypeEntry>> =
    ::std::sync::LazyLock::new(|| {
        BUILT_IN_ASSET_TYPE_IDENTITIES
            .iter()
            .map(|(id, name)| {
                (
                    (*name).to_string(),
                    AssetTypeEntry::built_in(id, name, BTreeMap::new()),
                )
            })
            .collect()
    });

/// The message the catalog's asset type surface refuses an identifier it holds no asset
/// type under with: the value of that refusal's `EntityNotFoundException$Message`.
///
/// Worded the way this surface words a miss, exactly as the form type, asset and business
/// glossary ones do ([`form_type_not_found_message`]): the member carries the sentence itself.
///
/// `identifier` is the text's one variable part and is taken from the request.
///
/// One copy, shared by every operation that resolves an asset type identifier
/// ([`ComAmazonawsGlueAwsglueState::asset_type_by_reference`]), so two of them cannot
/// disagree about how the one miss is worded.
pub fn asset_type_not_found_message(identifier: &str) -> String {
    format!("Asset type {identifier} not found.")
}

/// The message the catalog refuses a `DeleteFormType` of a form type an ASSET TYPE still
/// references with: the value of that refusal's `ConflictException$Message`.
///
/// "A form type cannot be deleted if it is still referenced by an asset type" (the
/// operation's own documentation), so the refusal states exactly that about the form type
/// the delete addressed and names the asset type whose form list holds the reference. The
/// member's value is the SENTENCE itself, as it is for every other refusal of this surface
/// ([`form_type_not_found_message`]). Its two variable parts are taken from the request and
/// from this store: the identifier the delete addressed, and the name of the referencing asset
/// type.
pub fn form_type_referenced_by_asset_type_message(identifier: &str, asset_type: &str) -> String {
    format!(
        "Metadata form type {identifier} cannot be deleted because it is referenced by asset \
         type {asset_type}."
    )
}

/// The message the catalog's asset surface refuses an identifier it holds no asset under
/// with: the value of that refusal's `EntityNotFoundException$Message`.
///
/// Worded the way this surface words a miss, exactly as the form type and business
/// glossary ones above do ([`form_type_not_found_message`]): the member carries the sentence
/// itself. This surface words the sentence the other way round from those two, naming the
/// resource kind and then the identifier that resolved to nothing — so an identifier as long
/// as the one its `@length` admits makes a message exactly that much longer, nothing else
/// being added to it.
///
/// `identifier` is the text's one variable part and is taken from the request.
///
/// One copy, shared by every operation that resolves an `AssetId`
/// ([`ComAmazonawsGlueAwsglueState::asset`]) — the asset's own reader, its attachments, its
/// iterable forms and the glossary term association and disassociation that address one — so
/// none of them can disagree about how the one miss is worded.
pub fn asset_not_found_message(identifier: &str) -> String {
    format!("Asset not found: {identifier}")
}

/// The member a request of this surface names the asset it ADDRESSES by, as that request's own
/// model publishes it: `assetIdentifier` where the asset is named beside the resource the call
/// acts on — the attachment write and delete, the two glossary term operations and the batch
/// read of an iterable form's items.
///
/// Reference data about the REQUEST MODEL, in the lowerCamel spelling this API names a
/// parameter in, which is the spelling a refusal of the member states it under
/// ([`asset_identifier_required_refusal`]).
pub const ASSET_IDENTIFIER_MEMBER: &str = "assetIdentifier";

/// The same member where the asset is the WHOLE address of the call — its own read, put,
/// update and delete, each of which publishes it as `identifier`.
pub const ASSET_OWN_IDENTIFIER_MEMBER: &str = "identifier";

/// The refusal a request whose member naming the asset it addresses carries NO VALUE earns —
/// the value of that refusal's `InvalidInputException$Message` — or `None` for a request that
/// names an asset at all.
///
/// An `AssetId` is RESOLVED by this surface and not constraint-checked on the wire
/// (`skip_validation` on every member that carries one, in `src/ops/types/`), so the member's
/// own minimum length reaches no request and a value of no characters arrives at the handler.
/// A member carrying no value names no asset at all: that is a property of the REQUEST rather
/// than of anything it addresses, so the request is unservable — refused with the operation's
/// modelled `InvalidInputException` before the asset is resolved — rather than answered as an
/// identifier this catalog holds nothing under ([`asset_not_found_message`]), which would tell
/// a caller that an asset it never named does not exist.
///
/// The sentence is the one this API states a parameter's requirement with
/// ([`crate::service::parameter_required`]), the same one the business glossary's write and
/// delete state for the `Identifier` they address a glossary by; its one variable part is the
/// member, taken from the request's own model ([`ASSET_IDENTIFIER_MEMBER`],
/// [`ASSET_OWN_IDENTIFIER_MEMBER`]).
///
/// One copy, shared by every operation of this surface that addresses an asset, so none of them
/// can disagree about how a request naming no asset at all is answered.
pub fn asset_identifier_required_refusal(member: &str, identifier: &str) -> Option<String> {
    identifier
        .is_empty()
        .then(|| crate::service::parameter_required(member))
}

/// The message the catalog's business glossary surface refuses an identifier it holds no
/// glossary TERM under with: the value of that refusal's
/// `EntityNotFoundException$Message`.
///
/// Worded the way the glossary itself words a miss ([`glossary_not_found_message`]) — the
/// member carries the sentence itself — with the resource named as the service names it, a
/// business glossary term.
///
/// `identifier` is the text's one variable part and is taken from the request.
///
/// One copy, shared by every operation that resolves a `GlossaryTermId`
/// ([`ComAmazonawsGlueAwsglueState::glossary_term`]), so two of them cannot disagree about
/// how the one miss is worded.
pub fn glossary_term_not_found_message(identifier: &str) -> String {
    format!("Business glossary term {identifier} not found.")
}

/// The message the catalog refuses a request that asks to associate a glossary term this
/// store holds none of with: the value of that refusal's `InvalidInputException$Message`.
///
/// The refusal is the ASSET surface's reading of a reference it cannot resolve, so it is
/// worded the way that surface words a miss ([`asset_not_found_message`]) rather than the
/// way the term's own reader words one: the sentence names the kind of thing that was
/// looked for and then the identifier that resolved to nothing.
///
/// `identifier` is the text's one variable part and is the entry of the request's
/// identifier list that resolved to nothing, taken verbatim.
pub fn unassociable_glossary_term_message(identifier: &str) -> String {
    format!("Glossary term not found: {identifier}")
}

/// The message the catalog refuses an association that would take an asset past
/// [`MAX_ASSET_GLOSSARY_TERMS`] with: the value of that refusal's
/// `InvalidInputException$Message`.
///
/// RECORDED template: the fixed text states the ceiling an asset's associations are held to,
/// whose one variable part is that ceiling itself, read off the bound the model declares
/// (`AssociateGlossaryTermsRequest$GlossaryTermIdentifiers`, `@length 1..10`) rather than
/// written into the sentence. It names neither the asset nor any term: what it reports is the
/// limit, which a caller can read off its own request.
///
/// One copy, shared by every writer that merges terms onto an asset, so none of them can
/// disagree about how the one ceiling is worded.
pub fn asset_glossary_term_limit_message() -> String {
    format!("Cannot exceed {MAX_ASSET_GLOSSARY_TERMS} associated glossary terms per asset")
}

/// The message this surface refuses a request that names one half of the iterable-form
/// target without the other with: the value of that refusal's
/// `InvalidInputException$Message`.
///
/// "The identifier of the item within the iterable form. Required when iterableFormName is
/// specified" (`ItemIdentifier`), and the form name is what says the request targets an item
/// "rather than the asset itself" (`IterableFormName`), so the two name ONE target together
/// and a request carrying one without the other names no target at all.
///
/// RECORDED sentence, fixed in full and naming neither member's value: it states the rule
/// about the PAIR rather than about whichever half arrived, so it answers a request carrying
/// only the form name and one carrying only the item alike — which is why the two halves share
/// it ([`iterable_form_name_required_message`]).
///
/// One copy, shared by every operation of this surface that takes the pair — the glossary
/// term association and disassociation, the attachment write and the attachment delete — so
/// none of them can disagree about how the one bad request is worded.
pub fn item_identifier_required_message() -> String {
    "Both iterableFormName and itemIdentifier must be present to target an item within an \
     iterable form, or both be absent to target the asset."
        .to_string()
}

/// The same for the other half of that pair: an `ItemIdentifier` named without the
/// `IterableFormName` the item lives in, which is the same sentence about the same pair
/// ([`item_identifier_required_message`]).
pub fn iterable_form_name_required_message() -> String {
    item_identifier_required_message()
}

/// Whether `identifiers` lists any identifier more than once.
///
/// "The list of item identifiers to retrieve. Each identifier can be an item ID or item name"
/// (`BatchGetIterableFormsRequest$ItemIdentifiers`): one identifier names one item, so a list
/// naming one twice asks twice for the same item and names no second one. Compared byte for
/// byte, because an item identifier is an opaque id or name the model gives no case folding.
///
/// Bounded by the list's own modelled `length 1..100`, so the walk is over at most that many
/// entries.
pub fn repeats_an_item_identifier(identifiers: &[String]) -> bool {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    identifiers
        .iter()
        .any(|identifier| !seen.insert(identifier.as_str()))
}

/// The message this surface refuses a request whose item identifier list names one item twice
/// with: the value of that refusal's `InvalidInputException$Message`.
///
/// The sentence is FIXED in full and names no identifier: what it reports is that the request
/// repeated one, a property of the request's own shape rather than of anything it addresses,
/// so it is worded as a statement about what such a list may not carry — the way this surface
/// words its other request-shape refusals ([`item_identifier_required_message`]).
pub fn duplicate_item_identifier_message() -> String {
    "Duplicate identifiers are not allowed".to_string()
}

/// The `ItemError$Code` a batch read of iterable form items reports an identifier this catalog
/// holds no item under with.
///
/// `ItemErrorCode` is an open string the model puts no value set on
/// (`smithy_query shape=ItemErrorCode`), so the value is the one the recordings of this surface
/// disclose: a PER-ITEM outcome of a batch read is reported as the HTTP-style status of what
/// happened to that item, not as the name of a top-level exception shape — an item the form
/// holds nothing under is the status a miss carries. So a client branching on the per-item
/// outcome matches a status, exactly as it would on the call's own.
pub const ITEM_NOT_FOUND_ERROR_CODE: &str = "404";

/// The `ItemError$Message` such an item carries: the entry's fixed text IN FULL.
///
/// The entry already names the item it is about in its own `ItemIdentifier` member, so the
/// sentence carries no identifier and has no variable part — the recordings of this surface
/// state it exactly, and appending the identifier would break an exact-text comparison on it.
/// It is reported per ITEM rather than as a refusal of the call, because a batch read answers
/// with what it could not retrieve instead of failing.
pub fn item_not_found_message() -> String {
    "Item not found".to_string()
}

/// The message this surface refuses a `PutAsset` that names no asset type with: the value of
/// that refusal's `InvalidInputException$Message`.
///
/// "The identifier of the asset type for the asset. This field is required."
/// (`PutAssetRequest$AssetTypeIdentifier`) — the member carries no `@required` trait, so the
/// request-boundary walk admits a body without it and this surface is what states the
/// requirement its documentation declares. Worded like the other required-member refusals of
/// this surface ([`item_identifier_required_message`]): the member's own name, then what is
/// asked of it.
pub fn asset_type_identifier_required_message() -> String {
    "AssetTypeIdentifier is required".to_string()
}

/// The message this surface refuses a `PutAttachment` that names no form type with: the value
/// of that refusal's `InvalidInputException$Message`.
///
/// "The JSON content of the form, conforming to the schema of the specified form type"
/// (`PutAttachmentRequest$Content`): the attachment's content is validated against a form type,
/// so a write that names none has no schema to hold its content to. The member carries no
/// `@required` trait, so the request-boundary walk admits a body without it and this surface is
/// what states the requirement.
///
/// RECORDED template: the member is named as the REQUEST MODEL spells it (lowercase first
/// letter), then what is asked of it — where the asset type of a put of the asset is named as
/// that request's own refusal spells it ([`asset_type_identifier_required_message`]), which is
/// why the two sentences differ in the member's case.
pub fn form_type_identifier_required_message() -> String {
    "formTypeIdentifier is required".to_string()
}

/// The message this surface refuses a request whose `AssetIdentifier` is supplied EMPTY with:
/// the value of that refusal's `InvalidInputException$Message`.
///
/// An `AssetId` is `@length 1..1087` (`smithy_query shape=AssetId`), so a request supplying the
/// member with no characters at all names no asset — a property of the REQUEST, which is why it
/// is answered as the member's requirement rather than resolved into this surface's miss
/// ([`asset_not_found_message`]), whose sentence would name no identifier at all.
///
/// RECORDED template: the member is named as the REQUEST MODEL spells it (lowercase first
/// letter), then what is asked of it — the one sentence this service states a value-less member
/// NAMING THE RESOURCE a call addresses with, exactly as the form type a metadata form write
/// names ([`form_type_identifier_required_message`]) and the identifier the business glossary's
/// write and delete address a glossary by are stated (`crate::service`'s own parameter
/// requirement).
pub fn asset_identifier_required_message() -> String {
    "assetIdentifier is required".to_string()
}

/// The asset type the `PutAsset` request `input` names, or `None` where it names none.
///
/// TWO member names spell this ONE value, exactly as two spell the catalog export's encryption
/// ([`requested_export_encryption`]): the `AssetTypeIdentifier` the model snapshot binds, and
/// the `AssetTypeId` the same member is published under by the client surface this service's CLI
/// and Python SDK are generated from. A request carrying either states its asset type; a request
/// carrying both is answered by the member name the snapshot binds, the newer of the two
/// spellings. Read through this ONE accessor by the put that stores the asset, so the two
/// spellings cannot be read differently.
pub fn requested_asset_type_identifier(
    input: &crate::ops::types::PutAssetInput,
) -> Option<&str> {
    input
        .asset_type_identifier
        .as_deref()
        .or(input.asset_type_id.as_deref())
}

/// The form type the `PutAsset` form entry `form` names, or `None` where it names none — read
/// under either of the two member names that surface publishes it as, exactly as the asset type
/// beside it is ([`requested_asset_type_identifier`]).
pub fn requested_form_type_identifier(
    form: &crate::ops::types::AssetFormInput,
) -> Option<&str> {
    form.form_type_identifier
        .as_deref()
        .or(form.form_type_id.as_deref())
}

/// The form type the `PutAttachment` request `input` names, or `None` where it names none — read
/// under either of the two member names that surface publishes it as, exactly as the form type
/// of a form the asset's own put stores is ([`requested_form_type_identifier`]).
pub fn requested_attachment_form_type_identifier(
    input: &crate::ops::types::PutAttachmentInput,
) -> Option<&str> {
    input
        .form_type_identifier
        .as_deref()
        .or(input.form_type_id.as_deref())
}

/// The namespace a type identifier of this surface is QUALIFIED by, and the type's own name
/// inside it, or `None` when the identifier carries no namespace at all.
///
/// "`^(?![\.:])([\w.]+(::))?[A-Z]\w*$`" (`smithy_query shape=FormTypeId`): an identifier of a
/// type this surface addresses is the type's NAME, optionally qualified by the namespace that
/// DEFINES it, the two halves separated by [`CATALOG_QUALIFIER_SEPARATOR`]. The unqualified
/// half is the only spelling a client can register a type under — `FormTypeName`'s
/// `^[A-Z]\w*$` and `AssetTypeName`'s `^(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*$`
/// (`smithy_query shape=FormTypeName,AssetTypeName`) admit `\w` only, so neither admits the
/// `:` a namespace is attached with — so a QUALIFIED identifier names no type any client
/// registered: it names one the Data Catalog itself defines, in a namespace of the catalog's
/// own, exactly as the catalog's own entries on an asset are spelled
/// ([`CATALOG_RESOURCE_FORM_NAME`], [`CATALOG_TABLE_ASSET_TYPE_ID`]).
///
/// The halves are read as the pattern writes them: the namespace is `[\w.]+` and the name is
/// `[A-Z]\w*`, so an identifier that is not that two-part spelling carries no namespace.
///
/// One copy, shared by the resolution a write's form type reference takes
/// ([`ComAmazonawsGlueAwsglueState::holds_form_type_reference`]) and by the namespace a read
/// of an asset reports for the type it is an instance of, so the two cannot disagree about
/// which identifiers name a type of the catalog's own.
pub fn qualified_type_namespace(identifier: &str) -> Option<(&str, &str)> {
    let (namespace, name) = identifier.split_once(CATALOG_QUALIFIER_SEPARATOR)?;
    let namespace_is_a_word = !namespace.is_empty()
        && namespace
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '.');
    let name_is_a_type_name = name
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_uppercase())
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_');
    (namespace_is_a_word && name_is_a_type_name).then_some((namespace, name))
}

/// The `FormTypeId` a READ of a form reports for the form type reference `identifier` a write
/// stored on it: the form type's OWN name, which for a reference qualified by the namespace
/// that defines it ([`qualified_type_namespace`]) is the name inside that namespace.
///
/// The namespace belongs to the FORM's name and the form type is named inside it, which is
/// how the catalog's own form on an asset already reports itself: that form is named
/// `catalog::Resource` and its form type is reported as `Resource`
/// ([`CATALOG_RESOURCE_FORM_NAME`], [`CATALOG_RESOURCE_FORM_TYPE_ID`]). A reference carrying
/// no namespace names a form type of THIS account's registry and is reported exactly as that
/// form type was registered, which is already its own name
/// ([`FormTypeEntry::id`]). The WRITE that stored the form echoes the reference as the client
/// sent it; it is the read that answers from the catalog's record of the form.
pub fn reported_form_type_id(identifier: &str) -> &str {
    qualified_type_namespace(identifier).map_or(identifier, |(_, name)| name)
}

/// The namespace the SERVICE itself defines the types and forms of, and which a caller
/// therefore cannot author one in: `amazon`, and every namespace nested inside it, which is how
/// the types this catalog publishes of its own are spelled (`amazon::ReferenceLink` and
/// `amazon.glue::Table`, [`BUILT_IN_ASSET_TYPE_IDENTITIES`]).
pub const RESERVED_TYPE_NAMESPACE: &str = "amazon";

/// Whether the type or form identifier `identifier` is qualified by the namespace the service
/// reserves for its own definitions ([`RESERVED_TYPE_NAMESPACE`]) — that namespace itself, or
/// one nested inside it — read off the identifier the way every namespace of this surface is
/// ([`qualified_type_namespace`]), so an identifier carrying no namespace at all is a name of
/// the caller's own whatever it spells.
pub fn in_reserved_type_namespace(identifier: &str) -> bool {
    qualified_type_namespace(identifier).is_some_and(|(namespace, _)| {
        namespace == RESERVED_TYPE_NAMESPACE
            || namespace
                .strip_prefix(RESERVED_TYPE_NAMESPACE)
                .is_some_and(|nested| nested.starts_with('.'))
    })
}

/// The message `PutAsset` refuses a form entry the caller may not author with — the value of
/// that refusal's `InvalidInputException$Message` — or `None` when the entry is one a caller
/// may supply.
///
/// A form of an asset is KEYED by its name, and a name qualified by the namespace the service
/// reserves for its own definitions ([`in_reserved_type_namespace`]) names a form the service
/// defines rather than one its caller authors. RECORDED: such a form may be supplied only as
/// the form of the asset's own TYPE — a put whose forms carry that key while the asset type the
/// same request names is a different type is refused and stores nothing, while the put naming
/// that very type is served — so the request is held to its own asset type here and the form
/// key is compared with it.
///
/// The sentence's one variable part is the form key, taken from the request's `Forms` map; the
/// rest, the reserved namespace included, is fixed text.
pub fn reserved_namespace_form_refusal(
    asset_type_identifier: &str,
    form_name: &str,
) -> Option<String> {
    (in_reserved_type_namespace(form_name) && form_name != asset_type_identifier).then(|| {
        format!(
            "forms in the reserved '{RESERVED_TYPE_NAMESPACE}' namespace are not allowed in \
             PutAsset: {form_name}"
        )
    })
}

/// The message the catalog refuses an ATTACHMENT write whose form type this account has not
/// registered with: the value of that refusal's `InvalidInputException$Message`.
///
/// The metadata-form surface reports the type it could not resolve by the reference it addresses
/// a form type of a catalog by — the kind of type, the catalog that would hold it
/// ([`CATALOG_QUALIFIER_PREFIX`] and the account), and the name within it — and states that no
/// such type is registered. Its variable parts are the account this emulator serves and the form
/// type identifier the request named, taken verbatim; everything else is fixed text.
///
/// The form a put stores ON the asset resolves against the same registry and is refused the way
/// the form type's own reader refuses a miss ([`form_type_not_found_message`]): that one is an
/// entity the request addressed, while this one is the content of an attachment being held to a
/// schema it names.
pub fn unknown_form_type_message(form_type_identifier: &str) -> String {
    format!(
        "Unknown form type: Type Form#{CATALOG_QUALIFIER_PREFIX}{}#{form_type_identifier} is not \
         registered",
        ::engine::emulator_account_id()
    )
}

/// The iterable forms this catalog supports, in the order a refusal of a name outside the set
/// lists them ([`unknown_iterable_form_message`]).
///
/// RECORDED set: the refusal of a name this catalog does not support enumerates the supported
/// ones itself, so the set is read off that sentence rather than off the model — the model
/// gives `IterableFormName` a `@pattern` and a `@length` and no value set at all
/// (`smithy_query(query="shape",shape="IterableFormName")`).
pub const SUPPORTED_ITERABLE_FORMS: [&str; 3] = ["columns", "fields", "tags"];

/// Whether `iterable_form_name` names an iterable form this catalog supports: one of
/// [`SUPPORTED_ITERABLE_FORMS`], compared byte for byte because the model gives the member no
/// case folding.
///
/// One copy, shared by every operation that reads the member, so none of them can disagree
/// about which names this catalog has an iterable form for.
pub fn is_supported_iterable_form(iterable_form_name: &str) -> bool {
    SUPPORTED_ITERABLE_FORMS.contains(&iterable_form_name)
}

/// The message this surface refuses a request naming an iterable form outside
/// [`SUPPORTED_ITERABLE_FORMS`] with: the value of that refusal's
/// `InvalidInputException$Message`.
///
/// RECORDED template: the fixed opening, the name the request asked for, and then the set this
/// catalog does support, listed as [`SUPPORTED_ITERABLE_FORMS`] holds it. A name the catalog has
/// no iterable form for at all makes the REQUEST unservable rather than naming an entity that
/// might appear later, which is why this is the operation's invalid-input error and not the
/// miss [`item_not_found_refusal_message`] words.
///
/// One copy, shared by every operation of this surface that reads the member, so none of them
/// can disagree about how the one bad request is worded.
pub fn unknown_iterable_form_message(iterable_form_name: &str) -> String {
    format!(
        "Unknown iterable form: {iterable_form_name}. Supported: {}",
        SUPPORTED_ITERABLE_FORMS.join(", ")
    )
}

/// The message this surface refuses a request that targets an item an asset's iterable form
/// does not hold with: the value of that refusal's `EntityNotFoundException$Message`.
///
/// RECORDED template: the refusal is about the absent ITEM and names it — the fixed text
/// `Item '`, the identifier the request asked for, and `' not found` — so a client holding a
/// batch of identifiers can tell which one resolved to nothing. The identifier is its only
/// variable part, echoed exactly as sent. A supported iterable form
/// ([`is_supported_iterable_form`]) is a projection this catalog defines on every asset rather
/// than a record a write puts there, so what such a request fails to resolve is the item inside
/// it and never the form.
///
/// The per-item entry a BATCH read reports instead carries the fixed [`item_not_found_message`]
/// and names the identifier in its own `ItemIdentifier` member, which is why the two are not
/// one string: a refusal of the CALL has only its sentence to name the item in.
///
/// One copy, shared by every operation of this surface that takes that target, so none of
/// them can disagree about how the one miss is worded.
pub fn item_not_found_refusal_message(item_identifier: &str) -> String {
    format!("Item '{item_identifier}' not found")
}

/// How many forms one asset may hold.
///
/// The same ceiling the model puts on the forms of an ASSET TYPE — "len 1..100" on
/// `AssetTypeFormsMap` (`smithy_query shape=AssetTypeFormsMap`) — which is the structure an
/// asset is an instance of. `AssetFormMap` carries no length of its own, so without this one
/// put would decide how much every later read of that asset serialises: a read reports the
/// forms TWICE, as the map and as the list beside it
/// ([`AssetEntry::reported_forms_map`], [`AssetEntry::reported_form_list`]), so this bound is
/// what keeps the answer to one small read proportional to it, and what bounds the walk a put
/// spends resolving the form types its entries name.
pub const MAX_ASSET_FORMS: usize = 100;

/// A stored asset: one catalog entity `PutAsset` registers as an instance of an asset
/// type, carrying that entity's metadata in forms keyed by form name.
///
/// Every member of the modelled asset is held here — its identifier, the asset type it is
/// an instance of, its name, its description, its forms and the two instants the SERVER
/// stamps on it — so a read reports the asset the last write stored and nothing invented on
/// the way out. The identifier, the asset type, the name, the description and the forms
/// come from the request; the two instants are the clock's.
#[derive(Debug, Clone)]
pub struct AssetEntry {
    /// `AssetId`: the identifier the PUT's caller chose, which is also this record's key in
    /// [`ComAmazonawsGlueAwsglueState::assets`] and the address every later operation
    /// carries. Stored exactly as sent.
    pub id: String,
    /// "The identifier of the asset type for the asset" (`PutAssetRequest$AssetTypeId`),
    /// stored exactly as the put addressed it — either the `AssetTypeId` the catalog minted
    /// for that asset type or the `AssetTypeName` it was registered under, the two forms
    /// [`ComAmazonawsGlueAwsglueState::asset_type_by_reference`] resolves — because it
    /// resolved against this store when it was stored, so a read reports the identifier the
    /// client wrote.
    pub asset_type_id: String,
    /// "The name of the asset" (`PutAssetRequest$Name`), as the latest put sent it.
    pub name: String,
    /// "The description of the asset", or `None` when the latest put carried none: the
    /// member is optional and the model gives it no default.
    pub description: Option<String>,
    /// "The forms to set on the asset, keyed by form name", each entry the form type that
    /// defines the form's schema and the form's JSON content, stored exactly as the put
    /// sent them. A put SETS the whole map, so a form the latest put did not send is not
    /// held, and it never holds more than [`MAX_ASSET_FORMS`] entries. Ordered by form name,
    /// so two reads of one asset report its forms in one order.
    pub forms: BTreeMap<String, AssetFormEntry>,
    /// "The timestamp at which the asset was created": the instant the put that first
    /// stored this identifier was served, kept by every later put under it so every read
    /// reports the same creation instant.
    pub created_at: SystemTime,
    /// "The timestamp at which the asset was last updated" (`GetAssetOutput$UpdatedAt`):
    /// the instant the latest put that changed this record was served, which for a record
    /// no put has updated yet is [`Self::created_at`].
    pub updated_at: SystemTime,
    /// The `ClientToken` of the put that last wrote this record, when it carried one.
    ///
    /// `PutAssetRequest$ClientToken` is "a unique, case-sensitive identifier that you
    /// provide to ensure the idempotency of the request", so a retry carrying the token of
    /// the put already stored is answered with that record rather than writing it again.
    pub client_token: Option<String>,
    /// The glossary terms associated with this asset, as the `GlossaryTermId` of each, in
    /// the order they were first associated.
    ///
    /// A SET, held in insertion order: associating a term already held changes nothing, so
    /// the same association sent twice leaves one entry, and the order two reads report is
    /// the order the associations happened in. The ids are stored exactly as the
    /// association sent them and are NOT resolved against the term namespace afterwards,
    /// because the association is to the id: a term deleted after being associated leaves
    /// its id on the asset, which is why this is not a list of references into
    /// [`ComAmazonawsGlueAwsglueState::glossary_terms`]. An asset no association has
    /// reached holds none, and the list never grows past
    /// [`MAX_ASSET_GLOSSARY_TERMS`].
    ///
    /// A put under an identifier already stored does not touch it: `PutAsset` sets an
    /// asset's forms and carries no glossary term member at all, so the association
    /// surface is the only writer.
    pub glossary_terms: Vec<String>,
    /// The attachments on this asset, keyed by the `AttachmentName` each was written under,
    /// as the form type the attachment was created against and the document it carries.
    ///
    /// "Additional attachments on the asset for more context, keyed by attachment name"
    /// (`GetAssetOutput$Attachments`): `PutAttachment` is the writer, and "if an attachment
    /// with the same name already exists, it is overwritten", so one name holds one
    /// attachment however many writes land on it, and the map never grows past
    /// [`MAX_ASSET_ATTACHMENTS`]. Ordered by attachment name, so two reads of one asset
    /// report its attachments in one order.
    ///
    /// A put of the ASSET does not touch them: `PutAsset` sets an asset's forms and carries
    /// no attachment member at all, so the attachment surface is the only writer.
    pub attachments: BTreeMap<String, AssetAttachment>,
    /// The ITERABLE forms on this asset, keyed by the form name each is held under: "the
    /// iterable forms available on the asset, keyed by form name"
    /// (`GetAssetOutput$IterableForms`), each carrying the items inside it
    /// ([`AssetIterableForm`]).
    ///
    /// EMPTY for every asset this store holds, and not because a reader says so: the model
    /// binds no operation that writes an iterable form, or an item inside one, onto an asset
    /// — `PutAsset` sets `Forms` and nothing else, and the operations that TARGET an item
    /// refuse because the item is not there
    /// ([`item_not_found_refusal_message`]) — so no write has ever put an entry in this map.
    /// It is held on the record that owns those items all the same, because it is what the
    /// readers of them READ: the asset's own projection ([`Self::iterable_forms_map`]), the
    /// batch read of the items inside one form ([`Self::iterable_form_items`]) and the
    /// enumeration of them ([`Self::listed_iterable_form_items`]). A writer added
    /// later therefore lights them all up at once instead of each reader deciding for itself
    /// what an asset carries. Ordered by form name, so two reads of one asset report its
    /// iterable forms in one order.
    pub iterable_forms: BTreeMap<String, AssetIterableForm>,
}

/// One ITERABLE form held on an asset: the form type its items are defined by, and the items
/// inside it.
///
/// The modelled entry a read of the asset reports for such a form carries the form type alone
/// (`IterableFormEntry$FormTypeId`, the structure's only member — `smithy_query
/// shape=IterableFormMap`), while the items inside it are what the batch read of one form
/// answers with, so this record holds both: one place that says what an iterable form on an
/// asset IS, read by both of them.
#[derive(Debug, Clone, Default)]
pub struct AssetIterableForm {
    /// "The identifier of the form type that defines this form's schema"
    /// (`IterableFormEntry$FormTypeId`), or `None` for a form held under no form type.
    pub form_type_id: Option<String>,
    /// The items inside this form, keyed by the identifier each is addressable by: "each
    /// identifier can be an item ID or item name"
    /// (`BatchGetIterableFormsRequest$ItemIdentifiers`), so an item is keyed under every
    /// identifier that addresses it. Ordered, so two reads of one form report its items in one
    /// order.
    pub items: BTreeMap<String, IterableFormItem>,
}

/// One attachment held on an asset: the form `PutAttachment` attached to it under an
/// `AttachmentName`.
///
/// Every member of the modelled attachment is held here — the form type it was created
/// against and its JSON content — beside the idempotency token of the write that last
/// stored it, so a read reports the attachment the last write stored and a retry of that
/// write is answered rather than stored twice.
#[derive(Debug, Clone)]
pub struct AssetAttachment {
    /// "The identifier of the form type for this attachment"
    /// (`PutAttachmentRequest$FormTypeIdentifier`), stored exactly as the write addressed it
    /// — either the minted `FormTypeId` or the `FormTypeName` the form type was registered
    /// under, the two forms [`ComAmazonawsGlueAwsglueState::form_type_by_reference`]
    /// resolves — so a read reports the identifier the client wrote, and `None` for a write
    /// that named no form type at all (the member carries no `@required` trait).
    pub form_type_id: Option<String>,
    /// "The JSON content of the form, conforming to the schema of the specified form type"
    /// (`PutAttachmentRequest$Content`), stored exactly as the write sent the text; a read
    /// of the asset reports the DOCUMENT that text carries ([`compact_json_content`]).
    pub content: String,
    /// The `ClientToken` of the write that last stored this attachment, when it carried one,
    /// so a read of the record says which request's content the slot is holding.
    pub client_token: Option<String>,
}

/// How many attachments one asset may hold.
///
/// The attachment map is reported as an `AssetFormMap`, which carries no length of its own
/// (`smithy_query shape=AssetFormMap`), so the ceiling is the one the model puts on the
/// forms of the asset TYPE an asset is an instance of, exactly as the forms of an asset are
/// bounded by it ([`MAX_ASSET_FORMS`]). A read reports every attachment TWICE, as the keyed
/// entry and as the entry of the list beside it
/// ([`AssetEntry::attachments_map`], [`AssetEntry::attachment_form_list`]), so this bound is
/// what keeps the answer to one small read proportional to it.
pub const MAX_ASSET_ATTACHMENTS: usize = MAX_ASSET_FORMS;

impl AssetEntry {
    /// The record a put stores for an identifier this store does not hold yet: the
    /// request's members, stamped with the instant `now` the put was served at. A fresh
    /// asset carries no glossary term: the put models no member to send one with.
    pub fn new(
        id: String,
        asset_type_id: String,
        name: String,
        description: Option<String>,
        forms: BTreeMap<String, AssetFormEntry>,
        client_token: Option<String>,
        now: SystemTime,
    ) -> Self {
        Self {
            id,
            asset_type_id,
            name,
            description,
            forms,
            created_at: now,
            updated_at: now,
            client_token,
            glossary_terms: Vec::new(),
            attachments: BTreeMap::new(),
            iterable_forms: BTreeMap::new(),
        }
    }

    /// This record's iterable forms as the modelled `IterableFormMap`, which is what a read of
    /// the asset reports them in: the form type each form's items are defined by, keyed by the
    /// form's name.
    ///
    /// Always a map, EMPTY for an asset that carries no iterable form, the way every other
    /// collection of an asset is reported ([`Self::attachments_map`]): a client can tell
    /// "none" from "not reported" only when the member is there.
    pub fn iterable_forms_map(&self) -> HashMap<String, IterableFormEntry> {
        self.iterable_forms
            .iter()
            .map(|(form_name, form)| {
                (
                    form_name.clone(),
                    IterableFormEntry {
                        form_type_id: form.form_type_id.clone(),
                    },
                )
            })
            .collect()
    }

    /// The items the iterable form `iterable_form_name` holds on this asset, keyed by the
    /// identifiers that address them — or `None` where this asset carries no iterable form
    /// under that name.
    ///
    /// The ONE reading of "the items of a form on an asset", so the batch read of several
    /// items and any later reader of one agree about which identifiers resolve.
    pub fn iterable_form_items(
        &self,
        iterable_form_name: &str,
    ) -> Option<&BTreeMap<String, IterableFormItem>> {
        self.iterable_forms
            .get(iterable_form_name)
            .map(|form| &form.items)
    }

    /// Whether the iterable form `iterable_form_name` of this asset holds an item under
    /// `item_identifier`.
    ///
    /// The ONE resolution of the item a request TARGETS ("the identifier of the item within the
    /// iterable form"), so the attachment write, the attachment delete and the two glossary
    /// term operations agree about which targets resolve — and the same reading of the items of
    /// a form the batch read of several of them takes ([`Self::iterable_form_items`]), so an
    /// identifier one of them resolves is one the others resolve too.
    pub fn holds_iterable_form_item(
        &self,
        iterable_form_name: &str,
        item_identifier: &str,
    ) -> bool {
        self.iterable_form_items(iterable_form_name)
            .is_some_and(|items| items.contains_key(item_identifier))
    }

    /// The items of the iterable form `iterable_form_name` as an ENUMERATION of them reports
    /// them: one entry per item, beside the identifier it is enumerated under — or `None`
    /// where this asset carries no iterable form under that name, which is the same reading
    /// of "a form on this asset" the batch read of its items takes
    /// ([`Self::iterable_form_items`]).
    ///
    /// The stored items are keyed by EVERY identifier that addresses one ("each identifier can
    /// be an item ID or item name", `BatchGetIterableFormsRequest$ItemIdentifiers`), so an item
    /// addressable both by its id and by its name is held twice; a listing reports each ITEM
    /// once, under the first identifier that addresses it, because what it enumerates is the
    /// items of the form and not the identifiers they answer to. Two items are the same item
    /// when they carry the same id and the same name; an item carrying neither is identified by
    /// the key it is held under, so items with nothing to tell them apart are still each
    /// enumerated.
    ///
    /// The order is the stored order — by identifier, as [`AssetIterableForm::items`] holds
    /// them — so one page of an enumeration follows another deterministically, and the
    /// identifier beside each item is the position a continuation resumes after.
    pub fn listed_iterable_form_items(
        &self,
        iterable_form_name: &str,
    ) -> Option<Vec<(&str, &IterableFormItem)>> {
        let held = self.iterable_form_items(iterable_form_name)?;
        let mut seen: BTreeSet<(Option<&str>, Option<&str>)> = BTreeSet::new();
        let mut listed: Vec<(&str, &IterableFormItem)> = Vec::new();
        for (identifier, item) in held {
            if item.item_id.is_none() && item.item_name.is_none() {
                // An item carrying neither identity member is told apart only by the
                // identifier it is held under, so every such entry is enumerated.
                listed.push((identifier.as_str(), item));
                continue;
            }
            if seen.insert((item.item_id.as_deref(), item.item_name.as_deref())) {
                listed.push((identifier.as_str(), item));
            }
        }
        Some(listed)
    }

    /// Apply an `UpdateAsset` request to this record, as served at `now`.
    ///
    /// "Updates the name and description of an existing asset in Glue Data Catalog. Only the
    /// fields that you provide are updated": both updatable members are optional on the
    /// request, so the ones it NAMES replace what is stored and the ones it omits are left
    /// where the last write that named them put them — the one way this surface applies an
    /// update, exactly as a glossary's and a glossary term's own do
    /// ([`GlossaryEntry::apply_update`], [`GlossaryTermEntry::apply_update`]).
    ///
    /// Every other member of the asset is no member of this request and so cannot move: the
    /// identifier that addresses it, the asset type it is an instance of, its forms, its
    /// attachments, its glossary terms and [`Self::created_at`] are each left exactly as the
    /// write that owns them left them, so an update of an asset's name or description is not
    /// a put of the asset.
    ///
    /// [`Self::updated_at`] moves to `now` when the request named a member and stays where it
    /// is for one that named none: it reports when this asset last CHANGED.
    ///
    /// [`Self::client_token`] records the token this update carried, when it carried one, so
    /// a retry of that update is recognised as the retry it is; an update that carries none
    /// leaves the token of the write that last named one where it is.
    ///
    /// An empty `Description` is STORED here rather than clearing the member, which is where
    /// this update parts from the glossary's ([`cleared_description`]): both the member this
    /// request takes a description in and the member every answer reports it in are
    /// `AssetDescription` (`length 0..2048`), so the empty string is a description this
    /// surface holds and reports.
    pub fn apply_update(&mut self, input: &UpdateAssetInput, now: SystemTime) {
        let mut changed = false;
        if let Some(name) = input.name.clone() {
            self.name = name;
            changed = true;
        }
        if let Some(description) = input.description.clone() {
            self.description = Some(description);
            changed = true;
        }
        if changed {
            self.updated_at = now;
        }
    }

    /// This record's glossary terms as the modelled `GlossaryTermIdList`, which is what
    /// every operation that reports an asset's associations answers with.
    ///
    /// Always a list, EMPTY for an asset no association has reached: the member is how a
    /// client reads which terms an asset carries, so "none" is reported as the empty list
    /// rather than by leaving the member out, which a client cannot tell from "not
    /// reported".
    pub fn glossary_terms_list(&self) -> Vec<String> {
        self.glossary_terms.clone()
    }

    /// Merge `identifiers` into this asset's glossary term set, reporting the terms the
    /// asset carries afterwards, or `None` when the merge would take it past
    /// [`MAX_ASSET_GLOSSARY_TERMS`].
    ///
    /// A union, not a replacement: an id the asset already holds keeps its place and is
    /// not repeated, and an id it does not hold is appended, so the terms an earlier
    /// association added survive a later one and an association sent twice is the same
    /// state as sending it once. The bound is checked against the UNION, so re-associating
    /// terms an asset already holds is served however full it is.
    ///
    /// The ceiling is also what bounds the WORK: a request can only carry as many new ids
    /// as the union admits, so the walk stops at the first one past it rather than merging
    /// the whole request first — one call cannot spend more comparisons or more memory than
    /// [`MAX_ASSET_GLOSSARY_TERMS`] allows, whatever it sends.
    pub fn associate_glossary_terms(&mut self, identifiers: &[String]) -> Option<Vec<String>> {
        self.glossary_terms = merged_glossary_terms(&self.glossary_terms, identifiers)?;
        Some(self.glossary_terms.clone())
    }

    /// Remove `identifiers` from this asset's glossary term set, reporting the terms it carries
    /// afterwards.
    ///
    /// An id the asset does not carry removes nothing, so a disassociation sent twice leaves
    /// the same set as sending it once, and the terms it does not name keep their order.
    pub fn disassociate_glossary_terms(&mut self, identifiers: &[String]) -> Vec<String> {
        self.glossary_terms
            .retain(|held| !identifiers.iter().any(|removed| removed == held));
        self.glossary_terms.clone()
    }

    /// This record's forms as the modelled `AssetFormMap`, with every form's content
    /// EXACTLY as the put that stored it sent the text: what the put that accepted that
    /// text answers with.
    pub fn forms_map(&self) -> HashMap<String, AssetFormEntry> {
        self.forms
            .iter()
            .map(|(form_name, form)| (form_name.clone(), form.clone()))
            .collect()
    }

    /// This record's forms as a READ of the asset reports them: the stored forms, each
    /// one's content rendered from the JSON document it carries
    /// ([`compact_json_content`]), beside the catalog's own form on the asset
    /// ([`CATALOG_RESOURCE_FORM_NAME`]).
    ///
    /// A read answers from the catalog's own record of the asset rather than from the text
    /// one put supplied, which is why the content is the document and not the bytes: two
    /// puts sending the same document with different spacing are the same asset, and a read
    /// of either reports one content.
    ///
    /// A form this asset STORES under the catalog's form name wins: `AssetFormKey` carries
    /// no pattern, so a put may name a form that way, and what a read reports for a form the
    /// asset holds is always the form the asset holds — the catalog's own form is added only
    /// where the asset has no form of that name, so no stored form is shadowed by it.
    pub fn reported_forms_map(&self) -> HashMap<String, AssetFormEntry> {
        let mut reported: HashMap<String, AssetFormEntry> = self.reported_forms().collect();
        if let Some(catalog_form) = self.unshadowed_catalog_resource_form() {
            reported.insert(CATALOG_RESOURCE_FORM_NAME.to_string(), catalog_form);
        }
        reported
    }

    /// Every form a read of the asset reports, as the LIST that read answers with beside
    /// the map (`AssetForms`): one named entry per stored form, in form-name order, and the
    /// catalog's own form on the asset LAST — the forms the asset carries first, then the
    /// one the catalog put there.
    ///
    /// The same entries as [`Self::reported_forms_map`], so the two answers cannot disagree
    /// about one form — a form stored under the catalog's own name included.
    pub fn reported_form_list(&self) -> Vec<AssetFormRecord> {
        self.reported_forms()
            .chain(
                self.unshadowed_catalog_resource_form()
                    .map(|form| (CATALOG_RESOURCE_FORM_NAME.to_string(), form)),
            )
            .map(|(form_name, form)| AssetFormRecord {
                form_name: Some(form_name),
                form_type_id: form.form_type_id,
                content: form.content,
            })
            .collect()
    }

    /// The catalog's own form on this asset when the asset itself holds no form under that
    /// name, and `None` when it does: a stored form is never replaced by it.
    fn unshadowed_catalog_resource_form(&self) -> Option<AssetFormEntry> {
        if self.forms.contains_key(CATALOG_RESOURCE_FORM_NAME) {
            return None;
        }
        Some(self.catalog_resource_form())
    }

    /// The stored forms as a read reports each of them: the form type the put named, by the
    /// form type's own name ([`reported_form_type_id`]), and the content rendered from the
    /// JSON document that put supplied. Ordered by form name, so the list a read reports
    /// follows one order.
    fn reported_forms(&self) -> impl Iterator<Item = (String, AssetFormEntry)> + '_ {
        self.forms.iter().map(|(form_name, form)| {
            (
                form_name.clone(),
                AssetFormEntry {
                    form_type_id: form
                        .form_type_id
                        .as_deref()
                        .map(|identifier| reported_form_type_id(identifier).to_string()),
                    content: form.content.as_deref().map(compact_json_content),
                },
            )
        })
    }

    /// The catalog's own form on this asset, as every read of it reports it: the form type
    /// the catalog names it with ([`CATALOG_RESOURCE_FORM_TYPE_ID`]) and, as its content,
    /// the catalog's own document for the asset ([`Self::catalog_resource_document`]).
    ///
    /// Recorded behaviour, not a record of this store: the form and its form type are what
    /// the recorded reads of an asset carry (see [`CATALOG_RESOURCE_FORM_NAME`]), and no
    /// operation of this surface writes or clears one.
    fn catalog_resource_form(&self) -> AssetFormEntry {
        AssetFormEntry {
            form_type_id: Some(CATALOG_RESOURCE_FORM_TYPE_ID.to_string()),
            content: Some(self.catalog_resource_document()),
        }
    }

    /// The document the catalog's OWN form on this asset carries: the asset's resource
    /// members — its name, and its description when the asset holds one — as a JSON object,
    /// name first.
    ///
    /// The form names the catalog's `Resource` form type, so what it carries is the
    /// catalog's own record of the asset as a RESOURCE, which is the pair of members the
    /// asset surface stores for it. It is computed from the record on each read rather than
    /// stored, so it cannot drift from the `Name` and `Description` the same read reports:
    /// a put that renames the asset or drops its description moves this document with it,
    /// and an asset with no description carries a document with no `description` member
    /// rather than a null one.
    ///
    /// `serde_json` renders each value, so a name or a description carrying a quote, a
    /// backslash or a control character still yields a well-formed document; the members
    /// are laid out here rather than through a map so the order is the catalog's and not
    /// the alphabet's.
    fn catalog_resource_document(&self) -> String {
        let name = serde_json::Value::String(self.name.clone()).to_string();
        match &self.description {
            Some(description) => {
                let description = serde_json::Value::String(description.clone()).to_string();
                format!("{{\"name\":{name},\"description\":{description}}}")
            }
            None => format!("{{\"name\":{name}}}"),
        }
    }

    /// The attachment this asset holds under `name`, or `None` when it holds none under
    /// that name.
    pub fn attachment(&self, name: &str) -> Option<&AssetAttachment> {
        self.attachments.get(name)
    }

    /// This record's attachments as the modelled `AssetFormMap` a read of the asset reports,
    /// keyed by attachment name: each entry the form type the attachment was created against
    /// and the content rendered from the JSON document the write supplied, exactly as a
    /// stored form's content is rendered ([`compact_json_content`]).
    ///
    /// Always a map, EMPTY for an asset no attachment has been written to: the member is how
    /// a client reads which attachments an asset carries, so "none" is reported as the empty
    /// map rather than by leaving the member out.
    pub fn attachments_map(&self) -> HashMap<String, AssetFormEntry> {
        self.reported_attachments().collect()
    }

    /// The same attachments as the LIST a read answers with beside the map, in
    /// attachment-name order: one named entry per attachment, exactly as the form list
    /// mirrors the form map ([`Self::reported_form_list`]).
    ///
    /// The same entries as [`Self::attachments_map`], so the two answers cannot disagree
    /// about one attachment. What the recorded reads pin about this list is its SIZE — one
    /// entry per attachment the asset holds, and none at all for an asset no attachment has
    /// reached — so each entry states the attachment it stands for the way the form list
    /// beside the map states a form: its name, its form type and its document, rather than an
    /// object saying nothing about the attachment it is there for.
    pub fn attachment_form_list(&self) -> Vec<AssetFormRecord> {
        self.reported_attachments()
            .map(|(name, attachment)| AssetFormRecord {
                form_name: Some(name),
                form_type_id: attachment.form_type_id,
                content: attachment.content,
            })
            .collect()
    }

    /// The stored attachments as a read reports each of them, each one's form type named the
    /// way a stored form's is ([`reported_form_type_id`]). Ordered by attachment name, so the
    /// map and the list a read reports follow one order.
    fn reported_attachments(&self) -> impl Iterator<Item = (String, AssetFormEntry)> + '_ {
        self.attachments.iter().map(|(name, attachment)| {
            (
                name.clone(),
                AssetFormEntry {
                    form_type_id: attachment
                        .form_type_id
                        .as_deref()
                        .map(|identifier| reported_form_type_id(identifier).to_string()),
                    content: Some(compact_json_content(&attachment.content)),
                },
            )
        })
    }

    /// Write `attachment` onto this asset under `name`, reporting the record the asset holds
    /// afterwards, or `None` when the asset holds no attachment under that name yet and one
    /// more would take it past [`MAX_ASSET_ATTACHMENTS`].
    ///
    /// "If an attachment with the same name already exists, it is overwritten"
    /// (`PutAttachment`), so a write under a name the asset already holds REPLACES that
    /// record and leaves the count where it is — which is why the ceiling is only consulted
    /// for a name the asset does not hold yet, and why a client can rewrite an attachment
    /// however full the asset is.
    pub fn put_attachment(
        &mut self,
        name: &str,
        attachment: AssetAttachment,
    ) -> Option<&AssetAttachment> {
        if !self.attachments.contains_key(name) && self.attachments.len() >= MAX_ASSET_ATTACHMENTS
        {
            return None;
        }
        self.attachments.insert(name.to_string(), attachment);
        self.attachments.get(name)
    }

    /// Remove the attachment this asset holds under `name`, reporting the record that was
    /// removed, or `None` when the asset holds no attachment under that name.
    ///
    /// The name resolves exactly as a read of the attachment resolves one
    /// ([`Self::attachment`]) — it is the attachment map's own key — so a delete reaches the
    /// entry a read of the asset reports under that name, and the attachments the asset
    /// holds under every other name are left where they are.
    pub fn remove_attachment(&mut self, name: &str) -> Option<AssetAttachment> {
        self.attachments.remove(name)
    }
}

/// The form name the catalog's OWN form on an asset carries: every read of an asset reports
/// a form of this name beside the forms the asset holds, which is recorded behaviour of this
/// surface (corpus `simparity-wire-aws-v1`, `glue-asset-crud-with-forms`) rather than
/// anything the model declares or any write of this emulator produces.
///
/// Namespaced (`<namespace>::<name>`), which is what tells it apart from a form a client's
/// put stored: `AssetFormKey` carries no pattern, while the form names a client addresses
/// elsewhere in this surface do (`IterableFormName`'s
/// `^[a-zA-Z][a-zA-Z0-9_]*(::[a-zA-Z][a-zA-Z0-9_]*)?$` admits the same two-part spelling).
/// A put MAY still store a form under this name, and then that form is what a read reports
/// ([`AssetEntry::reported_forms_map`]).
pub const CATALOG_RESOURCE_FORM_NAME: &str = "catalog::Resource";

/// The `FormTypeId` the catalog's own form on an asset names.
///
/// Recorded behaviour: this is the form type the recorded reads of an asset report that form
/// under (corpus `simparity-wire-aws-v1`), and it is the `<name>` half of
/// [`CATALOG_RESOURCE_FORM_NAME`] — the form's name carries the namespace, the form type is
/// named inside it.
///
/// It is NOT a record of [`ComAmazonawsGlueAwsglueState::form_types`] (that namespace holds
/// what `PutFormType` stores), so it is not addressable through the form type surface and
/// cannot be referenced by a client's own form.
pub const CATALOG_RESOURCE_FORM_TYPE_ID: &str = "Resource";

/// `content` as a read of the form that carries it reports it: the same JSON document,
/// rendered without the whitespace between its tokens.
///
/// A form's content is "the JSON content of the form, conforming to the schema of the
/// specified form type" (`AssetFormEntry$Content`), so what the catalog holds for a form is
/// that DOCUMENT: a read reports the document, which is the text with the whitespace
/// between its tokens dropped. The scan that drops it is the shared one
/// ([`::service_common::json_document::minified`]), which every service that stores a JSON
/// document as an opaque string and reports it back uses — member order, string literals
/// and number spellings are the document's own there, which is exactly what a form's
/// content must keep.
///
/// Text that is not a JSON document at all is reported exactly as it was stored: the
/// catalog has no document to render, so there is nothing to drop. That decision is this
/// surface's own, which is why it is made here and not in the shared scan (whose pass is
/// total over any text).
pub fn compact_json_content(content: &str) -> String {
    if serde_json::from_str::<serde_json::Value>(content).is_err() {
        return content.to_string();
    }
    ::service_common::json_document::minified(content)
}

/// How many glossary ids this process has minted. A nonce source for
/// [`new_glossary_id`], exactly as [`MINTED_DATABASE_IDS`] is for a database id.
pub(super) static MINTED_GLOSSARY_IDS: AtomicU64 = AtomicU64::new(0);

/// A fresh `GlossaryId`: the identifier the Data Catalog assigns a business glossary when
/// `CreateGlossary` stores it.
///
/// The identifier shape this surface's entities carry: [`CATALOG_ENTITY_ID_LENGTH`]
/// lowercase base-36 characters, which is inside what `GlossaryId` declares
/// (`smithy_query(query="shape",shape="GlossaryId")`: `@length 1..36`, `@pattern
/// ^[a-z0-9]+$`), so every id this mints is one the model admits. The characters come from
/// [`mint_base36_id`], so two creates landing in the same nanosecond cannot be given the
/// same id. It is minted ONCE, at
/// create, and kept on the [`GlossaryEntry`] through every later update — a rename included
/// — so every read of that glossary reports the same id and two glossaries never share one.
///
/// This names a RESOURCE, not a credential: a credential would come from the credential
/// store, never from here.
pub fn new_glossary_id() -> String {
    mint_base36_id(&MINTED_GLOSSARY_IDS, CATALOG_ENTITY_ID_LENGTH)
}

/// How many characters the identifier of a business-catalog entity — a glossary, a
/// glossary term — carries: 14, the width of the identifiers this surface hands out. They
/// are DRAWN rather than derived from the request, because nothing a caller submits
/// identifies one of these entities: a glossary's name can be changed by an update, and a
/// term's name is unique only inside its glossary.
const CATALOG_ENTITY_ID_LENGTH: usize = 14;

/// `length` characters of lowercase base-36 (the ten digits and the 26 lowercase letters):
/// how this surface spells the identifier it draws for an entity, so every id it hands out
/// reads the same way.
///
/// The bits of each draw come from [`id_draw`], the same one `mint_hex_id` renders in
/// hexadecimal — one entropy rule for every id this crate mints, and only the alphabet and
/// the width differ here.
///
/// This mints a RESOURCE id, not a credential: a credential would come from the credential
/// store, never from here.
fn mint_base36_id(minted: &AtomicU64, length: usize) -> String {
    /// The alphabet of lowercase base-36, in ASCII order.
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    /// How many base-36 digits one 64-bit draw is spent on: 36^12 is below 2^64, so each
    /// of twelve digits taken from a draw is spread over the whole alphabet.
    const DIGITS_PER_DRAW: usize = 12;

    let sequence = minted.fetch_add(1, Ordering::Relaxed);
    let mut id = String::with_capacity(length);
    let mut draw = 0u64;
    for position in 0..length {
        if position % DIGITS_PER_DRAW == 0 {
            draw = id_draw(sequence, position);
        }
        let digit = usize::try_from(draw % 36).unwrap_or(0);
        id.push(char::from(DIGITS[digit]));
        draw /= 36;
    }
    id
}

/// What an update stores for a description it named as `requested`: the text itself, or
/// NOTHING where the request named the empty string.
///
/// The business-glossary surface takes a description on an update under a member that admits
/// the empty string and reports it under one that does not — `UpdateGlossaryDescription`
/// (`length 0..2048`) against `MetadataDescription` (`length 1..2048`),
/// `UpdateGlossaryTermShortDescription` (`length 0..1024`) against
/// `GlossaryTermShortDescription` (`length 1..1024`), and
/// `UpdateGlossaryTermLongDescription` (`length 0..4096`) against
/// `GlossaryTermLongDescription` (`length 1..4096`)
/// (`smithy_query(query="shape", shape="UpdateGlossaryDescription,MetadataDescription")` and
/// its two siblings) — so the empty value is not a description the record can hold or an
/// answer can report: it is the request to hold NONE. An update carrying it therefore CLEARS
/// the member, and every later read omits it rather than reporting it empty.
///
/// ONE copy, shared by the glossary's update and the glossary term's
/// ([`GlossaryEntry::apply_update`], [`GlossaryTermEntry::apply_update`]), so the three
/// members cannot disagree about what an empty description asks for. It is NOT the rule for a
/// description member whose answer admits the empty string — an asset's
/// (`AssetDescription`, `length 0..2048` on both the write and the read) keeps a stored empty
/// value, because there the empty string is a description the surface reports.
fn cleared_description(requested: &str) -> Option<String> {
    (!requested.is_empty()).then(|| requested.to_string())
}

/// A stored business glossary: the container for glossary terms `CreateGlossary`
/// registers.
///
/// Every member of the modelled glossary is held here — its id, its name and its
/// description — beside the two instants the SERVER stamps on it: the name and the
/// description come from the request, the id is minted by [`new_glossary_id`] when the
/// glossary is stored, and the two instants are the clock's.
#[derive(Debug, Clone)]
pub struct GlossaryEntry {
    /// `GlossaryId`, minted by [`new_glossary_id`] at create and unchanged afterwards, so
    /// a caller that kept the id from the create can still address the glossary after it
    /// has been updated.
    pub id: String,
    /// "The name of the glossary" (`CreateGlossaryRequest$Name`), unique over this
    /// account's glossaries. Stored exactly as sent — the model documents no case fold
    /// for `GlossaryName`.
    pub name: String,
    /// "The description of the glossary", absent when the create carried none: the member
    /// is optional and the model gives it no default, so a glossary created without one
    /// reports none rather than an empty string.
    pub description: Option<String>,
    /// The instant the create that stored this glossary was served, which every read of it
    /// reports and no later write moves.
    pub created_at: SystemTime,
    /// The instant the latest update that CHANGED this glossary was served, which for a
    /// glossary no update has changed is [`Self::created_at`].
    pub updated_at: SystemTime,
    /// The `ClientToken` of the request that created this glossary, when it carried one.
    ///
    /// `CreateGlossaryRequest$ClientToken` is "a unique, case-sensitive identifier that
    /// you provide to ensure the idempotency of the request", so a retry of that same
    /// request is answered with this record instead of being refused as a duplicate name.
    pub client_token: Option<String>,
}

impl GlossaryEntry {
    /// The record a create stores: the name and description it carried, under a freshly
    /// minted id, stamped with the instant `now` the create was served at, beside the
    /// idempotency token a retry of that create is recognised by.
    pub fn new(
        name: String,
        description: Option<String>,
        client_token: Option<String>,
        now: SystemTime,
    ) -> Self {
        Self {
            id: new_glossary_id(),
            name,
            description,
            created_at: now,
            updated_at: now,
            client_token,
        }
    }

    /// The same, read off a `CreateGlossary` request: every member comes from the request
    /// except the id, which the catalog assigns, and the instants, which are the clock's.
    pub fn from_create_input(input: &CreateGlossaryInput, now: SystemTime) -> Self {
        Self::new(
            input.name.clone(),
            input.description.clone(),
            input.client_token.clone(),
            now,
        )
    }

    /// Apply an `UpdateGlossary` request to this record, as served at `now`.
    ///
    /// Every updatable member is optional on the request ("The updated name of the
    /// glossary", "The updated description of the glossary"), so the ones the request
    /// NAMES replace what is stored and the ones it omits are left where the last write
    /// that named them put them: an update naming one member changes that one alone.
    ///
    /// A description the request names as the EMPTY STRING clears it
    /// ([`cleared_description`]): `UpdateGlossaryRequest$Description` admits that value
    /// (`UpdateGlossaryDescription`, `length 0..2048`) while the member every answer reports
    /// it in does not (`MetadataDescription`, `length 1..2048`), so the empty value is not a
    /// description to store but the request to hold none — after which every read omits the
    /// member instead of reporting it empty.
    ///
    /// [`Self::updated_at`] moves to `now` when the request named a member and stays where
    /// it is for one that named none: it reports when this glossary last CHANGED.
    ///
    /// [`Self::id`] and [`Self::created_at`] are no members of the request and so cannot
    /// move, and [`Self::client_token`] keeps the CREATE's token, which is what a retry of
    /// that create is recognised by and not something an update of the glossary restates.
    pub fn apply_update(&mut self, input: &UpdateGlossaryInput, now: SystemTime) {
        let mut changed = false;
        if let Some(name) = input.name.clone() {
            self.name = name;
            changed = true;
        }
        if let Some(description) = input.description.as_deref() {
            self.description = cleared_description(description);
            changed = true;
        }
        if changed {
            self.updated_at = now;
        }
    }
}

/// How many glossary term ids this process has minted. A nonce source for
/// [`new_glossary_term_id`], exactly as [`MINTED_GLOSSARY_IDS`] is for a glossary id.
pub(super) static MINTED_GLOSSARY_TERM_IDS: AtomicU64 = AtomicU64::new(0);

/// A fresh `GlossaryTermId`: the identifier the Data Catalog assigns a glossary term when
/// `CreateGlossaryTerm` stores it.
///
/// The same shape as a glossary id ([`new_glossary_id`]) and for the same reason:
/// `GlossaryTermId` declares what `GlossaryId` does (`@length 1..36`, `@pattern
/// ^[a-z0-9]+$`), which these characters are inside, and they come from [`mint_base36_id`],
/// so two creates landing in the same nanosecond cannot be given the same id. It is minted
/// ONCE, at create, and kept on the [`GlossaryTermEntry`] through every later update — a
/// rename included — so every read of that term reports the same id and two terms never
/// share one.
///
/// This names a RESOURCE, not a credential: a credential would come from the credential
/// store, never from here.
pub fn new_glossary_term_id() -> String {
    mint_base36_id(&MINTED_GLOSSARY_TERM_IDS, CATALOG_ENTITY_ID_LENGTH)
}

/// A stored glossary term: one business concept `CreateGlossaryTerm` registers within a
/// glossary.
///
/// Every member of the modelled term is held here — its id, the glossary it belongs to, its
/// name and its two descriptions — beside the two instants the SERVER stamps on it: the
/// glossary, the name and the descriptions come from the request, the id is minted by
/// [`new_glossary_term_id`] when the term is stored, and the two instants are the clock's.
#[derive(Debug, Clone)]
pub struct GlossaryTermEntry {
    /// `GlossaryTermId`, minted by [`new_glossary_term_id`] at create and unchanged
    /// afterwards, so a caller that kept the id from the create can still address the term
    /// after it has been updated.
    pub id: String,
    /// "The unique identifier of the glossary in which to create the term"
    /// (`CreateGlossaryTermRequest$GlossaryIdentifier`), recorded on the term because a
    /// term is addressed by its own id alone and the glossary it belongs to is reported by
    /// every read of it.
    pub glossary_id: String,
    /// "The name of the glossary term" (`CreateGlossaryTermRequest$Name`), unique within
    /// [`Self::glossary_id`]. Stored exactly as sent — the model documents no case fold for
    /// `GlossaryTermName`.
    pub name: String,
    /// "A short description of the glossary term", absent when the create carried none: the
    /// member is optional and the model gives it no default, so a term created without one
    /// reports none rather than an empty string.
    pub short_description: Option<String>,
    /// "A long description of the glossary term", absent for the same reason as
    /// [`Self::short_description`].
    pub long_description: Option<String>,
    /// The instant the create that stored this term was served, which every read of it
    /// reports and no later write moves.
    pub created_at: SystemTime,
    /// The instant the latest update that CHANGED this term was served, which for a term no
    /// update has changed is [`Self::created_at`].
    pub updated_at: SystemTime,
    /// The `ClientToken` of the request that created this term, when it carried one.
    ///
    /// `CreateGlossaryTermRequest$ClientToken` is "a unique, case-sensitive identifier that
    /// you provide to ensure the idempotency of the request", so a retry of that same
    /// request is answered with this record instead of being refused as a duplicate name.
    pub client_token: Option<String>,
}

impl GlossaryTermEntry {
    /// The record a create stores: the glossary, name and descriptions it carried, under a
    /// freshly minted id, stamped with the instant `now` the create was served at, beside
    /// the idempotency token a retry of that create is recognised by.
    pub fn new(
        glossary_id: String,
        name: String,
        short_description: Option<String>,
        long_description: Option<String>,
        client_token: Option<String>,
        now: SystemTime,
    ) -> Self {
        Self {
            id: new_glossary_term_id(),
            glossary_id,
            name,
            short_description,
            long_description,
            created_at: now,
            updated_at: now,
            client_token,
        }
    }

    /// The same, read off a `CreateGlossaryTerm` request: every member comes from the
    /// request except the id, which the catalog assigns, and the instants, which are the
    /// clock's.
    pub fn from_create_input(input: &CreateGlossaryTermInput, now: SystemTime) -> Self {
        Self::new(
            input.glossary_identifier.clone(),
            input.name.clone(),
            input.short_description.clone(),
            input.long_description.clone(),
            input.client_token.clone(),
            now,
        )
    }

    /// Apply an `UpdateGlossaryTerm` request to this record, as served at `now`.
    ///
    /// Every updatable member is optional on the request ("The updated name of the glossary
    /// term", "The updated short description", "The updated long description"), so the ones
    /// the request NAMES replace what is stored and the ones it omits are left where the last
    /// write that named them put them — the one way this surface applies an update, exactly
    /// as a glossary's own does ([`GlossaryEntry::apply_update`]).
    ///
    /// A description the request names as the EMPTY STRING clears it, exactly as a
    /// glossary's own does ([`cleared_description`], [`GlossaryEntry::apply_update`]): both
    /// `UpdateGlossaryTermRequest$ShortDescription` and `$LongDescription` admit that value
    /// (`UpdateGlossaryTermShortDescription` `length 0..1024`,
    /// `UpdateGlossaryTermLongDescription` `length 0..4096`) while the members every answer
    /// reports them in do not (`GlossaryTermShortDescription` `length 1..1024`,
    /// `GlossaryTermLongDescription` `length 1..4096`).
    ///
    /// [`Self::updated_at`] moves to `now` when the request named a member and stays where it
    /// is for one that named none: it reports when this term last CHANGED.
    ///
    /// [`Self::id`], [`Self::glossary_id`] and [`Self::created_at`] are no members of the
    /// request and so cannot move — a term keeps the id its create minted and the glossary it
    /// was created in — and [`Self::client_token`] keeps the CREATE's token, which is what a
    /// retry of that create is recognised by.
    pub fn apply_update(&mut self, input: &UpdateGlossaryTermInput, now: SystemTime) {
        let mut changed = false;
        if let Some(name) = input.name.clone() {
            self.name = name;
            changed = true;
        }
        if let Some(short_description) = input.short_description.as_deref() {
            self.short_description = cleared_description(short_description);
            changed = true;
        }
        if let Some(long_description) = input.long_description.as_deref() {
            self.long_description = cleared_description(long_description);
            changed = true;
        }
        if changed {
            self.updated_at = now;
        }
    }
}

/// `identifiers` merged into the glossary term set `held`, or `None` when the merge would
/// take it past [`MAX_ASSET_GLOSSARY_TERMS`].
///
/// A union, not a replacement: an id already held keeps its place and is not repeated, and
/// one that is not held is appended — so the terms an earlier association added survive a
/// later one, and an association sent twice is the same state as sending it once. The bound
/// is checked against the UNION, so re-associating terms the entity already holds is served
/// however full it is.
///
/// The ceiling is also what bounds the WORK: a request can only carry as many new ids as the
/// union admits, so the walk stops at the first one past it rather than merging the whole
/// request first.
///
/// ONE copy of the merge, so an association reaching a stored asset
/// ([`AssetEntry::associate_glossary_terms`]) and one reaching a Data Catalog entity the
/// business catalog indexes as an asset
/// ([`ComAmazonawsGlueAwsglueState::associate_asset_glossary_terms`]) cannot disagree about
/// what an association does.
pub(super) fn merged_glossary_terms(
    held: &[String],
    identifiers: &[String],
) -> Option<Vec<String>> {
    let mut merged = held.to_vec();
    for identifier in identifiers {
        if merged.iter().any(|holding| holding == identifier) {
            continue;
        }
        if merged.len() == MAX_ASSET_GLOSSARY_TERMS {
            return None;
        }
        merged.push(identifier.clone());
    }
    Some(merged)
}

/// The `AssetTypeId` the business catalog reports for a Data Catalog TABLE it has indexed as
/// an asset.
///
/// Spelled the way this surface spells the catalog's own entries on an asset — the catalog's
/// namespace, then the thing inside it, exactly as the catalog's own form name
/// ([`CATALOG_RESOURCE_FORM_NAME`]) is — with the catalog entity's own kind as the name,
/// because what such an asset is an instance of is a Data Catalog table. It is not the id of
/// an asset type the catalog defines, which is why
/// [`ComAmazonawsGlueAwsglueState::asset_type_by_reference`] resolves it to nothing and a
/// read reports the identifier itself as the asset's type.
pub const CATALOG_TABLE_ASSET_TYPE_ID: &str = "catalog::Table";

/// The database and table the asset identifier `identifier` names, as the Data Catalog of the
/// account this emulator serves keys them, or `None` when it names no table of THIS account.
///
/// The ARN is read the one way this crate reads a Glue resource ARN that may name a table
/// ([`integration_table_reference`]), so an identifier that is no table ARN — a bare asset id,
/// a connection or a database ARN — names no catalog entity here.
///
/// The ARN's own account field is NOT what the catalog is then keyed by: field 5 of an ARN is
/// a value the REQUEST carries, and this endpoint serves one account's catalog — the account
/// the qualified identifiers of this surface are built for
/// ([`catalog_qualified_id`], [`asset_type_name_from_qualified_id`]) — so an ARN naming any
/// other account names no entity this store would serve, and the one it names is looked up
/// under the account this emulator serves. ONE helper, so the read, the probe and both
/// association mutators cannot disagree about which identifiers resolve.
fn catalog_table_reference(identifier: &str) -> Option<(String, String)> {
    let IntegrationTableResource::Table {
        account_id,
        database,
        table,
    } = integration_table_reference(identifier).ok()?
    else {
        return None;
    };
    if account_id != ::engine::emulator_account_id() {
        return None;
    }
    Some((database, table))
}

impl ComAmazonawsGlueAwsglueState {
    /// Whether the `FormTypeId` `identifier` addresses names a form type this catalog has at
    /// all: a record of THIS account's registry, or a form type the Data Catalog itself
    /// defines in a namespace of its own.
    ///
    /// A client registers form types under an unqualified name (`PutFormType$Name` targets
    /// `FormTypeName`), so this account's registry ([`Self::form_type_by_reference`]) is
    /// where an unqualified reference resolves — and a reference the registry does not hold
    /// is a form type that does not exist. A NAMESPACE-qualified reference
    /// ([`qualified_type_namespace`]) names a type of the catalog's own definitions instead,
    /// which this surface binds no operation to write or read, so there is no registry such a
    /// reference could be resolved against and it stands as sent — exactly as the asset type
    /// a put names does ([`AssetEntry::asset_type_id`]).
    ///
    /// One copy, shared by every write that holds a form's content to the schema of the form
    /// type it names — the forms a put stores on the asset and the attachment write — so the
    /// two cannot disagree about which references this catalog serves.
    pub fn holds_form_type_reference(&self, identifier: &str) -> bool {
        self.form_type_by_reference(identifier).is_some()
            || qualified_type_namespace(identifier).is_some()
    }

    /// The first asset type whose form list REFERENCES the form type `identifier`
    /// addresses, or `None` when no asset type this store holds names it.
    ///
    /// "Each entry references the form type that defines the form's schema"
    /// (`AssetTypeFormReference$FormTypeIdentifier`), and a put stores that reference only
    /// after resolving it against this store's form types
    /// ([`Self::form_type_by_reference`]) — so a stored reference names a form type by the
    /// identifier that resolution accepts, which is the form type's own name. The form type
    /// the identifier addresses is resolved the same way first, so the two are compared as
    /// the one record each resolves to and an identifier of either form finds the same
    /// references.
    ///
    /// The walk is over [`Self::asset_types`], which is ordered by name, so the asset type
    /// answered for one identifier is the same on every call; it is bounded by
    /// [`MAX_ASSET_TYPES`] asset types each holding at most [`MAX_ASSET_FORMS`] forms.
    pub fn asset_type_referencing_form_type(&self, identifier: &str) -> Option<&AssetTypeEntry> {
        let form_type = self.form_type_by_reference(identifier)?;
        self.asset_types.values().find(|asset_type| {
            asset_type
                .forms
                .values()
                .any(|referenced| referenced == &form_type.name)
        })
    }

    /// The asset the business catalog has indexed for the Data Catalog entity `identifier`
    /// names, or `None` when the identifier names no such entity this store holds.
    ///
    /// A Data Catalog entity carries business context, so the business catalog indexes it as
    /// an ASSET addressed by the entity's own ARN — which is why an asset read and a glossary
    /// term association reach a table that no `PutAsset` ever stored. The asset is PROJECTED
    /// from the entity's own record on each call rather than stored beside it, so it cannot
    /// drift from the entity: a table renamed, described or dropped moves its asset with it,
    /// and the terms the projection reports are the ones held against the table itself
    /// ([`TableEntry::glossary_terms`]).
    ///
    /// The identifier is resolved by [`catalog_table_reference`], which is also what keeps an
    /// ARN naming another account's table from reaching this store.
    pub fn catalog_entity_asset(&self, region: &str, identifier: &str) -> Option<AssetEntry> {
        let (database, table) = catalog_table_reference(identifier)?;
        let stored = self
            .database(region, ::engine::emulator_account_id(), &database)?
            .tables
            .get(&table)?;
        let mut projected = AssetEntry::new(
            identifier.to_string(),
            CATALOG_TABLE_ASSET_TYPE_ID.to_string(),
            stored.name.clone(),
            stored.description.clone(),
            BTreeMap::new(),
            None,
            stored.create_time,
        );
        // The entity's own instants and its own associations: the asset IS the table, read
        // through the business catalog's shape.
        projected.updated_at = stored.update_time;
        projected.glossary_terms = stored.glossary_terms.clone();
        Some(projected)
    }

    /// The asset `identifier` addresses as a READ of it reports it: the stored asset a put
    /// wrote, or the projection of the Data Catalog entity the identifier names.
    ///
    /// An owned record rather than a borrow, because a projected asset is computed and not
    /// held. A stored asset wins: an identifier a put stored an asset under is that asset,
    /// whatever else the identifier could name.
    pub fn asset_as_read(&self, region: &str, identifier: &str) -> Option<AssetEntry> {
        self.asset(identifier)
            .cloned()
            .or_else(|| self.catalog_entity_asset(region, identifier))
    }

    /// Whether this catalog holds anything the asset identifier `identifier` addresses: a
    /// stored asset, or a Data Catalog entity the business catalog indexes as one.
    ///
    /// The one question every operation that addresses an asset asks before it acts, so a
    /// read and an association agree about which identifiers resolve.
    pub fn holds_asset(&self, region: &str, identifier: &str) -> bool {
        self.asset(identifier).is_some() || self.catalog_entity_asset(region, identifier).is_some()
    }

    /// Merge `identifiers` into the glossary term set of the asset `identifier` addresses,
    /// answering the terms that asset carries afterwards.
    ///
    /// `None` is the ceiling [`merged_glossary_terms`] refuses at — or an identifier that
    /// addresses nothing, which the caller has already told apart with [`Self::holds_asset`]
    /// under the same lock, so the refusal it reports is the ceiling.
    ///
    /// The write lands in whichever record OWNS the terms: a stored asset's own set, or the
    /// Data Catalog entity's ([`TableEntry::glossary_terms`]), so a later read of the asset —
    /// stored or projected — reports what this merged.
    /// The identifier is resolved by [`catalog_table_reference`] for the reason
    /// [`Self::catalog_entity_asset`] gives, so an ARN naming another account's table reaches
    /// no record here either.
    pub fn associate_asset_glossary_terms(
        &mut self,
        region: &str,
        identifier: &str,
        identifiers: &[String],
    ) -> Option<Vec<String>> {
        if let Some(asset) = self.assets.get_mut(identifier) {
            return asset.associate_glossary_terms(identifiers);
        }
        let (database, table) = catalog_table_reference(identifier)?;
        let stored = self.table_mut(region, ::engine::emulator_account_id(), &database, &table)?;
        stored.glossary_terms = merged_glossary_terms(&stored.glossary_terms, identifiers)?;
        Some(stored.glossary_terms.clone())
    }

    /// Remove `identifiers` from the glossary term set of the asset `identifier` addresses,
    /// answering the terms that asset carries afterwards, and `None` when the identifier
    /// addresses nothing.
    ///
    /// An id the asset does not carry removes nothing, so the same removal sent twice leaves
    /// the same set. The removal lands in whichever record OWNS the terms: a stored asset's own
    /// set, or the Data Catalog entity's ([`TableEntry::glossary_terms`]), so a later read of
    /// the asset — stored or projected — reports what this left.
    /// The identifier is resolved the one way the association resolves it
    /// ([`catalog_table_reference`]).
    pub fn disassociate_asset_glossary_terms(
        &mut self,
        region: &str,
        identifier: &str,
        identifiers: &[String],
    ) -> Option<Vec<String>> {
        if let Some(asset) = self.assets.get_mut(identifier) {
            return Some(asset.disassociate_glossary_terms(identifiers));
        }
        let (database, table) = catalog_table_reference(identifier)?;
        let stored = self.table_mut(region, ::engine::emulator_account_id(), &database, &table)?;
        stored
            .glossary_terms
            .retain(|held| !identifiers.iter().any(|removed| removed == held));
        Some(stored.glossary_terms.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every refusal of this metadata catalog ABOUT AN ENTITY — one an identifier resolves
    /// to nothing for, one whose name is already held — states its sentence WHOLE in the one
    /// `Message` member the model declares for it: the text itself, with nothing wrapping it and
    /// nothing re-serializing it, which is the text every SDK surfaces verbatim.
    ///
    /// The rows are every wording of that class this surface has, over identifiers that differ
    /// along what the rule generalises over: which resource kind the refusal is about, which
    /// class it is (absent, already held), how many variable parts the sentence has, and what the
    /// identifier carries — plain text, a quote, a backslash, a brace, a newline and non-ASCII
    /// text, the characters a JSON string would have to escape.
    #[test]
    fn every_entity_refusal_of_the_catalog_states_its_sentence_whole() {
        // (case, the sentence's variable part)
        let identifiers: [(&str, &str); 6] = [
            ("plain text", "abc"),
            ("a quote", "a'b\"c"),
            ("a backslash", r"a\b"),
            ("braces", "{\"Message\":\"nested\"}"),
            ("a newline", "a\nb"),
            ("non-ASCII text", "ümlaut-名前"),
        ];

        for (case, identifier) in identifiers {
            // (which refusal, the whole value its modelled `Message` carries, the sentence it
            // states)
            let worded: Vec<(&str, String, String)> = vec![
                (
                    "a metadata form type a read addresses that is not registered",
                    form_type_not_found_message(identifier),
                    format!("Metadata form type {identifier} not found."),
                ),
                (
                    "a business glossary that does not exist",
                    glossary_not_found_message(identifier),
                    format!("Business glossary {identifier} not found."),
                ),
                (
                    "a glossary term that does not exist",
                    glossary_term_not_found_message(identifier),
                    format!("Business glossary term {identifier} not found."),
                ),
                (
                    "an asset type the catalog does not define",
                    asset_type_not_found_message(identifier),
                    format!("Asset type {identifier} not found."),
                ),
                (
                    "an asset the catalog holds nothing under",
                    asset_not_found_message(identifier),
                    format!("Asset not found: {identifier}"),
                ),
                (
                    "a glossary name this account already holds",
                    glossary_already_exists_message(identifier),
                    format!("A glossary with name '{identifier}' already exists."),
                ),
                (
                    "a term name the addressed glossary already holds",
                    glossary_term_already_exists_message("GlossaryOne", identifier),
                    format!(
                        "A glossary term with name '{identifier}' already exists in glossary \
                         'GlossaryOne'."
                    ),
                ),
            ];

            for (refusal, stated, sentence) in worded {
                let case = format!("{refusal} ({case})");
                assert_eq!(
                    stated, sentence,
                    "case {case:?}: expected the sentence {sentence:?} whole, got {stated:?}"
                );
                // Nothing is added around it: the member is exactly as long as the sentence,
                // whatever the identifier carries.
                assert_eq!(
                    stated.len(),
                    sentence.len(),
                    "case {case:?}: expected a member of {} characters, got {stated:?}",
                    sentence.len()
                );
            }
        }
    }

    /// RULE: no wording of this surface is a JSON document: whichever class a refusal is, the
    /// text it states is a sentence, so what an SDK surfaces for it is prose and not a document
    /// a client would have to decode.
    ///
    /// The rows differ along what the rule generalises over: which class the refusal is (an
    /// entity that resolves to nothing, a name already held, a limit, a malformed request, a
    /// target the request names half of), how many variable parts the sentence has, and whether
    /// the variable part a caller supplies is itself a JSON document.
    #[test]
    fn no_wording_of_this_surface_is_a_json_document() {
        let rows: Vec<(&str, String)> = vec![
            (
                "an asset the catalog holds nothing under, named by a document",
                asset_not_found_message(r#"{"Message":"nested"}"#),
            ),
            (
                "a business glossary that does not exist",
                glossary_not_found_message("abc"),
            ),
            (
                "a glossary name this account already holds",
                glossary_already_exists_message("g"),
            ),
            (
                "a metadata form type that is not registered",
                form_type_not_found_message("FormOne"),
            ),
            (
                "an asset type the catalog does not define",
                asset_type_not_found_message("amazon.glue::Absent"),
            ),
            (
                "the clause an unresolvable glossary term reference carries",
                unassociable_glossary_term_message("t-1"),
            ),
            (
                "the sentence a form type an asset type still references carries",
                form_type_referenced_by_asset_type_message("FormOne", "AssetTypeOne"),
            ),
            (
                "the ceiling an asset's glossary term associations are held to",
                asset_glossary_term_limit_message(),
            ),
            (
                "an iterable form this catalog does not serve",
                unknown_iterable_form_message("columnz"),
            ),
            (
                "a target named by one half of the iterable-form pair",
                iterable_form_name_required_message(),
            ),
            (
                "an item identifier repeated in one batch read",
                duplicate_item_identifier_message(),
            ),
            (
                "a form type the account has not registered",
                unknown_form_type_message("Absent"),
            ),
        ];

        for (case, stated) in rows {
            assert!(
                ::serde_json::from_str::<::serde_json::Value>(&stated)
                    .ok()
                    .filter(::serde_json::Value::is_object)
                    .is_none(),
                "case {case:?}: expected a sentence, got the document {stated:?}"
            );
        }
    }

    /// RULE: the refusal whose class is the WHOLE statement — the one the catalog answers with
    /// no sentence at all — states the document stating nothing, `{}`, rather than a stand-in
    /// for a sentence it does not have.
    #[test]
    fn the_refusal_that_states_no_sentence_states_the_document_stating_nothing() {
        assert_eq!(
            empty_catalog_refusal_document(),
            "{}",
            "case \"a refusal whose class is the whole statement\": expected the document \
             stating nothing"
        );
    }
}
