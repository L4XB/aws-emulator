// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of Amazon DataZone's own control plane: the governance
//! DOMAIN an `AWS::DataZone::Domain` declares and the three resources a domain holds — the
//! PROJECT, the ENVIRONMENT PROFILE an environment is created from and the PROJECT PROFILE a
//! project is created from. One file of [`super`]'s per-type arms and of its catalogue,
//! dispatched to by its `Provisioner::DataZoneResource` variant, which carries which of the
//! four the declaration is ([`Resource`]).
//!
//! Every one of them is created by that service's own `Create…` and removed by its own
//! `Delete…`, over the in-process transport a `restJson1` service is reached on
//! ([`call_rest_json_named`], each on the URI that operation's own `@http` binding declares,
//! signed for that model's `sigv4Name` `datazone`) — so a resource a stack creates is the
//! same resource a client's own call would have created, and that service's own `Get…` and
//! `List…` report it.
//!
//! Two kinds of identity live here, and neither is a name CloudFormation decides:
//!
//! * a DOMAIN is identified by the `DomainId` that control plane MINTED for it
//!   (`^dzd[-_][a-zA-Z0-9_-]{1,36}$`, which `CreateDomain` answers), the handle every later
//!   call on the domain takes, which is why
//!   [`super::super::template::identity_is_service_assigned`] names all four of these types:
//!   the identifier this emulator's naming rules computed for one is only a stand-in until
//!   the create has answered;
//! * each of the three resources a domain HOLDS is addressed by that domain beside the
//!   identifier that service minted for the resource itself (a `ProjectId`, an
//!   `EnvironmentProfileId`, a `ProjectProfileId`), so the resource's physical id is the two
//!   joined ([`template::composite_identity_pair`]) and the type's `Ref` returns that pair,
//!   while its `Id` attribute is the bare minted identifier.
//!
//! A property of one of these types is the member of the same name with its initial
//! lower-cased, at every level of the document: `restJson1` carries a member under its own
//! name unless the model renames it, and none of these operations renames one, so a
//! structured property travels as itself re-cased ([`camel_cased`]). The properties spelled
//! unlike their members are the ones that ADDRESS a parent — a child's `DomainIdentifier` is
//! the `{domainIdentifier}` label of its own URI rather than a body member, and an
//! environment profile's `ProjectIdentifier` and `EnvironmentBlueprintIdentifier` are the
//! members of those names its create declares.
//!
//! What a resource REPORTS is that service's — the identifier it minted, the ARN it built and
//! the instants it recorded — so each published value is read off its own answer rather than
//! computed here.

use super::*;

/// Which of the four Amazon DataZone resources a declaration is, carried by the one
/// `Provisioner` variant these arms are reached through so the four share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::DataZone::Domain`.
    Domain,
    /// `AWS::DataZone::Project`.
    Project,
    /// `AWS::DataZone::EnvironmentProfile`.
    EnvironmentProfile,
    /// `AWS::DataZone::ProjectProfile`.
    ProjectProfile,
}

/// The resource-type names of the four, which the registry of recognised types, the
/// return-value catalogue and the primary-identifier table each key an entry by.
pub const DATAZONE_DOMAIN: &str = "AWS::DataZone::Domain";
pub const DATAZONE_PROJECT: &str = "AWS::DataZone::Project";
pub const DATAZONE_ENVIRONMENT_PROFILE: &str = "AWS::DataZone::EnvironmentProfile";
pub const DATAZONE_PROJECT_PROFILE: &str = "AWS::DataZone::ProjectProfile";

/// That service's signing name and ARN namespace, from its model (`sigv4Name: datazone`,
/// `awsService.arnNamespace: datazone`).
///
/// Visible to the rest of this service's state because the SDK name and diagnostic shape that
/// service's exceptions are reported under are keyed by the signing name
/// ([`crate::state::provisioning::SDK_SERVICE_NAMES`]).
pub const DATAZONE_SIGNING_NAME: &str = "datazone";
pub const DATAZONE_ARN_NAMESPACE: &str = "datazone";

/// The resource path a domain's ARN carries before the identifier that service minted
/// (`domain/<domainId>`), which is the form its own minting builds.
pub const DATAZONE_DOMAIN_PATH: &str = "domain";

/// The property every resource a domain holds states its DOMAIN in, which is the
/// `{domainIdentifier}` label of its own URI.
pub const DATAZONE_DOMAIN_IDENTIFIER_PROPERTY: &str = "DomainIdentifier";

/// The attributes each of the four types publishes, in the sorted order a resource's own
/// attribute map holds them in — each read off that service's own report of the resource.
///
/// A DOMAIN publishes the ARN that control plane built around the identifier it minted and
/// that identifier itself, which is also what the type's `Ref` returns. Each resource a
/// domain holds publishes the identifier that service minted for it, the domain it was
/// created in and the instants that service recorded, the other half of its `Ref` being the
/// domain its own declaration states.
pub const DATAZONE_DOMAIN_ATTRIBUTES: &[&str] =
    &[DATAZONE_ARN_ATTRIBUTE, DATAZONE_ID_ATTRIBUTE];
pub const DATAZONE_PROJECT_ATTRIBUTES: &[&str] = &[
    DATAZONE_CREATED_AT_ATTRIBUTE,
    DATAZONE_DOMAIN_ID_ATTRIBUTE,
    DATAZONE_ID_ATTRIBUTE,
];
pub const DATAZONE_ENVIRONMENT_PROFILE_ATTRIBUTES: &[&str] = &[
    DATAZONE_CREATED_AT_ATTRIBUTE,
    DATAZONE_DOMAIN_ID_ATTRIBUTE,
    DATAZONE_ENVIRONMENT_BLUEPRINT_ID_ATTRIBUTE,
    DATAZONE_ID_ATTRIBUTE,
    DATAZONE_PROJECT_ID_ATTRIBUTE,
];
pub const DATAZONE_PROJECT_PROFILE_ATTRIBUTES: &[&str] = &[
    DATAZONE_CREATED_AT_ATTRIBUTE,
    DATAZONE_DOMAIN_ID_ATTRIBUTE,
    DATAZONE_ID_ATTRIBUTE,
];

/// Those attributes by name, so the arms that compute a stand-in and the arms that re-point
/// them at what the create really answered cannot spell them differently.
pub const DATAZONE_ARN_ATTRIBUTE: &str = "Arn";
pub const DATAZONE_ID_ATTRIBUTE: &str = "Id";
pub const DATAZONE_DOMAIN_ID_ATTRIBUTE: &str = "DomainId";
pub const DATAZONE_CREATED_AT_ATTRIBUTE: &str = "CreatedAt";
pub const DATAZONE_PROJECT_ID_ATTRIBUTE: &str = "ProjectId";
pub const DATAZONE_ENVIRONMENT_BLUEPRINT_ID_ATTRIBUTE: &str = "EnvironmentBlueprintId";

/// Which of those attributes carries an INSTANT: the one that service records a resource at.
///
/// CloudFormation reports a resource's instants to millisecond precision, while the service
/// that owns the resource writes its own answer in the `date-time` form its model declares —
/// so an attribute read off that answer is re-rendered the way CloudFormation publishes one
/// ([`published_instant`]) rather than copied digit for digit, and a client comparing the
/// stack's output against that service's own read compares two spellings of one instant.
const DATAZONE_INSTANT_ATTRIBUTES: &[&str] = &[DATAZONE_CREATED_AT_ATTRIBUTE];

/// The parts of the COMPOSITE primary identifier each resource a domain holds carries, in the
/// order its `Ref` joins them: the domain its declaration states, then the identifier that
/// service minted for the resource itself.
///
/// The minted half is no property of any declaration, so
/// [`super::super::template::composite_identity`] answers `None` for one and the identity is
/// built from what the create answered instead.
pub const DATAZONE_DOMAIN_CHILD_IDENTITY: &[&str] =
    &[DATAZONE_DOMAIN_IDENTIFIER_PROPERTY, DATAZONE_ID_ATTRIBUTE];

/// The operations these arms call, as that service's own model names them.
const CREATE_DOMAIN: &str = "CreateDomain";
const GET_DOMAIN: &str = "GetDomain";
const UPDATE_DOMAIN: &str = "UpdateDomain";
const DELETE_DOMAIN: &str = "DeleteDomain";
const CREATE_PROJECT: &str = "CreateProject";
const GET_PROJECT: &str = "GetProject";
const UPDATE_PROJECT: &str = "UpdateProject";
const DELETE_PROJECT: &str = "DeleteProject";
const CREATE_ENVIRONMENT_PROFILE: &str = "CreateEnvironmentProfile";
const GET_ENVIRONMENT_PROFILE: &str = "GetEnvironmentProfile";
const DELETE_ENVIRONMENT_PROFILE: &str = "DeleteEnvironmentProfile";
const CREATE_PROJECT_PROFILE: &str = "CreateProjectProfile";
const GET_PROJECT_PROFILE: &str = "GetProjectProfile";
const DELETE_PROJECT_PROFILE: &str = "DeleteProjectProfile";
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The collections those operations are bound to, as their own `@http` bindings declare them:
/// the domains of the account, the tags of one resource, and the collection inside a domain
/// each resource a domain holds lives in.
const DOMAINS_URI: &str = "/v2/domains";
const TAGS_URI: &str = "/tags";
const PROJECTS_PATH: &str = "projects";
const ENVIRONMENT_PROFILES_PATH: &str = "environment-profiles";
const PROJECT_PROFILES_PATH: &str = "project-profiles";

/// The error codes that service answers for a resource it does not hold, and for a
/// domain-scoped call whose domain it serves none of.
///
/// Amazon DataZone will not separate "not permitted" from "does not exist" for a domain
/// nobody created: a call naming a domain this account holds none of is DENIED rather than
/// reported as a miss, so a read that answers either of these says the resource the stack
/// published is no longer there.
const DATAZONE_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const DATAZONE_ACCESS_DENIED: &str = "AccessDeniedException";

/// The members that service reports a resource's identity and its clock in.
const ID_MEMBER: &str = "id";
const ARN_MEMBER: &str = "arn";
const DOMAIN_ID_MEMBER: &str = "domainId";
const STATUS_MEMBER: &str = "status";
const CREATED_AT_MEMBER: &str = "createdAt";
const PROJECT_ID_MEMBER: &str = "projectId";
const ENVIRONMENT_BLUEPRINT_ID_MEMBER: &str = "environmentBlueprintId";

/// The `Tags` map `CreateDomain` takes, which is also the member a tag read answers them
/// under and the member `TagResource` writes them with.
const TAGS_MEMBER: &str = "tags";

/// The `@idempotencyToken` `CreateDomain` declares, and how many characters the token these
/// arms send carries.
///
/// It is derived from the resource's own computed physical id, so a create retried for the
/// same declaration of the same stack asks for the same domain rather than a second one.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// The `DomainStatus` a domain that is ready to take the resources a stack declares beside it
/// is in, and the ones it is still coming up in — every other status being one no wait will
/// bring a domain out of (`smithy_query(query="shape",shape="DomainStatus")` on that
/// service's model: CREATING | AVAILABLE | CREATION_FAILED | DELETING | DELETED |
/// DELETION_FAILED).
const DATAZONE_DOMAIN_AVAILABLE: &str = "AVAILABLE";
const DATAZONE_DOMAIN_CREATING: &str = "CREATING";
/// The status a domain whose delete that service has accepted carries: the deletion is done
/// as far as the caller is concerned, so a domain reported in it is gone for the stack.
const DATAZONE_DOMAIN_DELETED: &str = "DELETED";

/// Every property of each type these arms carry onto the owning API, so a declaration stating
/// one outside the set is REFUSED rather than reported as created without it
/// ([`refuse_unmapped_properties`]).
fn mapped_properties(resource_kind: Resource) -> &'static [&'static str] {
    match resource_kind {
        Resource::Domain => &[
            "Description",
            "DomainExecutionRole",
            "DomainVersion",
            "KmsKeyIdentifier",
            "Name",
            "ServiceRole",
            "SingleSignOn",
            "Tags",
        ],
        Resource::Project => &[
            "Description",
            DATAZONE_DOMAIN_IDENTIFIER_PROPERTY,
            "DomainUnitId",
            "GlossaryTerms",
            "Name",
            "ProjectProfileId",
            "UserParameters",
        ],
        Resource::EnvironmentProfile => &[
            "AwsAccountId",
            "AwsAccountRegion",
            "Description",
            DATAZONE_DOMAIN_IDENTIFIER_PROPERTY,
            "EnvironmentBlueprintIdentifier",
            "Name",
            "ProjectIdentifier",
            "UserParameters",
        ],
        Resource::ProjectProfile => &[
            "Description",
            DATAZONE_DOMAIN_IDENTIFIER_PROPERTY,
            "DomainUnitIdentifier",
            "EnvironmentConfigurations",
            "Name",
            "Status",
        ],
    }
}

/// The properties that are members of the type's CREATE request body, each under the member
/// of the same name with its initial lower-cased.
///
/// A child's `DomainIdentifier` is not among them: it is the `{domainIdentifier}` label of
/// the URI the create is bound to rather than a body member. Nor is the tag set, which is
/// merged with the tags CloudFormation propagates and carried as the `Tags` map
/// `CreateDomain` takes ([`tags_of`]).
fn create_members(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Domain => &[
            ("Description", "description"),
            ("DomainExecutionRole", "domainExecutionRole"),
            ("DomainVersion", "domainVersion"),
            ("KmsKeyIdentifier", "kmsKeyIdentifier"),
            ("Name", "name"),
            ("ServiceRole", "serviceRole"),
            ("SingleSignOn", "singleSignOn"),
        ],
        Resource::Project => &[
            ("Description", "description"),
            ("DomainUnitId", "domainUnitId"),
            ("GlossaryTerms", "glossaryTerms"),
            ("Name", "name"),
            ("ProjectProfileId", "projectProfileId"),
            ("UserParameters", "userParameters"),
        ],
        Resource::EnvironmentProfile => &[
            ("AwsAccountId", "awsAccountId"),
            ("AwsAccountRegion", "awsAccountRegion"),
            ("Description", "description"),
            (
                "EnvironmentBlueprintIdentifier",
                "environmentBlueprintIdentifier",
            ),
            ("Name", "name"),
            ("ProjectIdentifier", "projectIdentifier"),
            ("UserParameters", "userParameters"),
        ],
        Resource::ProjectProfile => &[
            ("Description", "description"),
            ("DomainUnitIdentifier", "domainUnitIdentifier"),
            ("EnvironmentConfigurations", "environmentConfigurations"),
            ("Name", "name"),
            ("Status", "status"),
        ],
    }
}

/// The members of those the type's own UPDATE takes, which is what a changed declaration is
/// applied in place through.
///
/// `UpdateDomain` takes the domain's name, description, single sign-on configuration and the
/// two roles; `UpdateProject` takes a project's name, description, glossary terms and domain
/// unit. The two PROFILES have no row here: this emulator's Amazon DataZone serves no update
/// of either yet, so a changed declaration of one is reported as NOT applied rather than as a
/// success that dropped it ([`update_datazone_resource`]).
fn update_members(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Domain => &[
            ("Description", "description"),
            ("DomainExecutionRole", "domainExecutionRole"),
            ("Name", "name"),
            ("ServiceRole", "serviceRole"),
            ("SingleSignOn", "singleSignOn"),
        ],
        Resource::Project => &[
            ("Description", "description"),
            ("DomainUnitId", "domainUnitId"),
            ("GlossaryTerms", "glossaryTerms"),
            ("Name", "name"),
        ],
        Resource::EnvironmentProfile | Resource::ProjectProfile => &[],
    }
}

/// The scalar properties that service's own read reports back under the names the type
/// declares, for drift detection: the ones whose value the record carries as the declaration
/// states it.
fn reported_properties(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Domain => &[
            ("Description", "description"),
            ("DomainExecutionRole", "domainExecutionRole"),
            ("DomainVersion", "domainVersion"),
            ("Name", "name"),
            ("ServiceRole", "serviceRole"),
        ],
        Resource::Project => &[("Description", "description"), ("Name", "name")],
        Resource::EnvironmentProfile => &[
            ("AwsAccountId", "awsAccountId"),
            ("AwsAccountRegion", "awsAccountRegion"),
            ("Description", "description"),
            ("Name", "name"),
        ],
        Resource::ProjectProfile => &[
            ("Description", "description"),
            ("Name", "name"),
            ("Status", "status"),
        ],
    }
}

/// Create the Amazon DataZone resource a declaration of one of the four types asks for, so a
/// client that deployed the stack reads it back through that service's own reads.
///
/// The declaration IS the request ([`create_members`]), re-cased member by member at every
/// level, with a domain's declared tags beside the ones CloudFormation gives the resource
/// ([`tags_of`]) as the `Tags` map that create takes.
///
/// The identity is that service's: the identifier it answered becomes this resource's
/// physical id — joined with the domain its declaration states, for the three resources every
/// call on which binds that domain — and the values the type publishes are read off that same
/// answer rather than computed here.
pub(super) async fn create_datazone_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, mapped_properties(resource_kind))?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_structured(&properties, create_members(resource_kind), &mut request)?;
    if resource_kind == Resource::Domain {
        request.insert(
            CLIENT_TOKEN_MEMBER.to_string(),
            Value::String(crate::state::stable_identifier_digits(
                &resource.physical_resource_id,
                CLIENT_TOKEN_CHARS,
            )),
        );
        let tags = tags_of(&resource.properties, propagated);
        if !tags.is_empty() {
            request.insert(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&tags)));
        }
    }
    let domain = declared_domain(&properties);
    let answered = call_datazone(
        ctx,
        region,
        create_operation(resource_kind),
        "POST",
        &collection_uri(resource_kind, &domain),
        Some(&Value::Object(request)),
    )
    .await?;
    let Some(identity) = reported_text(&answered, ID_MEMBER).filter(|id| !id.is_empty()) else {
        // There would be no handle a client could call that service with, and nothing for
        // the stack to publish, so this is a failed create rather than a created resource.
        return Err(answered_without(resource_kind, ID_MEMBER));
    };
    let physical_resource_id = match resource_kind {
        // A domain is addressed by the identifier that service minted for it alone.
        Resource::Domain => identity.clone(),
        // A resource a domain holds is addressed by that domain BESIDE the identifier that
        // service minted, so the identity the stack publishes is the pair.
        _ => template::composite_identity_pair(&domain, &identity),
    };
    // The instants a resource carries are that service's clock, and a domain's create answers
    // none of them, so every attribute the type publishes is read off that service's own
    // report of the resource it has just made.
    let reported = read_datazone_resource(ctx, region, resource_kind, &physical_resource_id)
        .await?
        .unwrap_or(answered);
    Ok(Created {
        physical_resource_id: Some(physical_resource_id),
        attributes: published_values(&reported, resource_kind),
    })
}

/// Whether Amazon DataZone has finished bringing up the domain a stack created.
///
/// A created domain is `CREATING` until that service has stood the governance plane up, and
/// it takes none of the resources a stack declares beside it in that state, so
/// [`DATAZONE_DOMAIN_AVAILABLE`] is the status the resource's creation is finished in,
/// `CREATING` the one it is still running in, and every other status one no wait will bring a
/// domain out of: one whose create failed, one being torn down out of this stack's reach. A
/// domain that service no longer serves is in the same position, nothing being left to create
/// it.
pub(super) async fn datazone_domain_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(domain) =
        read_datazone_resource(ctx, region, Resource::Domain, physical_resource_id).await?
    else {
        return Ok(Readiness::Failed(format!(
            "Amazon DataZone serves no domain {physical_resource_id}"
        )));
    };
    let status = reported_text(&domain, STATUS_MEMBER).unwrap_or_default();
    if status == DATAZONE_DOMAIN_AVAILABLE {
        return Ok(Readiness::Ready);
    }
    if status == DATAZONE_DOMAIN_CREATING {
        return Ok(Readiness::Pending(status));
    }
    Ok(Readiness::Failed(format!(
        "Amazon DataZone reports domain {physical_resource_id} as {status}"
    )))
}

/// The attributes Amazon DataZone publishes for a domain it now reports up: its own read of
/// the domain, read the one way every arm here reads one.
pub(super) async fn datazone_domain_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(
        read_datazone_resource(ctx, region, Resource::Domain, physical_resource_id)
            .await?
            .map(|domain| published_values(&domain, Resource::Domain))
            .unwrap_or_default(),
    )
}

/// Whether Amazon DataZone has finished removing the domain a stack deleted.
///
/// `DeleteDomain` ACCEPTS the delete and answers the `DomainStatus` the domain now carries,
/// so the deletion is finished once that service reports the domain [`DATAZONE_DOMAIN_DELETED`]
/// or no longer serves it at all; a domain still in any other status is still being taken
/// away.
pub(super) async fn datazone_domain_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    let Some(domain) =
        read_datazone_resource(ctx, region, Resource::Domain, physical_resource_id).await?
    else {
        return Ok(Removal::Gone);
    };
    let status = reported_text(&domain, STATUS_MEMBER).unwrap_or_default();
    if status == DATAZONE_DOMAIN_DELETED {
        return Ok(Removal::Gone);
    }
    Ok(Removal::Pending(status))
}

/// Apply a changed declaration to the resource the stack created, through that type's own
/// `Update…`.
///
/// `UpdateDomain` and `UpdateProject` each reconfigure the resource the stack created by the
/// identity the stack published ([`update_members`]). The two PROFILES answer `Ok(None)`:
/// this emulator's Amazon DataZone serves no `UpdateEnvironmentProfile` or
/// `UpdateProjectProfile` yet — each is a scaffold with a stub issue of its own — so a changed
/// declaration of one is reported as NOT applied rather than as a success that dropped it.
/// A domain's tags travel separately ([`retag_datazone_resource`]).
pub(super) async fn update_datazone_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let members = update_members(resource_kind);
    if members.is_empty() {
        return Ok(None);
    }
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_structured(&properties, members, &mut request)?;
    let answered = call_datazone(
        ctx,
        region,
        update_operation(resource_kind),
        update_method(resource_kind),
        &resource_uri(resource_kind, &resource.physical_resource_id),
        Some(&Value::Object(request)),
    )
    .await?;
    // The resource keeps the identity that service minted, so the attributes the type
    // publishes are re-read from that service rather than assumed unchanged.
    let reported =
        read_datazone_resource(ctx, region, resource_kind, &resource.physical_resource_id)
            .await?
            .unwrap_or(answered);
    Ok(Some(Created::attributes(published_values(
        &reported,
        resource_kind,
    ))))
}

/// Bring the tags of the domain a resource record names to the ones this deployment gives it,
/// through that service's own `TagResource` and `UntagResource`.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the CREATE applied — so a key outside it is one this
/// deployment no longer gives the resource and is removed, and one in it with another value
/// is re-valued. Where the two already agree nothing is called at all, which is what makes
/// this safe to ask on every deployment.
///
/// Those calls address a resource by its ARN rather than by the `DomainId` this resource's
/// physical id is, so the ARN is read off that service's own report of the domain. The three
/// resources a domain HOLDS carry no AWS tags at all, and a domain that service no longer
/// serves has none to reconcile.
pub(super) async fn retag_datazone_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    if resource_kind != Resource::Domain {
        return Ok(());
    }
    let Some(domain) =
        read_datazone_resource(ctx, region, Resource::Domain, &resource.physical_resource_id)
            .await?
    else {
        return Ok(());
    };
    let Some(arn) = reported_text(&domain, ARN_MEMBER) else {
        return Ok(());
    };
    let uri = format!("{TAGS_URI}/{}", percent_encoded(&arn));
    let answered = match call_datazone(ctx, region, LIST_TAGS_FOR_RESOURCE, "GET", &uri, None).await
    {
        Ok(answered) => answered,
        Err(refusal) if is_absent(&refusal) => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    let held = reported_tag_map(&answered, TAGS_MEMBER);
    let desired = tags_of(declared, propagated);
    let (added, removed) = tag_delta(&held, &desired);
    if !added.is_empty() {
        call_datazone(
            ctx,
            region,
            TAG_RESOURCE,
            "POST",
            &uri,
            Some(&Value::Object(
                [(
                    TAGS_MEMBER.to_string(),
                    Value::Object(tags_as_map(&added)),
                )]
                .into_iter()
                .collect(),
            )),
        )
        .await?;
    }
    if !removed.is_empty() {
        // `tagKeys` is an `@httpQuery` LIST, which travels as the parameter repeated once
        // per key rather than as one joined value.
        let keys = removed
            .iter()
            .map(|key| format!("tagKeys={}", percent_encoded(key)))
            .collect::<Vec<String>>()
            .join("&");
        call_datazone(
            ctx,
            region,
            UNTAG_RESOURCE,
            "DELETE",
            &format!("{uri}?{keys}"),
            None,
        )
        .await?;
    }
    Ok(())
}

/// Delete the resource a stack created, addressed by the identity the stack published — the
/// `DomainId` that service minted, or the domain and the minted identifier a held resource's
/// pair carries.
///
/// One that service no longer holds, or whose domain it no longer serves (judged on the CODE
/// and never on a message), is already in the state the delete asks for.
pub(super) async fn delete_datazone_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_datazone(
        ctx,
        region,
        delete_operation(resource_kind),
        "DELETE",
        &resource_uri(resource_kind, physical_resource_id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if is_absent(&refusal) => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as that service reports it, for drift detection: its own read
/// of the resource this physical id names. One it no longer holds was deleted, which is what
/// `None` reports.
pub(super) async fn describe_datazone_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(
        read_datazone_resource(ctx, region, resource_kind, physical_resource_id)
            .await?
            .map(|record| reported_as_properties(&record, reported_properties(resource_kind))),
    )
}

/// Which of the four a resource type is, or `None` for a type that is none of them — which is
/// what leaves every other type to the answer [`super::provisioner_for`] already gave it.
///
/// The ONE reading of those names, so the registry of recognised types, the return-value
/// catalogue, the primary-identifier table and the provisioning arms cannot disagree about
/// which type is which resource.
pub(crate) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        DATAZONE_DOMAIN => Some(Resource::Domain),
        DATAZONE_PROJECT => Some(Resource::Project),
        DATAZONE_ENVIRONMENT_PROFILE => Some(Resource::EnvironmentProfile),
        DATAZONE_PROJECT_PROFILE => Some(Resource::ProjectProfile),
        _ => None,
    }
}

/// The record that service holds under this physical id, or `None` when it holds none.
async fn read_datazone_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    match call_datazone(
        ctx,
        region,
        read_operation(resource_kind),
        "GET",
        &resource_uri(resource_kind, physical_resource_id),
        None,
    )
    .await
    {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if is_absent(&refusal) => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// Whether a refusal says the resource is not there: the miss that service answers for a
/// resource it does not hold, and the denial it answers for a domain it serves none of
/// ([`DATAZONE_ACCESS_DENIED`]).
fn is_absent(refusal: &Refusal) -> bool {
    refusal.code == DATAZONE_RESOURCE_NOT_FOUND || refusal.code == DATAZONE_ACCESS_DENIED
}

/// The domain a declaration states, as the property every resource a domain holds names it
/// in; empty for a domain's own declaration, which names none.
fn declared_domain(properties: &Map<String, Value>) -> String {
    properties
        .get(DATAZONE_DOMAIN_IDENTIFIER_PROPERTY)
        .and_then(scalar_text)
        .unwrap_or_default()
}

/// The URI the COLLECTION a resource of this type is created in is bound to: the account's
/// domains, or the collection inside the domain `domain` the type lives in.
fn collection_uri(resource_kind: Resource, domain: &str) -> String {
    match collection_path(resource_kind) {
        None => DOMAINS_URI.to_string(),
        Some(path) => format!("{DOMAINS_URI}/{}/{path}", percent_encoded(domain)),
    }
}

/// The URI ONE resource is addressed at, given the identity the stack published: a domain by
/// the identifier that service minted, a resource a domain holds by the two halves of the
/// pair.
///
/// Each identifier is escaped as a single path segment ([`percent_encoded`]), so a value
/// outside the member's own pattern is refused by that service's own validation rather than
/// addressing another path.
fn resource_uri(resource_kind: Resource, physical_resource_id: &str) -> String {
    match collection_path(resource_kind) {
        None => format!("{DOMAINS_URI}/{}", percent_encoded(physical_resource_id)),
        Some(path) => {
            let (domain, own) = template::composite_identity_pair_parts(physical_resource_id)
                .unwrap_or((physical_resource_id, ""));
            format!(
                "{DOMAINS_URI}/{}/{path}/{}",
                percent_encoded(domain),
                percent_encoded(own)
            )
        }
    }
}

/// The path segment the collection a resource of this type lives in carries inside its
/// domain, or `None` for a domain, which is not inside one.
fn collection_path(resource_kind: Resource) -> Option<&'static str> {
    match resource_kind {
        Resource::Domain => None,
        Resource::Project => Some(PROJECTS_PATH),
        Resource::EnvironmentProfile => Some(ENVIRONMENT_PROFILES_PATH),
        Resource::ProjectProfile => Some(PROJECT_PROFILES_PATH),
    }
}

/// Copy the members `pairs` names out of `properties` into `request`, each under the member
/// name the pair gives and with every member name INSIDE the value re-cased the same way
/// ([`camel_cased`]).
///
/// A structured property of one of these types is the modelled structure of the same name
/// with each member's initial lower-cased, at every level, so one walk serves them all; a
/// scalar property is carried exactly as it came.
fn copy_structured(
    properties: &Map<String, Value>,
    pairs: &[(&str, &str)],
    request: &mut Map<String, Value>,
) -> Result<(), Refusal> {
    for (property, member) in pairs {
        let Some(value) = properties.get(*property) else {
            continue;
        };
        request.insert((*member).to_string(), camel_cased(value, 0)?);
    }
    Ok(())
}

/// Call one operation of that service on the `restJson1` wire its model declares, naming the
/// operation so a refusal is reported the way that service's own SDK raises it.
async fn call_datazone(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        DATAZONE_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        body,
    )
    .await
}

/// The values the type publishes, read off that service's own record of the resource
/// ([`attribute_members`]) with every instant among them in the form CloudFormation publishes
/// one ([`DATAZONE_INSTANT_ATTRIBUTES`]).
///
/// The ONE reading of a record this family makes, so the create, the update and the readiness
/// read cannot report the same record differently.
fn published_values(record: &Value, resource_kind: Resource) -> BTreeMap<String, String> {
    let mut attributes = reported_attributes(record, attribute_members(resource_kind));
    for attribute in DATAZONE_INSTANT_ATTRIBUTES {
        if let Some(reported) = attributes.get_mut(*attribute) {
            *reported = published_instant(reported);
        }
    }
    attributes
}

/// The attributes the type publishes, each read off that service's own record of the
/// resource.
fn attribute_members(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Domain => &[
            (DATAZONE_ARN_ATTRIBUTE, ARN_MEMBER),
            (DATAZONE_ID_ATTRIBUTE, ID_MEMBER),
        ],
        Resource::Project => &[
            (DATAZONE_CREATED_AT_ATTRIBUTE, CREATED_AT_MEMBER),
            (DATAZONE_DOMAIN_ID_ATTRIBUTE, DOMAIN_ID_MEMBER),
            (DATAZONE_ID_ATTRIBUTE, ID_MEMBER),
        ],
        Resource::EnvironmentProfile => &[
            (DATAZONE_CREATED_AT_ATTRIBUTE, CREATED_AT_MEMBER),
            (DATAZONE_DOMAIN_ID_ATTRIBUTE, DOMAIN_ID_MEMBER),
            (
                DATAZONE_ENVIRONMENT_BLUEPRINT_ID_ATTRIBUTE,
                ENVIRONMENT_BLUEPRINT_ID_MEMBER,
            ),
            (DATAZONE_ID_ATTRIBUTE, ID_MEMBER),
            (DATAZONE_PROJECT_ID_ATTRIBUTE, PROJECT_ID_MEMBER),
        ],
        Resource::ProjectProfile => &[
            (DATAZONE_CREATED_AT_ATTRIBUTE, CREATED_AT_MEMBER),
            (DATAZONE_DOMAIN_ID_ATTRIBUTE, DOMAIN_ID_MEMBER),
            (DATAZONE_ID_ATTRIBUTE, ID_MEMBER),
        ],
    }
}

/// The operation each of the lifecycle calls of a type is bound to.
fn create_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Domain => CREATE_DOMAIN,
        Resource::Project => CREATE_PROJECT,
        Resource::EnvironmentProfile => CREATE_ENVIRONMENT_PROFILE,
        Resource::ProjectProfile => CREATE_PROJECT_PROFILE,
    }
}

fn read_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Domain => GET_DOMAIN,
        Resource::Project => GET_PROJECT,
        Resource::EnvironmentProfile => GET_ENVIRONMENT_PROFILE,
        Resource::ProjectProfile => GET_PROJECT_PROFILE,
    }
}

fn update_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Project => UPDATE_PROJECT,
        _ => UPDATE_DOMAIN,
    }
}

/// The verb each update is bound to: `UpdateDomain` is a `PUT` of the domain, `UpdateProject`
/// a `PATCH` of the project.
fn update_method(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Project => "PATCH",
        _ => "PUT",
    }
}

fn delete_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Domain => DELETE_DOMAIN,
        Resource::Project => DELETE_PROJECT,
        Resource::EnvironmentProfile => DELETE_ENVIRONMENT_PROFILE,
        Resource::ProjectProfile => DELETE_PROJECT_PROFILE,
    }
}

/// The failure for a create that answered without the identifier the stack has to publish:
/// there would be no handle a client could call that service with, so the resource FAILED
/// rather than having been created.
fn answered_without(resource_kind: Resource, member: &str) -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: format!(
            "the Amazon DataZone control plane answered a created {} without a{} {member}",
            noun(resource_kind),
            if member.starts_with(['a', 'e', 'i', 'o', 'u']) {
                "n"
            } else {
                ""
            }
        ),
    }
}

/// What the resource is CALLED in a sentence this module words about it.
fn noun(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Domain => "domain",
        Resource::Project => "project",
        Resource::EnvironmentProfile => "environment profile",
        Resource::ProjectProfile => "project profile",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `AWS::DataZone::*` resource type these arms serve, in one list: a type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms that provision
    /// it, and a recognised type with no provisioner would deploy as declared-only.
    const EVERY_DATAZONE_TYPE: &[&str] = &[
        DATAZONE_DOMAIN,
        DATAZONE_PROJECT,
        DATAZONE_ENVIRONMENT_PROFILE,
        DATAZONE_PROJECT_PROFILE,
    ];

    #[test]
    fn every_registered_type_is_recognized_and_provisioned() {
        for resource_type in EVERY_DATAZONE_TYPE {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry \
                 it, it does not"
            );
            assert!(
                crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
            assert!(
                resource_of(resource_type).is_some(),
                "case {resource_type:?}: expected this family to name it, it does not"
            );
        }
    }

    /// A domain is addressed by the identifier that service minted; each resource a domain
    /// HOLDS is addressed by that domain beside its own identifier, which is the pair its
    /// physical id carries.
    #[test]
    fn each_type_is_addressed_at_the_uri_its_own_binding_declares() {
        let cases: &[(Resource, &str, &str)] = &[
            (Resource::Domain, "dzd_abc", "/v2/domains/dzd_abc"),
            (
                Resource::Project,
                "dzd_abc|p1",
                "/v2/domains/dzd_abc/projects/p1",
            ),
            (
                Resource::EnvironmentProfile,
                "dzd_abc|ep1",
                "/v2/domains/dzd_abc/environment-profiles/ep1",
            ),
            (
                Resource::ProjectProfile,
                "dzd_abc|pp1",
                "/v2/domains/dzd_abc/project-profiles/pp1",
            ),
        ];
        for (resource_kind, physical_resource_id, expected) in cases {
            let addressed = resource_uri(*resource_kind, physical_resource_id);
            assert_eq!(
                &addressed, expected,
                "case {resource_kind:?}: expected {expected:?}, got {addressed:?}"
            );
        }
    }

    /// Every attribute a type publishes is one an arm reads off that service's own record of
    /// the resource, so a published name cannot be one nothing ever fills.
    #[test]
    fn every_published_attribute_is_read_off_the_services_own_record() {
        let cases: &[(&str, Resource, &[&str])] = &[
            (DATAZONE_DOMAIN, Resource::Domain, DATAZONE_DOMAIN_ATTRIBUTES),
            (
                DATAZONE_PROJECT,
                Resource::Project,
                DATAZONE_PROJECT_ATTRIBUTES,
            ),
            (
                DATAZONE_ENVIRONMENT_PROFILE,
                Resource::EnvironmentProfile,
                DATAZONE_ENVIRONMENT_PROFILE_ATTRIBUTES,
            ),
            (
                DATAZONE_PROJECT_PROFILE,
                Resource::ProjectProfile,
                DATAZONE_PROJECT_PROFILE_ATTRIBUTES,
            ),
        ];
        for (resource_type, resource_kind, published) in cases {
            let read: Vec<&str> = attribute_members(*resource_kind)
                .iter()
                .map(|(attribute, _)| *attribute)
                .collect();
            assert_eq!(
                &read.as_slice(),
                published,
                "case {resource_type:?}: expected the published attributes to be the ones an \
                 arm reads, got {read:?}"
            );
        }
    }
}
