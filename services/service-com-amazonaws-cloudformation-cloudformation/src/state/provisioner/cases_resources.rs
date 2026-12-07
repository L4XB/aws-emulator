// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the Amazon Connect Cases estate: the four
//! `AWS::Cases::*` types a template declares — the case DOMAIN every other resource of that
//! service hangs off, the TEMPLATE a case is created from, the CASE itself and the RELATED
//! ITEM associated with one. One file of [`super`]'s per-type arms and of its catalogue,
//! dispatched to by its `Provisioner::CasesResource` variant, which carries which of the four
//! the declaration is ([`Resource`]).
//!
//! Each is created by that service's own call — `CreateDomain`, `CreateTemplate`,
//! `CreateCase`, `CreateRelatedItem` — read back by its own `GetDomain`/`GetTemplate`/
//! `GetCase`/`SearchAllRelatedItems` and removed by its own `DeleteDomain`/`DeleteTemplate`/
//! `DeleteCase`/`DeleteRelatedItem`, on the `restJson1` wire that service's model declares. So
//! a resource a stack creates is the same resource a client's own call would have created, and
//! that service's own read reports it.
//!
//! ## What addresses one resource
//!
//! Every one of the four is identified by the ARN that service MINTS for it — the primary
//! identifier of each type and what its `Ref` returns — so that ARN is the resource's physical
//! id ([`super::super::template::identity_is_service_assigned`] names all four) and the
//! stand-in the naming rules computed is replaced by it.
//!
//! None of those ARNs is what the OPERATIONS take, though: that service addresses a domain by
//! its `domainId`, a template by `domainId` and `templateId`, a case by `domainId` and
//! `caseId`, and a related item by `domainId`, `caseId` and `relatedItemId`. Each of those
//! identifiers is a segment of the resource's own ARN — `domain/<domainId>`,
//! `domain/<domainId>/template/<templateId>`, `domain/<domainId>/case/<caseId>` and
//! `domain/<domainId>/case/<caseId>/related-item/<relatedItemId>` — so one reading of the ARN
//! ([`Address::of`]) serves every call these arms make, and no arm keeps a second copy of an
//! identifier the ARN already carries.
//!
//! ## What travels onto the call
//!
//! A declared property IS the member of the same name with its initial letter lower-cased:
//! that model spells every member of these creates in lower camel case where the resource type
//! spells the property in upper camel case (`RequiredFields: [{FieldId}]` is
//! `requiredFields: [{fieldId}]`, `Content: {Comment: {Body}}` is `content: {comment: {body}}`),
//! nested structures and unions included. So the declaration is the request, re-cased by the
//! one walk this service has for that ([`lower_camel_members`]), less the identifiers that are
//! `@httpLabel`s of the URI rather than body members. A declared property no arm maps is
//! REFUSED rather than dropped ([`refuse_unmapped_properties`]), so a stack never reports a
//! resource configured with less than its declaration asked for.
//!
//! None of the four types publishes a `Tags` property but the CASE, whose own `CreateCase`
//! takes a `MutableTags` map: a case a stack creates carries the declaration's own tags beside
//! the ones CloudFormation gives every resource it provisions, and the other three creates
//! carry no tag member at all.

use super::*;

/// Which of the four Amazon Connect Cases resources a declaration is, carried by the one
/// `Provisioner` variant these arms are reached through so the four share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::Cases::Domain`.
    Domain,
    /// `AWS::Cases::Template`.
    Template,
    /// `AWS::Cases::Case`.
    Case,
    /// `AWS::Cases::RelatedItem`.
    RelatedItem,
}

/// The case DOMAIN: "a container for all case data, such as cases, fields, templates and
/// layouts" (`CreateDomain`), which every other resource of that service is scoped to.
pub(in crate::state) const CASES_DOMAIN: &str = "AWS::Cases::Domain";

/// The TEMPLATE a case is created from: "the structure for a case" — its required fields and
/// the layouts it is displayed with.
pub(in crate::state) const CASES_TEMPLATE: &str = "AWS::Cases::Template";

/// The CASE itself: the record created from a template with a value for each of its fields.
pub(in crate::state) const CASES_CASE: &str = "AWS::Cases::Case";

/// The RELATED ITEM associated with a case: a comment, a contact, a file, an SLA, another
/// case or a custom record.
pub(in crate::state) const CASES_RELATED_ITEM: &str = "AWS::Cases::RelatedItem";

/// Which of the four a resource type is, or `None` for a type that is not one of this
/// family's — the catalogue [`super::provisioner_for`] falls through to.
///
/// The ONE reading of those names, so the registry of recognised types, the return-value
/// catalogue and the provisioning arms cannot disagree about which type is which resource.
pub(in crate::state) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        CASES_DOMAIN => Some(Resource::Domain),
        CASES_TEMPLATE => Some(Resource::Template),
        CASES_CASE => Some(Resource::Case),
        CASES_RELATED_ITEM => Some(Resource::RelatedItem),
        _ => None,
    }
}

/// Every `AWS::Cases::*` type a template may declare, in one list: the catalogue of recognised
/// types ([`crate::state::resource_types`]) and the catalogue of the types this emulator
/// publishes return values for ([`crate::state::template::IMPLEMENTED_RESOURCE_TYPES`]) are
/// each checked against it, so a type this file registers is recognised at submit AND
/// provisioned.
#[cfg(test)]
pub(in crate::state) const EVERY_CASES_TYPE: &[&str] =
    &[CASES_CASE, CASES_DOMAIN, CASES_RELATED_ITEM, CASES_TEMPLATE];

/// Amazon Connect Cases' signing name, from its own model (`sigv4Name: cases`, which is also
/// its `awsService.arnNamespace`). It speaks `restJson1`, so its calls ride on
/// [`call_rest_json_named`], each on the URI its own operation's `@http` binding declares,
/// naming the operation so a refusal is reported the way that service's own SDK raises it.
const CASES_SIGNING_NAME: &str = "cases";

/// The error code that service answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of every read, update and delete of it).
/// Judged on the CODE and never on a message, which carries the request's own identifiers.
const CASES_NOT_FOUND: &str = "ResourceNotFoundException";

/// The collection a domain is created in and addressed under (`/domains`, with the `domainId`
/// `@httpLabel` of every other call beneath it).
const DOMAINS_URI: &str = "/domains";

/// The sub-collections of one domain: its templates, its cases, and the related items of one
/// of those cases — each the path segment that service's own `@http` bindings name.
const TEMPLATES_SEGMENT: &str = "templates";
const CASES_SEGMENT: &str = "cases";
const RELATED_ITEMS_SEGMENT: &str = "related-items";

/// The URI `SearchAllRelatedItems` reads a domain's related items at
/// (`POST /domains/{domainId}/related-items-search`).
const RELATED_ITEMS_SEARCH_SEGMENT: &str = "related-items-search";

/// The segments one resource's ARN carries its identifiers in: `domain/<domainId>`, with
/// `template/<templateId>`, `case/<caseId>` and `case/<caseId>/related-item/<relatedItemId>`
/// beneath it — the resource paths that service builds each ARN with.
const DOMAIN_ARN_SEGMENT: &str = "domain";
const TEMPLATE_ARN_SEGMENT: &str = "template";
const CASE_ARN_SEGMENT: &str = "case";
const RELATED_ITEM_ARN_SEGMENT: &str = "related-item";

/// How many `:`-separated fields an ARN has before its resource path:
/// `arn:<partition>:<service>:<region>:<account>:<resource>`.
const ARN_FIELDS_BEFORE_RESOURCE: usize = 5;

/// The ARN namespace Amazon Connect Cases mints its resources under (that model's
/// `awsService.arnNamespace`, which is also its signing name).
const CASES_ARN_NAMESPACE: &str = "cases";

/// The ARN of one resource of this family, built from the resource PATH that service puts the
/// identifiers in ([`domain_path`] and its siblings).
///
/// Here, beside the reading of those ARNs, so the stand-in the naming rules compute for a
/// resource and the identifiers these arms address it by cannot be built differently.
fn resource_arn(region: &str, path: &str) -> String {
    ::emulator_server::emulator_arn(CASES_ARN_NAMESPACE, region, path)
}

/// `domain/<domainId>`: the resource path of a case domain's own ARN.
fn domain_path(domain_id: &str) -> String {
    format!("{DOMAIN_ARN_SEGMENT}/{domain_id}")
}

/// `domain/<domainId>/template/<templateId>`: a template is a resource OF its domain, so its
/// ARN extends the domain's.
fn template_path(domain_id: &str, template_id: &str) -> String {
    format!(
        "{}/{TEMPLATE_ARN_SEGMENT}/{template_id}",
        domain_path(domain_id)
    )
}

/// `domain/<domainId>/case/<caseId>`: a case is a resource OF its domain the same way.
fn case_path(domain_id: &str, case_id: &str) -> String {
    format!("{}/{CASE_ARN_SEGMENT}/{case_id}", domain_path(domain_id))
}

/// `domain/<domainId>/case/<caseId>/related-item/<relatedItemId>`: a related item is a resource
/// OF its case, so its ARN extends that case's.
fn related_item_path(domain_id: &str, case_id: &str, related_item_id: &str) -> String {
    format!(
        "{}/{RELATED_ITEM_ARN_SEGMENT}/{related_item_id}",
        case_path(domain_id, case_id)
    )
}

/// The operations these arms call, as that service's own model names them.
const CREATE_DOMAIN: &str = "CreateDomain";
const GET_DOMAIN: &str = "GetDomain";
const DELETE_DOMAIN: &str = "DeleteDomain";
const CREATE_TEMPLATE: &str = "CreateTemplate";
const GET_TEMPLATE: &str = "GetTemplate";
const UPDATE_TEMPLATE: &str = "UpdateTemplate";
const DELETE_TEMPLATE: &str = "DeleteTemplate";
const CREATE_CASE: &str = "CreateCase";
const GET_CASE: &str = "GetCase";
const UPDATE_CASE: &str = "UpdateCase";
const DELETE_CASE: &str = "DeleteCase";
const CREATE_RELATED_ITEM: &str = "CreateRelatedItem";
const DELETE_RELATED_ITEM: &str = "DeleteRelatedItem";
const SEARCH_ALL_RELATED_ITEMS: &str = "SearchAllRelatedItems";

/// The members each create answers the identity that service minted in, as
/// `(attribute, member)`: the ARN that is the type's primary identifier and the id that ARN is
/// built around, which is the handle that service's own calls take.
///
/// Source: each type's own "Return values" section, whose attributes are exactly the members
/// of that resource's create and read (`smithy_query(query="operation",
/// operation="CreateDomain,CreateTemplate,CreateCase,CreateRelatedItem",
/// model_path="services/service-com-amazonaws-connectcases-amazonconnectcases/smithy-model/\
/// com-amazonaws-connectcases-amazonconnectcases.json")`). Each is that service's to produce,
/// so each is a STAND-IN until the create has reported what it really answered.
const DOMAIN_ATTRIBUTES: &[(&str, &str)] = &[
    ("DomainArn", "domainArn"),
    ("DomainId", "domainId"),
    ("DomainStatus", "domainStatus"),
];
const TEMPLATE_ATTRIBUTES: &[(&str, &str)] =
    &[("TemplateArn", "templateArn"), ("TemplateId", "templateId")];
const CASE_ATTRIBUTES: &[(&str, &str)] = &[("CaseArn", "caseArn"), ("CaseId", "caseId")];
const RELATED_ITEM_ATTRIBUTES: &[(&str, &str)] = &[
    ("RelatedItemArn", "relatedItemArn"),
    ("RelatedItemId", "relatedItemId"),
];

/// The attribute NAMES each type publishes, which is the other half of the catalogue above —
/// what the stand-in table reads ([`super::super::template::published_attribute_names`]).
///
/// Stated in the SORTED order a resource's own attribute map holds them in, because that is
/// the order the stand-in table computes them in.
pub(in crate::state) const CASES_DOMAIN_ATTRIBUTE_NAMES: &[&str] =
    &["DomainArn", "DomainId", "DomainStatus"];
pub(in crate::state) const CASES_TEMPLATE_ATTRIBUTE_NAMES: &[&str] =
    &["TemplateArn", "TemplateId"];
pub(in crate::state) const CASES_CASE_ATTRIBUTE_NAMES: &[&str] = &["CaseArn", "CaseId"];
pub(in crate::state) const CASES_RELATED_ITEM_ATTRIBUTE_NAMES: &[&str] =
    &["RelatedItemArn", "RelatedItemId"];

/// The attribute NAMES one type publishes, or the empty list for a type that is not one of
/// this family's — the one reading the return-value catalogue keys.
pub(in crate::state) fn attribute_names(resource_type: &str) -> Option<&'static [&'static str]> {
    let names = match resource_of(resource_type)? {
        Resource::Domain => CASES_DOMAIN_ATTRIBUTE_NAMES,
        Resource::Template => CASES_TEMPLATE_ATTRIBUTE_NAMES,
        Resource::Case => CASES_CASE_ATTRIBUTE_NAMES,
        Resource::RelatedItem => CASES_RELATED_ITEM_ATTRIBUTE_NAMES,
    };
    Some(names)
}

/// The properties of each type that are `@httpLabel`s of the URI rather than members of the
/// request BODY: the domain every resource is scoped to, and the case a related item hangs
/// off. They are dropped from the re-cased declaration because the URI already carries them,
/// and a body member of the same name is none this model declares.
///
/// Visible to the rest of this service's state because the stand-in identity the naming rules
/// compute for a child of a domain is built over the parents its declaration names.
pub(in crate::state) const DOMAIN_ID_PROPERTY: &str = "DomainId";
pub(in crate::state) const CASE_ID_PROPERTY: &str = "CaseId";

/// The property a case states the template it is created from in, which is a member of
/// `CreateCase`'s own BODY rather than a label of its URI — and, like the two above, an
/// identifier of this family ([`IDENTIFIER_PROPERTIES`]).
pub(in crate::state) const TEMPLATE_ID_PROPERTY: &str = "TemplateId";

/// The properties of these types that name a RESOURCE of this family, whichever side of the
/// request they travel on.
///
/// A declaration names a sibling resource through its `Ref`, which every one of these types
/// returns the resource's ARN as, while the operations take the identifier that ARN is built
/// around. Both are the one identity, so a value stated as one of this family's ARNs is read as
/// the identifier it carries ([`declared_identifier`]).
const IDENTIFIER_PROPERTIES: &[&str] =
    &[CASE_ID_PROPERTY, DOMAIN_ID_PROPERTY, TEMPLATE_ID_PROPERTY];

/// What an attribute of one of these types is NAMED after: the ARN that service minted, or the
/// identifier that ARN is built around. Every attribute of every one of the four ends in one
/// of the two, bar the domain's own STATUS — which is why the stand-in table reads these two
/// suffixes and treats anything else as a value only that service reports.
const ARN_ATTRIBUTE_SUFFIX: &str = "Arn";
const ID_ATTRIBUTE_SUFFIX: &str = "Id";

/// The one published value of this family that is neither the ARN nor the identifier it is
/// built around: the status a case domain is in, which Amazon Connect Cases reports for itself.
pub(in crate::state) const DOMAIN_STATUS_ATTRIBUTE: &str = "DomainStatus";

/// The identity and the published values the NAMING RULES give one resource of this family,
/// before that service has been asked for it: the ARN built over the parents the declaration
/// names (`domain_id` and, for a related item, `case_id`), around `minted` — an identifier of
/// the form that service mints — with every attribute the type publishes read off the pair.
/// `unavailable` is what the one attribute that is neither stands in with.
///
/// Here, beside the arms that provision these resources, so the identity the rules compute for
/// one and the identity those arms address it by cannot be built differently
/// ([`crate::state::template::return_values`] calls this for its own catalogue entry, and
/// `crate::state::provisioning` re-points what it answers at what the create really returned).
pub(in crate::state) fn stand_in_return_values(
    resource_type: &str,
    region: &str,
    minted: &str,
    domain_id: &str,
    case_id: &str,
    unavailable: &str,
) -> (String, BTreeMap<String, String>) {
    let path = match resource_of(resource_type) {
        Some(Resource::Template) => template_path(domain_id, minted),
        Some(Resource::Case) => case_path(domain_id, minted),
        Some(Resource::RelatedItem) => related_item_path(domain_id, case_id, minted),
        // The DOMAIN, which is the fourth of the types this serves and the one every other
        // ARN of this family is built under.
        _ => domain_path(minted),
    };
    let arn = resource_arn(region, &path);
    let mut attributes = BTreeMap::new();
    for attribute in attribute_names(resource_type).unwrap_or_default() {
        let value = if attribute.ends_with(ARN_ATTRIBUTE_SUFFIX) {
            arn.clone()
        } else if attribute.ends_with(ID_ATTRIBUTE_SUFFIX) {
            minted.to_string()
        } else {
            unavailable.to_string()
        };
        attributes.insert((*attribute).to_string(), value);
    }
    (arn, attributes)
}

/// Every property of each type these arms carry onto the owning API, so a declaration stating
/// one outside the set is REFUSED rather than reported as created without it
/// ([`refuse_unmapped_properties`]).
///
/// Source: the members each of that service's own creates takes, spelled in the upper camel
/// case a resource type spells a property in (`smithy_query(query="operation",
/// operation="CreateDomain,CreateTemplate,CreateCase,CreateRelatedItem",
/// model_path="services/service-com-amazonaws-connectcases-amazonconnectcases/smithy-model/\
/// com-amazonaws-connectcases-amazonconnectcases.json")`) — the domain's name; the template's
/// domain, name, description, layout configuration, required fields, status, case rules and tag
/// propagation; the case's domain, template, field values, performing entity and tags; and the
/// related item's domain, case, type, content and performing entity.
///
/// A create's `clientToken` is not among them: it is that operation's `@idempotencyToken`,
/// which CloudFormation supplies for itself rather than publishing as a property.
const DOMAIN_MAPPED_PROPERTIES: &[&str] = &["Name"];
const TEMPLATE_MAPPED_PROPERTIES: &[&str] = &[
    "Description",
    DOMAIN_ID_PROPERTY,
    "LayoutConfiguration",
    "Name",
    "RequiredFields",
    "Rules",
    "Status",
    "TagPropagationConfigurations",
];
const CASE_MAPPED_PROPERTIES: &[&str] = &[
    DOMAIN_ID_PROPERTY,
    "Fields",
    "PerformedBy",
    TAGS_PROPERTY,
    TEMPLATE_ID_PROPERTY,
];
const RELATED_ITEM_MAPPED_PROPERTIES: &[&str] = &[
    CASE_ID_PROPERTY,
    "Content",
    DOMAIN_ID_PROPERTY,
    "PerformedBy",
    "Type",
];

/// The property a case states its own tag set in, the MEMBER `CreateCase` takes that set as,
/// and the MEMBERS of these requests whose map KEYS are the CALLER's own data rather than
/// modelled member names: a case's `tags` and the `tagMap` of a template's tag-propagation
/// configuration. An entry of one of those keeps the key the declaration gave it while its
/// value is walked as any other ([`lower_camel_members_except_data_keys`]) — re-casing a key
/// the caller chose would store a tag the declaration did not describe.
const TAGS_PROPERTY: &str = "Tags";
const TAGS_MEMBER: &str = "tags";
const DATA_KEYED_MEMBERS: &[&str] = &["tagMap", TAGS_MEMBER];

/// The properties `UpdateTemplate` and `UpdateCase` carry, which is what a changed declaration
/// can be applied with: `UpdateTemplate` takes every property of the type but the domain it
/// lives in, and `UpdateCase` takes a case's field values and the entity that performed the
/// edit (`smithy_query(query="operation", operation="UpdateTemplate,UpdateCase")` on that
/// model). A declaration restating any other property replaces the resource before an update
/// arm is reached ([`super::super::template::replacement_properties`]).
const TEMPLATE_UPDATABLE_PROPERTIES: &[&str] = &[
    "Description",
    "LayoutConfiguration",
    "Name",
    "RequiredFields",
    "Rules",
    "Status",
    "TagPropagationConfigurations",
];
const CASE_UPDATABLE_PROPERTIES: &[&str] = &["Fields", "PerformedBy"];

/// The scalar properties each type's own read reports back under the names the type declares,
/// for drift detection. A property that is a STRUCTURE or a LIST on the wire (a template's
/// layout configuration and required fields, a case's field values, a related item's content)
/// is left out, which is the position every arm whose property is not a scalar is in and what
/// [`drift`] documents.
const DOMAIN_REPORTED_PROPERTIES: &[(&str, &str)] = &[("Name", "name")];
const TEMPLATE_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("Description", "description"),
    ("Name", "name"),
    ("Status", "status"),
];
const CASE_REPORTED_PROPERTIES: &[(&str, &str)] = &[("TemplateId", "templateId")];
const RELATED_ITEM_REPORTED_PROPERTIES: &[(&str, &str)] =
    &[(CASE_ID_PROPERTY, "caseId"), ("Type", "type")];

/// The member `GetCase` takes the fields to report as, and the member one entry of it names a
/// field by: that read is "the fields that will be returned" of a case, so it names them.
const FIELDS_MEMBER: &str = "fields";
const FIELD_ID_MEMBER: &str = "id";

/// The property a case declares its field values under, and the member one entry of it names
/// the field by — the upper camel spelling of the two members above, which is how the type
/// spells them.
const FIELDS_PROPERTY: &str = "Fields";
const FIELD_ID_PROPERTY: &str = "Id";

/// The members of `SearchAllRelatedItems`' answer: the page of items and the cursor onto the
/// next one, with the member one item carries its own identifier in.
const RELATED_ITEMS_MEMBER: &str = "relatedItems";
const NEXT_TOKEN_MEMBER: &str = "nextToken";
const RELATED_ITEM_ID_MEMBER: &str = "relatedItemId";

/// How many pages of `SearchAllRelatedItems` a drift read follows before giving up on finding
/// the item: that read's `maxResults` is `@range(1..25)`, so a page holds at most 25 items and
/// this bounds the walk at the items of one domain a stack can have put there. A bound is what
/// keeps a read of a caller-filled collection from running without end.
const MAX_RELATED_ITEM_PAGES: usize = 40;

/// The identifiers one resource's ARN carries, which is what every call of that service on the
/// resource takes: the domain it is scoped to, the template or case beneath it, and the related
/// item beneath that case.
#[derive(Debug, Clone)]
struct Address {
    /// `domain/<domainId>`, which every ARN of that service opens with.
    domain_id: String,
    /// `template/<templateId>` or `case/<caseId>`, for a resource that is one.
    child_id: Option<String>,
    /// `related-item/<relatedItemId>`, for the item beneath a case.
    related_item_id: Option<String>,
}

impl Address {
    /// The identifiers `arn` carries, read off its resource path — `None` where the path is
    /// not one of the four that service builds.
    ///
    /// The ONE reading of those ARNs, so the create, the read, the update and the delete of a
    /// resource cannot address it differently.
    fn of(arn: &str) -> Option<Self> {
        let resource = arn
            .splitn(ARN_FIELDS_BEFORE_RESOURCE + 1, ':')
            .nth(ARN_FIELDS_BEFORE_RESOURCE)?;
        let segments: Vec<&str> = resource.split('/').collect();
        if segments.first().copied() != Some(DOMAIN_ARN_SEGMENT) {
            return None;
        }
        let mut address = Self {
            domain_id: (*segments.get(1)?).to_string(),
            child_id: None,
            related_item_id: None,
        };
        match segments.get(2..).unwrap_or_default() {
            [] => {}
            [kind, child_id] if *kind == TEMPLATE_ARN_SEGMENT || *kind == CASE_ARN_SEGMENT => {
                address.child_id = Some((*child_id).to_string());
            }
            [kind, case_id, item_kind, item_id]
                if *kind == CASE_ARN_SEGMENT && *item_kind == RELATED_ITEM_ARN_SEGMENT =>
            {
                address.child_id = Some((*case_id).to_string());
                address.related_item_id = Some((*item_id).to_string());
            }
            _ => return None,
        }
        Some(address)
    }

    /// `/domains/{domainId}`.
    fn domain_uri(&self) -> String {
        format!("{DOMAINS_URI}/{}", percent_encoded(&self.domain_id))
    }

    /// The collection one child of the domain lives in: `/domains/{domainId}/<segment>`.
    fn collection_uri(&self, segment: &str) -> String {
        format!("{}/{segment}", self.domain_uri())
    }

    /// One child of the domain: `/domains/{domainId}/<segment>/{childId}`, or `None` for an
    /// address that names no child.
    fn child_uri(&self, segment: &str) -> Option<String> {
        let child = self.child_id.as_deref()?;
        Some(format!(
            "{}/{}",
            self.collection_uri(segment),
            percent_encoded(child)
        ))
    }
}

/// The failure a call this family makes is reported as when the resource's physical id is no
/// ARN of that service: neither the domain nor the resource beneath it could be addressed, so
/// nothing is asked of that service rather than a call being made against a guessed
/// identifier.
fn unaddressable(resource_type: &str, physical_resource_id: &str) -> Refusal {
    Refusal {
        code: UNIDENTIFIED_FAILURE.to_string(),
        message: format!(
            "{resource_type} {physical_resource_id} is no Amazon Connect Cases resource ARN"
        ),
    }
}

/// The failure a create that answered 2xx WITHOUT the ARN it models the identity in is
/// reported as: that ARN is the resource's physical id and what every later call on the
/// resource is addressed by, and it is not this module's to invent, so the resource fails
/// rather than being recorded with a value nothing minted.
fn answered_no_identity(operation: &str, member: &str) -> Refusal {
    Refusal {
        code: UNIDENTIFIED_FAILURE.to_string(),
        message: format!("{operation} answered no {member}"),
    }
}

impl Resource {
    /// The properties a declaration of this type may state ([`refuse_unmapped_properties`]).
    fn mapped_properties(self) -> &'static [&'static str] {
        match self {
            Self::Domain => DOMAIN_MAPPED_PROPERTIES,
            Self::Template => TEMPLATE_MAPPED_PROPERTIES,
            Self::Case => CASE_MAPPED_PROPERTIES,
            Self::RelatedItem => RELATED_ITEM_MAPPED_PROPERTIES,
        }
    }

    /// The properties that are `@httpLabel`s of this type's URIs rather than members of its
    /// request body, so the re-cased declaration leaves them out.
    fn addressed_properties(self) -> &'static [&'static str] {
        match self {
            Self::Domain => &[],
            Self::Template | Self::Case => &[DOMAIN_ID_PROPERTY],
            Self::RelatedItem => &[DOMAIN_ID_PROPERTY, CASE_ID_PROPERTY],
        }
    }

    /// The attributes this type publishes, each with the member of that service's own answer
    /// it is read off.
    fn attributes(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Domain => DOMAIN_ATTRIBUTES,
            Self::Template => TEMPLATE_ATTRIBUTES,
            Self::Case => CASE_ATTRIBUTES,
            Self::RelatedItem => RELATED_ITEM_ATTRIBUTES,
        }
    }

    /// The scalar properties this type's own read reports, for drift detection.
    fn reported_properties(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Domain => DOMAIN_REPORTED_PROPERTIES,
            Self::Template => TEMPLATE_REPORTED_PROPERTIES,
            Self::Case => CASE_REPORTED_PROPERTIES,
            Self::RelatedItem => RELATED_ITEM_REPORTED_PROPERTIES,
        }
    }

    /// The `AWS::<Namespace>::<Resource>` type this resource is declared as.
    fn resource_type(self) -> &'static str {
        match self {
            Self::Domain => CASES_DOMAIN,
            Self::Template => CASES_TEMPLATE,
            Self::Case => CASES_CASE,
            Self::RelatedItem => CASES_RELATED_ITEM,
        }
    }

    /// That service's own create of this resource, and the ARN member its answer carries the
    /// identity in.
    fn create(self) -> (&'static str, &'static str) {
        match self {
            Self::Domain => (CREATE_DOMAIN, "domainArn"),
            Self::Template => (CREATE_TEMPLATE, "templateArn"),
            Self::Case => (CREATE_CASE, "caseArn"),
            Self::RelatedItem => (CREATE_RELATED_ITEM, "relatedItemArn"),
        }
    }
}

/// Create the resource one of these declarations asks for, in Amazon Connect Cases — so a
/// client that deployed the stack reads it back through that service's own
/// `GetDomain`/`ListDomains`, `GetTemplate`, `GetCase` and related-item search for the ARN the
/// stack published, and can drive the estate (a case created from the template, an item
/// associated with the case) rather than holding an identity nothing created.
///
/// The declaration IS the request: the properties re-cased into the members that model spells
/// them with, less the identifiers the URI already carries. Everything the declaration states
/// is resolved in the service that OWNS it, exactly as it is for a client's own call — a domain
/// name the account already holds, a template the domain does not hold, a field value of the
/// wrong type and a case the related item names that does not exist are all that service's
/// refusals, which fail the resource and roll the stack back rather than publishing an ARN for
/// a resource nothing holds.
///
/// What comes back is the ARN that service minted, which no naming rule could compute: it is
/// this resource's physical id — what `Ref` returns — and it is published beside the identifier
/// it is built around through the attributes the type declares.
pub(super) async fn create_cases_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, resource_kind.mapped_properties())?;
    let mut request = carried_body(resource_kind, &resource.properties)?;
    // A CASE is the one type of this family whose create takes a tag set: the declaration's own
    // `Tags` beside the ones CloudFormation gives the resource, as the MAP that member is
    // ([`tags_of`] reads a declaration's tag set in either spelling a template writes one in).
    if resource_kind == Resource::Case {
        let tags = tags_as_map(&tags_of(&resource.properties, propagated));
        if let Some(members) = request.as_object_mut() {
            if !tags.is_empty() {
                members.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
            }
        }
    }
    let (operation, arn_member) = resource_kind.create();
    let uri = create_uri(resource_kind, resource)?;
    let answered = call_cases(ctx, region, operation, "POST", &uri, Some(&request)).await?;
    let Some(arn) = reported_text(&answered, arn_member) else {
        return Err(answered_no_identity(operation, arn_member));
    };
    Ok(Created {
        physical_resource_id: Some(arn.clone()),
        attributes: published_attributes(resource_kind, &answered, &arn),
    })
}

/// Apply a changed declaration to the template or the case a stack created, through that
/// service's own `UpdateTemplate` or `UpdateCase` — the two calls that change a resource of
/// this family that exists.
///
/// A DOMAIN and a RELATED ITEM have no arm here: that service publishes no call that
/// reconfigures either, so a changed declaration of one replaces the resource before this is
/// reached ([`super::super::template::replacement_properties`]).
///
/// What the resource publishes is CARRIED FORWARD unchanged, which is what an update of one of
/// these resources leaves it publishing: the identity is the ARN that service minted and the
/// identifier it is built around, neither update answers either, and neither can change under
/// an update — `GetCase` reports no identifier of the case at all. So the values the create
/// reported stand, and only the configuration behind them has moved.
pub(super) async fn update_cases_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let (operation, segment, updatable) = match resource_kind {
        Resource::Template => (UPDATE_TEMPLATE, TEMPLATES_SEGMENT, TEMPLATE_UPDATABLE_PROPERTIES),
        Resource::Case => (UPDATE_CASE, CASES_SEGMENT, CASE_UPDATABLE_PROPERTIES),
        Resource::Domain | Resource::RelatedItem => return Ok(None),
    };
    let address = addressed(resource_kind, &resource.physical_resource_id)?;
    let Some(uri) = address.child_uri(segment) else {
        return Err(unaddressable(
            resource_kind.resource_type(),
            &resource.physical_resource_id,
        ));
    };
    let request = carried_members(declared, updatable)?;
    call_cases(ctx, region, operation, "PUT", &uri, Some(&request)).await?;
    let mut attributes = BTreeMap::new();
    attributes.extend(template::arn_attributes(
        resource_kind.resource_type(),
        &resource.physical_resource_id,
    ));
    for (attribute, _) in resource_kind.attributes() {
        if let Some(value) = resource.attributes.get(*attribute) {
            attributes.insert((*attribute).to_string(), value.clone());
        }
    }
    Ok(Some(Created::attributes(attributes)))
}

/// Delete the resource a stack created, addressed by the identifiers the ARN it was created
/// under carries. One that service no longer holds (its modelled 404, judged on the CODE and
/// never on a message that carries the request's own identifiers) is already in the state the
/// delete asks for.
pub(super) async fn delete_cases_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let address = addressed(resource_kind, physical_resource_id)?;
    let (operation, uri) = match resource_kind {
        Resource::Domain => (DELETE_DOMAIN, Some(address.domain_uri())),
        Resource::Template => (DELETE_TEMPLATE, address.child_uri(TEMPLATES_SEGMENT)),
        Resource::Case => (DELETE_CASE, address.child_uri(CASES_SEGMENT)),
        Resource::RelatedItem => (DELETE_RELATED_ITEM, related_item_uri(&address)),
    };
    let Some(uri) = uri else {
        return Err(unaddressable(
            resource_kind.resource_type(),
            physical_resource_id,
        ));
    };
    match call_cases(ctx, region, operation, "DELETE", &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == CASES_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as Amazon Connect Cases reports it, for drift detection: that
/// service's own read of the identity the stack published, under the properties the type
/// declares those members as. A resource it no longer holds was deleted, which is what `None`
/// reports.
pub(super) async fn describe_cases_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    Ok(read_cases_resource(ctx, region, resource_kind, resource)
        .await?
        .map(|record| reported_as_properties(&record, resource_kind.reported_properties())))
}

/// The record that service holds for one resource of this family, or `None` where it holds
/// none (its modelled 404, judged on the CODE and never on a message).
///
/// A domain, a template and a case each have a read of their own. A RELATED ITEM has none that
/// takes its identifier: that service reads a domain's items through `SearchAllRelatedItems`,
/// so the item is looked for among them ([`searched_related_item`]).
async fn read_cases_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let address = addressed(resource_kind, &resource.physical_resource_id)?;
    if resource_kind == Resource::RelatedItem {
        return searched_related_item(ctx, region, &address).await;
    }
    let (operation, uri, body) = match resource_kind {
        Resource::Domain => (
            GET_DOMAIN,
            Some(address.domain_uri()),
            Value::Object(Map::new()),
        ),
        Resource::Template => (
            GET_TEMPLATE,
            address.child_uri(TEMPLATES_SEGMENT),
            Value::Object(Map::new()),
        ),
        // `GetCase` reports the values of the fields it is ASKED for, its `fields` member
        // being required, so the read names the fields the declaration states values for.
        _ => (
            GET_CASE,
            address.child_uri(CASES_SEGMENT),
            declared_field_identifiers(&resource.properties),
        ),
    };
    let Some(uri) = uri else {
        return Err(unaddressable(
            resource_kind.resource_type(),
            &resource.physical_resource_id,
        ));
    };
    match call_cases(ctx, region, operation, "POST", &uri, Some(&body)).await {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == CASES_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The related item `address` names, as Amazon Connect Cases reports it among the items of its
/// domain, or `None` where no item it reports is that one — which is an item that was deleted.
///
/// That service publishes no read of ONE item: `SearchAllRelatedItems` answers a PAGE of the
/// domain's items, so the pages are followed until the item is found, the cursor runs out or
/// [`MAX_RELATED_ITEM_PAGES`] pages have been read. A domain that service no longer holds
/// reports no item either.
async fn searched_related_item(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    address: &Address,
) -> Result<Option<Value>, Refusal> {
    let Some(wanted) = address.related_item_id.as_deref() else {
        return Ok(None);
    };
    let uri = address.collection_uri(RELATED_ITEMS_SEARCH_SEGMENT);
    let mut token: Option<String> = None;
    for _ in 0..MAX_RELATED_ITEM_PAGES {
        let mut request = Map::new();
        if let Some(cursor) = token.take() {
            request.insert(NEXT_TOKEN_MEMBER.to_string(), Value::String(cursor));
        }
        let answered = match call_cases(
            ctx,
            region,
            SEARCH_ALL_RELATED_ITEMS,
            "POST",
            &uri,
            Some(&Value::Object(request)),
        )
        .await
        {
            Ok(answered) => answered,
            Err(refusal) if refusal.code == CASES_NOT_FOUND => return Ok(None),
            Err(refusal) => return Err(refusal),
        };
        let found = answered
            .get(RELATED_ITEMS_MEMBER)
            .and_then(Value::as_array)
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| {
                        reported_text(item, RELATED_ITEM_ID_MEMBER).as_deref() == Some(wanted)
                    })
                    .cloned()
            });
        if found.is_some() {
            return Ok(found);
        }
        token = reported_text(&answered, NEXT_TOKEN_MEMBER);
        if token.is_none() {
            return Ok(None);
        }
    }
    Ok(None)
}

/// The identifiers one resource's physical id carries, or the refusal that says it carries
/// none.
fn addressed(resource_kind: Resource, physical_resource_id: &str) -> Result<Address, Refusal> {
    Address::of(physical_resource_id).ok_or_else(|| {
        unaddressable(resource_kind.resource_type(), physical_resource_id)
    })
}

/// The URI one resource of this family is CREATED at: the collection it is created in, which
/// for everything but a domain is addressed under the domain its declaration names.
///
/// The domain, and the case a related item hangs off, come from the DECLARATION rather than
/// from this resource's own ARN: the resource does not exist yet, so there is no ARN of its own
/// to read them off. A declaration naming neither reaches that service with the URI it states,
/// whose own validation is what refuses it.
fn create_uri(resource_kind: Resource, resource: &StoredResource) -> Result<String, Refusal> {
    let domain_id = declared_identifier(&resource.properties, DOMAIN_ID_PROPERTY);
    match resource_kind {
        Resource::Domain => Ok(DOMAINS_URI.to_string()),
        Resource::Template => Ok(format!(
            "{DOMAINS_URI}/{}/{TEMPLATES_SEGMENT}",
            percent_encoded(&domain_id)
        )),
        Resource::Case => Ok(format!(
            "{DOMAINS_URI}/{}/{CASES_SEGMENT}",
            percent_encoded(&domain_id)
        )),
        // `CreateRelatedItem`'s own binding ends in a slash
        // (`/domains/{domainId}/cases/{caseId}/related-items/`), so the create addresses the
        // collection exactly as that model spells it.
        Resource::RelatedItem => Ok(format!(
            "{DOMAINS_URI}/{}/{CASES_SEGMENT}/{}/{RELATED_ITEMS_SEGMENT}/",
            percent_encoded(&domain_id),
            percent_encoded(&declared_identifier(&resource.properties, CASE_ID_PROPERTY))
        )),
    }
}

/// The URI one related item is addressed at:
/// `/domains/{domainId}/cases/{caseId}/related-items/{relatedItemId}`, or `None` for an
/// address that names no item.
fn related_item_uri(address: &Address) -> Option<String> {
    let case_uri = address.child_uri(CASES_SEGMENT)?;
    let item_id = address.related_item_id.as_deref()?;
    Some(format!(
        "{case_uri}/{RELATED_ITEMS_SEGMENT}/{}",
        percent_encoded(item_id)
    ))
}

/// The request BODY one create carries: the declared properties less the identifiers the URI
/// already carries and less the tag set the arm sends as the MAP that member takes, re-cased
/// into the members that model spells them with.
fn carried_body(resource_kind: Resource, properties: &Value) -> Result<Value, Refusal> {
    let addressed = resource_kind.addressed_properties();
    let carried: Vec<&str> = resource_kind
        .mapped_properties()
        .iter()
        .copied()
        .filter(|property| !addressed.contains(property) && *property != TAGS_PROPERTY)
        .collect();
    carried_members(properties, &carried)
}

/// The declared properties `carried` names as the request members this model spells them with:
/// every identifier among them read as the identifier that service's calls take
/// ([`declared_identifier`]), and every member name lower-camel-cased — bar the map keys the
/// CALLER chose ([`DATA_KEYED_MEMBERS`]).
fn carried_members(properties: &Value, carried: &[&str]) -> Result<Value, Refusal> {
    let mut subset = declared_subset(properties, carried);
    if let Some(members) = subset.as_object_mut() {
        for property in IDENTIFIER_PROPERTIES {
            if members.contains_key(*property) {
                members.insert(
                    (*property).to_string(),
                    Value::String(declared_identifier(properties, property)),
                );
            }
        }
    }
    lower_camel_members_except_data_keys(&subset, 0, DATA_KEYED_MEMBERS)
}

/// The declared properties `carried` names, as a document of their own: a property the
/// declaration does not state is left out rather than sent empty, so the owning service
/// receives exactly what the template asked for.
fn declared_subset(properties: &Value, carried: &[&str]) -> Value {
    let mut subset = Map::new();
    if let Some(declared) = properties.as_object() {
        for property in carried {
            if let Some(value) = declared.get(*property) {
                subset.insert((*property).to_string(), value.clone());
            }
        }
    }
    Value::Object(subset)
}

/// One declared property as TEXT, or the empty string for one the declaration does not state
/// as text — which reaches that service as the URI it spells, for its own validation to judge.
fn declared_text(properties: &Value, property: &str) -> String {
    properties
        .get(property)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One declared IDENTIFIER of this family, as the value that service's own calls take.
///
/// A declaration names a sibling resource of this family through its `Ref`, which every one of
/// these types returns the resource's ARN as — while the operations take the identifier that
/// ARN is built around. Both are the one identity, so a value stated as one of this family's
/// ARNs is read as the identifier it NAMES, the last segment of its resource path
/// ([`Address::of`]); anything else is taken exactly as written, for that service's own
/// validation to judge.
fn declared_identifier(properties: &Value, property: &str) -> String {
    let declared = declared_text(properties, property);
    match Address::of(&declared) {
        Some(address) => address
            .related_item_id
            .or(address.child_id)
            .unwrap_or(address.domain_id),
        None => declared,
    }
}

/// The `fields` member `GetCase` is asked for: one `{id}` per field the declaration states a
/// value for, in the order it states them.
fn declared_field_identifiers(properties: &Value) -> Value {
    let identifiers: Vec<Value> = properties
        .get(FIELDS_PROPERTY)
        .and_then(Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .filter_map(|field| field.get(FIELD_ID_PROPERTY).cloned())
                .map(|id| {
                    Value::Object([(FIELD_ID_MEMBER.to_string(), id)].into_iter().collect())
                })
                .collect()
        })
        .unwrap_or_default();
    Value::Object(
        [(FIELDS_MEMBER.to_string(), Value::Array(identifiers))]
            .into_iter()
            .collect(),
    )
}

/// What one create publishes for the resource: the ARN that service minted, under every
/// spelling the uniform convention answers a resource's ARN under
/// ([`template::arn_attributes`]) beside the one this type publishes, and each of the type's
/// other attributes read off the create's own answer — so none of them is left holding the
/// stand-in the naming rules computed.
fn published_attributes(
    resource_kind: Resource,
    answered: &Value,
    arn: &str,
) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    attributes.extend(template::arn_attributes(
        resource_kind.resource_type(),
        arn,
    ));
    for (attribute, member) in resource_kind.attributes() {
        if let Some(value) = reported_text(answered, member) {
            attributes.insert((*attribute).to_string(), value);
        }
    }
    attributes
}

/// Call one Amazon Connect Cases operation in process, on the `restJson1` wire that service
/// publishes, naming the operation so a refusal is reported the way its own SDK raises it.
async fn call_cases(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(ctx, CASES_SIGNING_NAME, region, operation, method, uri, body).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type this family registers is a type a template may DECLARE: a registered type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms that provision it.
    #[test]
    fn every_registered_type_is_recognized() {
        for resource_type in EVERY_CASES_TYPE {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry \
                 it, it does not"
            );
        }
    }

    /// And it is a type something PROVISIONS: a recognised type with no provisioner would
    /// deploy as declared-only, and a client that deployed it would read nothing back from the
    /// control plane that is supposed to own it.
    #[test]
    fn every_registered_type_has_a_provisioner() {
        for resource_type in EVERY_CASES_TYPE {
            assert!(
                resource_of(resource_type).is_some()
                    && crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
        }
    }

    /// Every property an arm carries onto a call, and every property it reports back, is one
    /// the type publishes — so the request a declaration builds and the configuration drift
    /// compares cannot drift from the mapped list.
    #[test]
    fn mapped_members_are_published_properties() {
        for resource_type in EVERY_CASES_TYPE {
            let resource_kind =
                resource_of(resource_type).expect("every registered type has a kind");
            let mapped = resource_kind.mapped_properties();
            let reported = resource_kind.reported_properties().iter().map(|(p, _)| *p);
            for property in resource_kind.addressed_properties().iter().copied().chain(reported) {
                assert!(
                    mapped.contains(&property),
                    "case {resource_type:?}: expected {property:?} to be a property the type \
                     publishes, the mapped list is {mapped:?}"
                );
            }
        }
    }

    /// The two halves of each type's attribute catalogue cannot drift apart: the names the
    /// stand-in table reads are exactly the attributes a create reports off that service's
    /// answer, in the one order both are stated in.
    #[test]
    fn the_published_names_are_the_catalogued_attributes() {
        for resource_type in EVERY_CASES_TYPE {
            let resource_kind =
                resource_of(resource_type).expect("every registered type has a kind");
            let catalogued: Vec<&str> = resource_kind
                .attributes()
                .iter()
                .map(|(attribute, _)| *attribute)
                .collect();
            let published = attribute_names(resource_type).unwrap_or_default();
            assert_eq!(
                catalogued, published,
                "case {resource_type:?}: expected the published names to be the catalogued \
                 attributes, got {catalogued:?} against {published:?}"
            );
        }
    }

    /// Every ARN that service builds is read back as the identifiers it carries, so one
    /// reading addresses a domain, a template, a case and a related item alike.
    #[test]
    fn an_arn_is_read_as_the_identifiers_it_carries() {
        let base = "arn:aws:cases:us-east-1:000000000000";
        let cases: Vec<(String, &str, Option<&str>, Option<&str>)> = vec![
            (format!("{base}:domain/d-1"), "d-1", None, None),
            (
                format!("{base}:domain/d-1/template/t-1"),
                "d-1",
                Some("t-1"),
                None,
            ),
            (
                format!("{base}:domain/d-1/case/c-1"),
                "d-1",
                Some("c-1"),
                None,
            ),
            (
                format!("{base}:domain/d-1/case/c-1/related-item/r-1"),
                "d-1",
                Some("c-1"),
                Some("r-1"),
            ),
        ];
        for (arn, domain_id, child_id, related_item_id) in &cases {
            let address = Address::of(arn)
                .unwrap_or_else(|| panic!("case {arn:?}: expected an address, got none"));
            assert_eq!(
                (
                    address.domain_id.as_str(),
                    address.child_id.as_deref(),
                    address.related_item_id.as_deref()
                ),
                (*domain_id, *child_id, *related_item_id),
                "case {arn:?}: expected the identifiers the ARN carries, got {address:?}"
            );
        }
        for unaddressable in [
            "not-an-arn",
            "arn:aws:cases:us-east-1:000000000000:field/f-1",
            "arn:aws:cases:us-east-1:000000000000:domain/d-1/layout/l-1",
        ] {
            assert!(
                Address::of(unaddressable).is_none(),
                "case {unaddressable:?}: expected no address, got one"
            );
        }
    }

    /// An identifier property is read as the identifier that service's own calls take, whether
    /// the declaration stated that identifier or the ARN the named resource's `Ref` returns.
    #[test]
    fn an_identifier_property_is_read_as_the_identifier_the_calls_take() {
        let base = "arn:aws:cases:us-east-1:000000000000";
        let cases: Vec<(&str, String, &str)> = vec![
            // The identifier stated as such, which is what a stack parameter or a `Fn::GetAtt`
            // of the published id carries.
            (DOMAIN_ID_PROPERTY, "d-1".to_string(), "d-1"),
            (TEMPLATE_ID_PROPERTY, "t-1".to_string(), "t-1"),
            (CASE_ID_PROPERTY, "c-1".to_string(), "c-1"),
            // The ARN the resource's own `Ref` returns, which names the same resource.
            (
                DOMAIN_ID_PROPERTY,
                format!("{base}:domain/d-1"),
                "d-1",
            ),
            (
                TEMPLATE_ID_PROPERTY,
                format!("{base}:domain/d-1/template/t-1"),
                "t-1",
            ),
            (
                CASE_ID_PROPERTY,
                format!("{base}:domain/d-1/case/c-1"),
                "c-1",
            ),
            // Anything else is taken exactly as written, for that service to judge.
            (
                DOMAIN_ID_PROPERTY,
                "arn:aws:cases:us-east-1:000000000000:field/f-1".to_string(),
                "arn:aws:cases:us-east-1:000000000000:field/f-1",
            ),
        ];
        for (property, declared, expected) in &cases {
            let properties = Value::Object(
                [((*property).to_string(), Value::String(declared.clone()))]
                    .into_iter()
                    .collect(),
            );
            let read = declared_identifier(&properties, property);
            assert_eq!(
                read, *expected,
                "case ({property:?}, {declared:?}): expected {expected:?}, got {read:?}"
            );
        }
    }
}
