// SPDX-License-Identifier: CC0-1.0

//! The hub-CONTENT slice of this service's state: one stored version of one hub content,
//! the document an import writes into it, the dependencies that document declares, the
//! version an import that names none takes, and the import the clock finishes.
//!
//! The record and [`version_key`] moved out of [`super`] unchanged, so the parent module
//! stays inside the project's file-length limit. Every name is re-exported from [`super`],
//! so a handler keeps naming `crate::state::…`.

use super::*;

use crate::ops::types::HubContentDependency;

/// The identity of ONE stored hub content version.
///
/// A hub content is identified by its hub, its `HubContentType` and its
/// `HubContentName` — the three members every hub-content operation requires — and
/// versioned by `HubContentVersion`. The version is held BOTH as its three parsed dotted
/// components (see [`version_key`]), so the map orders `1.10.0` AFTER `1.9.0`, and
/// verbatim, so two versions whose components parse the same are still two records rather
/// than one overwriting the other.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct HubContentKey {
    pub hub_name: String,
    pub hub_content_type: String,
    pub hub_content_name: String,
    pub version: (u32, u32, u32),
    /// `HubContentVersion` verbatim — the tie-break that keeps the identity total.
    pub version_text: String,
}

/// One version of a hub content, as `ImportHubContent` stores it, `DescribeHubContent`
/// replays it and `ListHubContents` summarises it.
///
/// The members are `DescribeHubContent`'s, so one record answers the describe without a
/// reader composing anything: the document the import carried, the markdown beside it, the
/// dependencies that document declares, and the metadata the summary shape reports.
#[derive(Debug, Clone)]
pub struct HubContent {
    pub name: String,
    pub arn: String,
    /// A `HubContentType` member: `Model`, `Notebook`, `ModelReference`, `DataSet` or
    /// `JsonDoc`.
    pub content_type: String,
    /// `HubContentVersion`, verbatim as stored, e.g. `1.0.0`.
    pub version: String,
    pub document_schema_version: String,
    pub display_name: Option<String>,
    pub description: Option<String>,
    /// `HubContentDocument` as the import carried it — "the hub content document that
    /// describes information about the hub content such as type, associated containers,
    /// scripts, and more" — which `DescribeHubContent` reports verbatim. A content that
    /// REFERENCES another carries the referenced content's document, because a reference
    /// reports the content it points at.
    pub document: String,
    /// `HubContentMarkdown` as the import carried it, and absent when it carried none.
    pub markdown: Option<String>,
    /// The dependencies the stored document declares ([`hub_content_dependencies`]),
    /// resolved ONCE where the record is written so every reader reports the same list.
    pub dependencies: Vec<HubContentDependency>,
    /// A `HubContentSupportStatus` member: `Supported`, `Deprecated` or `Restricted`.
    pub support_status: Option<String>,
    pub search_keywords: Option<Vec<String>>,
    /// A `HubContentStatus` member: `Available`, `Importing`, `Deleting`,
    /// `ImportFailed`, `DeleteFailed`, `PendingImport` or `PendingDelete`.
    pub status: String,
    /// When THIS version was created.
    pub creation_time: SystemTime,
    /// When the CONTENT was originally created, before any later version revised it:
    /// the creation instant of its first version, which for a content held at one version
    /// is that version's own creation. Every content has one — `OriginalCreationTime` is
    /// "when the hub content was originally created, before any updates or revisions", and
    /// a content nothing has revised was originally created when it was created.
    pub original_creation_time: SystemTime,
    /// When this version last changed — the instant it was written, then the instant the
    /// clock's own import transition was due.
    pub last_modified_time: SystemTime,
    /// The instant the clock owes this version its `Importing` -> `Available` transition
    /// ([`HubContent::settle_status`]). A record that is born in a terminal status carries
    /// its own creation instant here, which owes nothing.
    pub available_at: SystemTime,
    /// The public hub content this one references, for a `ModelReference`.
    pub sage_maker_public_hub_content_arn: Option<String>,
    /// The lowest version of the referenced public content this reference accepts
    /// (`ReferenceMinVersion`), as the request that created the reference named it, and
    /// absent on a content that references nothing.
    pub reference_min_version: Option<String>,
    /// The tags attached to this content version — `ImportHubContent$Tags` or
    /// `CreateHubContentReference$Tags` as sent, then whatever the tag operations added or
    /// removed. See [`tag_accessors`].
    pub tags: Vec<Tag>,
    /// The identity that created this content version, and the identity of the last call
    /// that modified it — recorded when each call happens, as [`caller_user_context`]
    /// builds it, and replayed unchanged, exactly as the hub holding it records its own
    /// creator. The modifying identity is the creating one until a call that modifies the
    /// stored version (`UpdateHubContent`) records its own.
    pub created_by: UserContext,
    pub last_modified_by: UserContext,
}

/// A dotted `<major>.<minor>.<patch>` version (`HubContentVersion`,
/// `DocumentSchemaVersion`, both `^\d{1,4}.\d{1,4}.\d{1,4}$`) as a comparable key, so
/// `1.10.0` orders ABOVE `1.9.0` rather than below it as the strings would.
///
/// A component that is not a number counts as 0: the model refuses a malformed version
/// before a handler sees it, so this only keeps the ordering total.
pub fn version_key(version: &str) -> (u32, u32, u32) {
    let mut components = version.split('.').map(|part| part.parse::<u32>().unwrap_or(0));
    (
        components.next().unwrap_or(0),
        components.next().unwrap_or(0),
        components.next().unwrap_or(0),
    )
}

/// How long after `ImportHubContent` the clock owes the imported version its
/// `Importing` -> `Available` transition.
///
/// `HubContentStatus` models `Importing` as well as `Available`, so an import is not
/// complete at the call that starts it: a caller that describes the version straight away
/// still observes `Importing`, and one that looks again observes `Available`. The span is
/// the emulator's own compressed one — the same one the hub it is imported into takes to
/// come into service ([`HUB_IN_SERVICE_AFTER`]) — and it is never zero.
pub const HUB_CONTENT_AVAILABLE_AFTER: Duration = HUB_IN_SERVICE_AFTER;

/// The `HubContentStatus` member an import is in while the clock has not finished it.
pub const HUB_CONTENT_STATUS_IMPORTING: &str = "Importing";

/// The `HubContentStatus` member a stored content version settles in: the terminal status
/// of a version whose import is done, and the status a version that imports nothing (a
/// reference to content another hub holds) is written in.
pub const HUB_CONTENT_STATUS_AVAILABLE: &str = "Available";

/// The `HubContentVersion` the FIRST version of a content takes when the import names
/// none: the lowest version the modelled `^\d{1,4}.\d{1,4}.\d{1,4}$` form spells for a
/// released revision.
pub const HUB_CONTENT_FIRST_VERSION: &str = "1.0.0";

/// The `HubContentType` member a MODEL carries
/// (`smithy_query(query="shape",shape="HubContentType")`), which is the one content type
/// `SageMakerPublicHubContentArn`'s pattern spells and so the only kind of content a
/// reference can point at.
pub const HUB_CONTENT_TYPE_MODEL: &str = "Model";

/// The `HubContentType` member a content REFERENCING a model in another hub carries — what
/// `CreateHubContentReference` records and `DeleteHubContentReference` releases, that
/// member's own doc naming it "the only supported type of hub content reference".
pub const HUB_CONTENT_TYPE_MODEL_REFERENCE: &str = "ModelReference";

/// The `HubContentSupportStatus` member content the service still serves carries
/// (`smithy_query(query="shape",shape="HubContentSupportStatus")`: `Deprecated`,
/// `Restricted`, `Supported`).
pub const HUB_CONTENT_SUPPORT_STATUS_SUPPORTED: &str = "Supported";

/// The second schema version of a hub content DOCUMENT, in the dotted form
/// `DocumentSchemaVersion` carries: the major revision a content type whose document schema
/// has moved on declares ([`HUB_CONTENT_DOCUMENT_VALIDATORS`]).
pub const HUB_CONTENT_SECOND_SCHEMA_VERSION: &str = "2.0.0";

/// Every `DocumentSchemaVersion` this service has a hub content DOCUMENT VALIDATOR for, per
/// `HubContentType` — one row per member of the modelled `HubContentType` enum (`Model`,
/// `Notebook`, `ModelReference`, `DataSet`, `JsonDoc`,
/// `smithy_query(query="shape",shape="HubContentType")`), each naming the schema versions
/// registered for that content type.
///
/// `DocumentSchemaVersion` is "the version of the hub content schema to import", and its
/// modelled pattern bounds only the dotted FORM of the value: which schema versions the
/// service can actually validate a document against is a property of the service AND OF THE
/// CONTENT TYPE — each type's document has a schema of its own, so each has its own set of
/// registered versions — which is why an import naming a pair no validator is registered for
/// is refused ([`document_validator_missing`]) rather than stored, and why the refusal names
/// BOTH the content type and the version. Recorded wire behaviour refuses a `Notebook`
/// document declaring schema `2.0.0` while accepting the same content at `1.0.0`, and accepts
/// a `JsonDoc` document declaring `2.0.0`: the registered set differs per content type, so a
/// schema version joins a type by being added to that type's own row.
pub const HUB_CONTENT_DOCUMENT_VALIDATORS: &[(&str, &[&str])] = &[
    (HUB_CONTENT_TYPE_MODEL, &[HUB_CONTENT_FIRST_VERSION]),
    ("Notebook", &[HUB_CONTENT_FIRST_VERSION]),
    (
        HUB_CONTENT_TYPE_MODEL_REFERENCE,
        &[HUB_CONTENT_FIRST_VERSION],
    ),
    ("DataSet", &[HUB_CONTENT_FIRST_VERSION]),
    (
        "JsonDoc",
        &[HUB_CONTENT_FIRST_VERSION, HUB_CONTENT_SECOND_SCHEMA_VERSION],
    ),
];

/// The `DocumentSchemaVersion`s this service has a document validator registered for at
/// `content_type` — that type's own row of [`HUB_CONTENT_DOCUMENT_VALIDATORS`], and nothing
/// at all for a content type no row names.
#[must_use]
pub fn hub_content_document_validators(content_type: &str) -> &'static [&'static str] {
    HUB_CONTENT_DOCUMENT_VALIDATORS
        .iter()
        .find(|(registered_type, _)| *registered_type == content_type)
        .map_or(&[], |(_, registered_versions)| *registered_versions)
}

/// Whether this service has a document validator registered for `content_type` at
/// `schema_version` — i.e. whether that version is one of the versions registered for that
/// content type ([`hub_content_document_validators`]).
#[must_use]
pub fn hub_content_document_validator(content_type: &str, schema_version: &str) -> bool {
    hub_content_document_validators(content_type).contains(&schema_version)
}

/// How an import naming a (`HubContentType`, `DocumentSchemaVersion`) pair with no
/// registered validator is refused: the entity that is missing, then the pair the request
/// named, both verbatim as sent.
pub fn document_validator_missing(content_type: &str, schema_version: &str) -> String {
    format!(
        "Document validator does not exist for content type {content_type} with version \
         {schema_version}."
    )
}

/// The largest value one dotted component of a `HubContentVersion` can hold, from the
/// member's own `^\d{1,4}.\d{1,4}.\d{1,4}$` pattern: four digits.
const HUB_CONTENT_VERSION_COMPONENT_MAX: u32 = 9_999;

/// The most dependencies one content version reports, i.e. the modelled
/// `HubContentDependencyList`'s own `@length` ceiling (`len 0..50`).
pub const HUB_CONTENT_DEPENDENCY_MAX: usize = 50;

/// The `HubContentVersion` an import that names none takes when the hub already holds
/// `greatest`, the greatest version of that content: the next revision above it.
///
/// AWS documents no default for the member, so the emulator mints the next version in the
/// modelled dotted form, carrying into the component above when one is at its four-digit
/// ceiling, so every import of the same content is ordered above the versions before it.
/// A content whose every component is already at that ceiling has no next version and
/// keeps `greatest`, which the writer then refuses as the version already held.
pub fn next_hub_content_version(greatest: &str) -> String {
    let (major, minor, patch) = version_key(greatest);
    let (major, minor, patch) = if patch < HUB_CONTENT_VERSION_COMPONENT_MAX {
        (major, minor, patch + 1)
    } else if minor < HUB_CONTENT_VERSION_COMPONENT_MAX {
        (major, minor + 1, 0)
    } else if major < HUB_CONTENT_VERSION_COMPONENT_MAX {
        (major + 1, 0, 0)
    } else {
        (major, minor, patch)
    };
    format!("{major}.{minor}.{patch}")
}

/// The member of a hub content document that declares the content's dependencies.
///
/// The document "describes information about the hub content such as type, associated
/// containers, scripts, and more" (`HubContentDocument`), and the dependencies a reader
/// reports are "the location of any dependencies that the hub content has, such as
/// scripts, model artifacts, datasets, or notebooks"
/// (`DescribeHubContent$HubContentDependencies`) — i.e. what the document declares under
/// this member, each entry carrying the two members the modelled `HubContentDependency`
/// has.
const DOCUMENT_DEPENDENCIES: &str = "Dependencies";

/// The dependencies `document` declares, as `DescribeHubContent` reports them.
///
/// Read out of the stored document rather than from anything the request said separately:
/// the document is the one place the content's dependencies are stated, so a reader cannot
/// report a location the imported document does not carry. A document that is not an
/// object, or that declares no [`DOCUMENT_DEPENDENCIES`] list, has none; an entry that
/// names neither path is not a location and is left out; and no more than the modelled
/// [`HUB_CONTENT_DEPENDENCY_MAX`] are reported.
pub fn hub_content_dependencies(document: &str) -> Vec<HubContentDependency> {
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(document) else {
        return Vec::new();
    };
    let Some(declared) = parsed.get(DOCUMENT_DEPENDENCIES).and_then(|member| member.as_array())
    else {
        return Vec::new();
    };
    declared
        .iter()
        .map(|entry| HubContentDependency {
            dependency_origin_path: entry
                .get("DependencyOriginPath")
                .and_then(|path| path.as_str())
                .map(str::to_string),
            dependency_copy_path: entry
                .get("DependencyCopyPath")
                .and_then(|path| path.as_str())
                .map(str::to_string),
        })
        .filter(|dependency| {
            dependency.dependency_origin_path.is_some() || dependency.dependency_copy_path.is_some()
        })
        .take(HUB_CONTENT_DEPENDENCY_MAX)
        .collect()
}

/// How a write that would add a content version a hub already holds is refused, carried
/// on the modelled `ResourceInUse`: the version that collided, which is what identifies
/// the record already there once the hub, the type and the name are the request's own.
pub fn hub_content_version_in_use(version: &str) -> String {
    format!("Hub content with version {version} already exists.")
}

/// How a write that names a `HubContentVersion` ordering BELOW the greatest version the
/// hub already holds of that content is refused.
///
/// A content's versions only move forward: `HubContentVersion` is "the version of the hub
/// content to import", and an import that names a version below the content's current
/// revision would insert a revision behind the one the hub already serves. Recorded wire
/// behaviour refuses it as a `ValidationException`, and the sentence is fixed text that
/// carries nothing from the request.
pub const HUB_CONTENT_VERSION_BELOW_LATEST: &str =
    "You cannot import hub content with a version smaller than the latest version.";

/// The members `UpdateHubContent` changes, in the order the service lists them when a
/// request carries none of them ([`hub_content_update_incomplete`]).
///
/// The operation's own doc says "in addition to the required request fields, specify at
/// least one of the following fields to update", and these are those fields
/// (`smithy_query(query="operation",operation="UpdateHubContent")`): everything in the
/// input beside the four members that NAME the version.
pub const HUB_CONTENT_UPDATABLE_MEMBERS: [&str; 5] = [
    "HubContentDisplayName",
    "HubContentDescription",
    "HubContentMarkdown",
    "HubContentSearchKeywords",
    "SupportStatus",
];

/// How an update that carries none of the members it could change is refused: the request
/// is incomplete, and the fields one of which it must carry are
/// [`HUB_CONTENT_UPDATABLE_MEMBERS`]. Fixed text, carrying nothing from the request.
pub fn hub_content_update_incomplete() -> String {
    let (last, leading) = HUB_CONTENT_UPDATABLE_MEMBERS
        .split_last()
        .expect("the updatable members are a non-empty list");
    format!(
        "Update request is incomplete. You must provide a value for at least one of the \
         following fields: {}, or {last}.",
        leading.join(", ")
    )
}

/// How the tag operations refuse a `ResourceArn` that names hub content in a form they do
/// not address — an ARN of one VERSION of a content ([`hub_content_arn`]) rather than of
/// the content itself ([`hub_content_arn_of_name`]).
///
/// Tags belong to the hub CONTENT, so the ARN a tag operation takes is the content's own,
/// the one `CreateHubContentReference` answers; recorded wire behaviour refuses an ARN that
/// carries a version segment as a malformed hub-content ARN rather than answering the
/// version's tags. Fixed text, carrying nothing from the request.
pub const INVALID_HUB_CONTENT_ARN: &str = "Invalid SageMaker Hub Content ARN provided";

/// Whether `resource_path` — the part of a hub-content ARN after its `hub-content/` kind
/// segment — names one CONTENT, i.e. carries exactly `<hub>/<type>/<name>` and no version.
#[must_use]
pub fn hub_content_arn_names_a_content(resource_path: &str) -> bool {
    resource_path.split('/').count() == 3
}

/// The stored hub content version the CONTENT ARN `arn` addresses
/// ([`hub_content_arn_of_name`]): the content's current revision, since the store is keyed
/// by the parsed version ascending and a tag set belongs to the content rather than to one
/// revision of it.
///
/// Takes the store's map rather than the state struct, so the tag accessors reach it beside
/// their own borrows of the other stores.
pub fn hub_content_of_arn<'contents>(
    contents: &'contents BTreeMap<HubContentKey, HubContent>,
    arn: &str,
) -> Option<&'contents HubContent> {
    contents
        .values()
        .rfind(|content| unversioned_hub_content_arn(content) == Some(arn))
}

/// The tag list of the hub content [`hub_content_of_arn`] resolves, to add to or remove
/// from.
///
/// Resolves the record's KEY first and reaches for the record itself after, so one mutable
/// borrow of the store answers the lookup.
pub fn hub_content_tags_mut<'contents>(
    contents: &'contents mut BTreeMap<HubContentKey, HubContent>,
    arn: &str,
) -> Option<&'contents mut Vec<Tag>> {
    let key = contents
        .iter()
        .rfind(|(_, content)| unversioned_hub_content_arn(content) == Some(arn))
        .map(|(key, _)| key.clone())?;
    contents.get_mut(&key).map(|content| &mut content.tags)
}

/// `content`'s own ARN with its version segment cut off — the ARN of the CONTENT rather
/// than of this one version of it ([`hub_content_arn_of_name`]) — or `None` when the
/// record's ARN does not end in this version.
fn unversioned_hub_content_arn(content: &HubContent) -> Option<&str> {
    content
        .arn
        .strip_suffix(&content.version)?
        .strip_suffix('/')
}

/// How an operation that cannot resolve the hub content a request names states it: the
/// entity, what the request named it by, and `does not exist.` — the sentence the hub
/// family words its own missing resource with ([`hub_not_found`]), over the content.
///
/// The sentence names the CONTENT, never the version, even where the request pinned one:
/// recorded wire behaviour words the fact over `HubContentName` alone, so a reader and a
/// delete of one version answer the same sentence a reader of the content answers.
pub fn hub_content_not_found(content_name: &str) -> String {
    format!("Hub content with name {content_name} does not exist.")
}

impl HubContent {
    /// Materialise the `Importing` -> `Available` transition the clock already owes this
    /// version.
    ///
    /// The one write a reporting operation may make: the transition was due at
    /// [`HubContent::available_at`] whether or not anybody read the version, so the
    /// observer makes no difference to the result. `last_modified_time` moves to the
    /// instant the transition was due, not to "now", so the value is stable across later
    /// reads.
    ///
    /// Answers whether the transition happened on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        if self.status == HUB_CONTENT_STATUS_IMPORTING && now >= self.available_at {
            self.status = HUB_CONTENT_STATUS_AVAILABLE.to_string();
            self.last_modified_time = self.available_at;
            return true;
        }
        false
    }
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Every stored version of ONE hub content — the hub, the `HubContentType` and the
    /// `HubContentName` that identify it — ordered by version ascending, as the store
    /// keys them.
    ///
    /// The one place the version set of a content is resolved, so the writer that mints the
    /// next version and the readers that report the latest one cannot disagree about which
    /// records belong to one content.
    pub fn hub_content_versions(
        &self,
        hub_name: &str,
        content_type: &str,
        content_name: &str,
    ) -> Vec<&HubContent> {
        self.hub_contents
            .iter()
            .filter(|(key, _)| {
                key.hub_name == hub_name
                    && key.hub_content_type == content_type
                    && key.hub_content_name == content_name
            })
            .map(|(_, content)| content)
            .collect()
    }

    /// ONE stored version of one hub content — the hub, the `HubContentType`, the
    /// `HubContentName` and the `HubContentVersion` that together name it — to modify in
    /// place.
    ///
    /// Resolves the record's KEY first and reaches for the record after, so one mutable
    /// borrow of the store answers the lookup. The four members are the ones every
    /// hub-content operation that addresses a single version requires, so a write and a
    /// read of those members reach the same record.
    pub fn hub_content_version_mut(
        &mut self,
        hub_name: &str,
        content_type: &str,
        content_name: &str,
        version: &str,
    ) -> Option<&mut HubContent> {
        let key = self
            .hub_contents
            .keys()
            .find(|key| {
                key.hub_name == hub_name
                    && key.hub_content_type == content_type
                    && key.hub_content_name == content_name
                    && key.version_text == version
            })
            .cloned()?;
        self.hub_contents.get_mut(&key)
    }

    /// Materialise the `Importing` -> `Available` transition the clock owes every stored
    /// content version, and answer the ARNs that moved.
    ///
    /// Every reader of the hub-content store settles through this one pass, so a listing
    /// and a describe at the same instant report the same status.
    pub fn settle_hub_contents(&mut self, now: SystemTime) -> Vec<String> {
        let mut settled = Vec::new();
        for content in self.hub_contents.values_mut() {
            if content.settle_status(now) {
                settled.push(content.arn.clone());
            }
        }
        settled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a document validator is registered per CONTENT TYPE, so a schema version one
    /// content type's document declares is not thereby registered for another's.
    #[test]
    fn a_document_validator_is_registered_per_content_type() {
        // Every registered pair is accepted — read off the registry itself, so a row added
        // there is covered here — and a version no row of that type names is not, whichever
        // type registers it.
        for (content_type, registered) in HUB_CONTENT_DOCUMENT_VALIDATORS {
            for version in *registered {
                assert!(
                    hub_content_document_validator(content_type, version),
                    "case {content_type}/{version}: a registered pair must have a validator"
                );
            }
            // Rows differ along the version asked for: below the registered one, just above
            // it, far above it, and the second major revision another content type
            // registers.
            let unregistered = ["0.0.1", "1.0.1", "1.1.0", "2.0.0", "9999.9999.9999"];
            for version in unregistered
                .iter()
                .filter(|version| !registered.contains(version))
            {
                assert!(
                    !hub_content_document_validator(content_type, version),
                    "case {content_type}/{version}: a version this content type does not \
                     register must have no validator"
                );
            }
        }
        // A content type no row names registers nothing at all.
        assert!(
            hub_content_document_validators("NoSuchType").is_empty(),
            "case NoSuchType: an unregistered content type registers no schema version, got \
             {:?}",
            hub_content_document_validators("NoSuchType")
        );
    }

    /// RULE: the next version above one the hub holds is the next revision in the modelled
    /// dotted form, carrying into the component above at the four-digit ceiling.
    #[test]
    fn the_next_version_is_the_next_revision() {
        // Rows differ along WHICH component is at its ceiling: none, the patch, the patch
        // and the minor, and every one of them — the last having no next version at all.
        let cases = [
            ("1.0.0", "1.0.1"),
            ("1.9.0", "1.9.1"),
            ("1.10.0", "1.10.1"),
            ("0.0.0", "0.0.1"),
            ("1.0.9999", "1.1.0"),
            ("1.9999.9999", "2.0.0"),
            ("9999.9999.9999", "9999.9999.9999"),
        ];
        for (held, expected) in cases {
            let minted = next_hub_content_version(held);
            assert_eq!(
                minted, expected,
                "case {held}: expected the next version {expected}, got {minted}"
            );
            assert!(
                version_key(&minted) >= version_key(held),
                "case {held}: the minted version must not order below the held one, \
                 got {minted}"
            );
        }
    }

    /// RULE: the dependencies a content reports are the ones its document declares, and a
    /// document that declares none has none.
    #[test]
    fn dependencies_are_read_out_of_the_document() {
        let one = r#"{"Dependencies":[{"DependencyOriginPath":"s3://bucket/script.py",
            "DependencyCopyPath":"code/script.py"}]}"#;
        let partial = r#"{"Dependencies":[{"DependencyOriginPath":"s3://bucket/model.tar.gz"},
            {"DependencyCopyPath":"artifacts/"},{"DependencyType":"Script"}]}"#;
        // Rows differ along the shape of the document: no dependencies, one, entries
        // carrying one path or neither, a document that is not an object and one that is
        // not JSON at all.
        let cases: [(&str, &str, usize); 7] = [
            ("empty-object", "{}", 0),
            ("empty-list", r#"{"Dependencies":[]}"#, 0),
            ("one-dependency", one, 1),
            ("partial-entries", partial, 2),
            ("not-an-object", "[]", 0),
            ("not-json", "not a document", 0),
            ("notebook-document", r#"{"Notebook":"intro.ipynb"}"#, 0),
        ];
        for (case, document, expected) in cases {
            let read = hub_content_dependencies(document);
            assert_eq!(
                read.len(),
                expected,
                "case {case}: expected {expected} dependencies, got {read:?}"
            );
        }

        let read = hub_content_dependencies(one);
        assert_eq!(
            read[0].dependency_origin_path.as_deref(),
            Some("s3://bucket/script.py"),
            "case one-dependency: the origin path the document declares, got {read:?}"
        );
        assert_eq!(
            read[0].dependency_copy_path.as_deref(),
            Some("code/script.py"),
            "case one-dependency: the copy path the document declares, got {read:?}"
        );
    }

    /// RULE: no more dependencies are reported than the modelled list holds, whatever the
    /// document declares.
    #[test]
    fn the_reported_dependencies_stay_inside_the_modelled_list() {
        // Rows: under the modelled ceiling, exactly at it, and past it.
        for declared in [
            HUB_CONTENT_DEPENDENCY_MAX - 1,
            HUB_CONTENT_DEPENDENCY_MAX,
            HUB_CONTENT_DEPENDENCY_MAX + 1,
        ] {
            let entries: Vec<String> = (0..declared)
                .map(|index| format!(r#"{{"DependencyOriginPath":"s3://bucket/{index}"}}"#))
                .collect();
            let document = format!(r#"{{"Dependencies":[{}]}}"#, entries.join(","));
            let read = hub_content_dependencies(&document);
            assert_eq!(
                read.len(),
                declared.min(HUB_CONTENT_DEPENDENCY_MAX),
                "case {declared} declared: expected at most {HUB_CONTENT_DEPENDENCY_MAX} \
                 reported, got {}",
                read.len()
            );
        }
    }
}
