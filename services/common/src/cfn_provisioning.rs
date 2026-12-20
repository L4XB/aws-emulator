// SPDX-License-Identifier: CC0-1.0

//! Which Amazon-Web-Services-published CloudFormation RESOURCE types a resource provider
//! stands behind, and which ones none does.
//!
//! A resource type in the CloudFormation registry is provisioned by its resource provider:
//! the handler package whose `create`, `read`, `update` and `delete` handlers CloudFormation
//! calls to make, report and remove a resource of that type. The registry reports which of
//! those a type has as the type version's provisioning behaviour — `FULLY_MUTABLE` for a
//! provider that also updates the resource in place, `NON_PROVISIONABLE` for a type that
//! "doesn't include create, read, and delete handlers, and therefore can't actually be
//! provisioned" — and Cloud Control API, which acts on a resource ONLY through those
//! handlers, has nothing to call for a type in that last class.
//!
//! Two services need the same answer, so it lives here once: CloudFormation REPORTS the
//! class on every registry read of such a type, and Cloud Control API REFUSES an action
//! against a type in it. Held apart, a client could discover a non-provisionable type
//! through the registry and then have Cloud Control API accept a create against it.
//!
//! The class is the coarse reading of one thing the registry publishes per type: the
//! `handlers` block of its resource provider definition schema, which names the events that
//! provider answers one by one. That block is here too ([`DECLARED_HANDLERS`]), for the same
//! reason and for the same two readers: CloudFormation REPORTS it as part of the type's
//! schema, and Cloud Control API gates each of its actions on the one handler that action
//! would call — so a type the registry reports as having no list handler cannot be one whose
//! `ListResources` that API serves.

/// The Amazon-Web-Services-published RESOURCE types no resource provider stands behind.
///
/// Source: the resource types the CloudFormation User Guide documents as CloudFormation's
/// OWN, provisioned inside the stack that declares them rather than by a provider. A wait
/// condition and its handle are the stack's own synchronisation — the handle IS a pre-signed
/// URL the stack's signals are posted to, and the condition is the stack operation waiting
/// for them — and a custom resource's provisioning is the request CloudFormation sends to
/// the `ServiceToken` its declaration names, which is the author's own function or topic.
/// None of the three publishes a handler package, so none has a create, read or delete
/// handler anything outside a stack operation could call, which is the provisioning class
/// `NON_PROVISIONABLE` states.
///
/// A LIST of names, because that is what this knowledge is: the registry holds a record for
/// each of them, and the class a record is reported in has to be the same one an action
/// against it is judged by.
pub const NON_PROVISIONABLE_RESOURCE_TYPES: &[&str] = &[
    "AWS::CloudFormation::CustomResource",
    "AWS::CloudFormation::WaitCondition",
    "AWS::CloudFormation::WaitConditionHandle",
];

/// Whether the resource type `type_name` is one no resource provider stands behind
/// ([`NON_PROVISIONABLE_RESOURCE_TYPES`]) — so the registry reports it as
/// `NON_PROVISIONABLE` and an API that acts through a provider's handlers has none to call.
///
/// Every other type name, published or not, answers `false`: this module knows which types
/// have NO provider, not which ones exist.
pub fn is_non_provisionable(type_name: &str) -> bool {
    NON_PROVISIONABLE_RESOURCE_TYPES.contains(&type_name)
}

/// The names a resource provider definition schema declares its handlers under — the keys of
/// the schema's `handlers` object, one per event a provider answers.
pub mod handler {
    /// The handler that provisions one resource of the type.
    pub const CREATE: &str = "create";
    /// The handler that reports one resource of the type.
    pub const READ: &str = "read";
    /// The handler that changes one resource of the type in place.
    pub const UPDATE: &str = "update";
    /// The handler that removes one resource of the type.
    pub const DELETE: &str = "delete";
    /// The handler that enumerates the resources of the type an account and Region hold.
    pub const LIST: &str = "list";
}

/// The handlers a provider must declare for the type to be provisionable at all: without
/// all three the type "doesn't include create, read, and delete handlers, and therefore
/// can't actually be provisioned".
pub const PROVISIONING_HANDLERS: &[&str] = &[handler::CREATE, handler::READ, handler::DELETE];

/// Every handler a resource provider may declare, in the order a schema lists them.
pub const ALL_HANDLERS: &[&str] = &[
    handler::CREATE,
    handler::READ,
    handler::UPDATE,
    handler::DELETE,
    handler::LIST,
];

/// The handler block of a type whose provider answers for every event — the row most
/// catalogued types carry, written once so the five names are not repeated per row.
const EVERY_HANDLER: &[&str] = ALL_HANDLERS;

/// The handlers the resource provider of each catalogued type declares, keyed by `TypeName`
/// — the keys of that type's published resource provider definition schema's `handlers`
/// object, in the order [`ALL_HANDLERS`] lists them.
///
/// Catalog source: the `handlers` block of each type's resource provider definition schema,
/// as CloudFormation publishes it (`DescribeType`). The block is what states WHICH events
/// that provider answers, and therefore which actions an API acting through it can perform:
/// "the necessary permissions for each event handler are defined in the handlers section of
/// the resource type definition schema".
///
/// The catalogue is deliberately PARTIAL: a type with no row is one whose handler block this
/// emulator does not record, which states nothing — neither that an action is supported nor
/// that it is not — so every reader here falls open for it ([`declares_handler`]). A type
/// whose row is EMPTY is the other extreme and says something definite: its provider
/// declares no handler at all, which is the `NON_PROVISIONABLE` class
/// ([`NON_PROVISIONABLE_RESOURCE_TYPES`] names those, and the test below pins the two
/// statements together).
const DECLARED_HANDLERS: &[(&str, &[&str])] = &[
    // A certificate AWS Private CA issued: created, read and removed. A certificate is
    // re-issued rather than changed in place, and it is enumerated through the certificate
    // authority that issued it rather than on its own, so its provider declares neither an
    // update nor a list handler.
    (
        "AWS::ACMPCA::Certificate",
        &[handler::CREATE, handler::READ, handler::DELETE],
    ),
    // The certificate authority itself, which its provider answers for in full.
    ("AWS::ACMPCA::CertificateAuthority", EVERY_HANDLER),
    // The activation that installs a CA certificate on a certificate authority: created,
    // read, updated and removed, and not listed.
    (
        "AWS::ACMPCA::CertificateAuthorityActivation",
        &[handler::CREATE, handler::READ, handler::UPDATE, handler::DELETE],
    ),
    // A resource-based permission on a certificate authority: granted, read and revoked,
    // never changed in place and not listed.
    (
        "AWS::ACMPCA::Permission",
        &[handler::CREATE, handler::READ, handler::DELETE],
    ),
    // A deployment of a configuration to an AppConfig environment: started, read, listed and
    // stopped. A deployment that has been started is not changed in place.
    (
        "AWS::AppConfig::Deployment",
        &[handler::CREATE, handler::READ, handler::DELETE, handler::LIST],
    ),
    // The three AppConfig resources their provider answers for in full: an application, an
    // environment under it, and a configuration profile of that application.
    ("AWS::AppConfig::Application", EVERY_HANDLER),
    ("AWS::AppConfig::ConfigurationProfile", EVERY_HANDLER),
    ("AWS::AppConfig::Environment", EVERY_HANDLER),
    // An API Gateway REST API, which its provider answers for in full.
    ("AWS::ApiGateway::RestApi", EVERY_HANDLER),    // A hosted configuration version: a new version is created rather than an existing one
    // changed, so the provider declares no update handler.
    (
        "AWS::AppConfig::HostedConfigurationVersion",
        &[handler::CREATE, handler::READ, handler::DELETE, handler::LIST],
    ),
    // An App Runner VPC connector: created, read, listed and removed. A connector's subnets
    // and security groups are settled when it is created, so there is no update handler.
    (
        "AWS::AppRunner::VpcConnector",
        &[handler::CREATE, handler::READ, handler::DELETE, handler::LIST],
    ),
    // An AppStream 2.0 app block: created, read and removed, with no update and no list
    // handler.
    (
        "AWS::AppStream::AppBlock",
        &[handler::CREATE, handler::READ, handler::DELETE],
    ),
    // An Amazon Bedrock guardrail, which its provider answers for in full.
    ("AWS::Bedrock::Guardrail", EVERY_HANDLER),
    // A published VERSION of a guardrail: cut, read and removed. A version is a snapshot, so
    // it is neither changed in place nor enumerated on its own.
    (
        "AWS::Bedrock::GuardrailVersion",
        &[handler::CREATE, handler::READ, handler::DELETE],
    ),
    // An EC2 key pair: created (generated or imported), read, listed and removed. Its every
    // writable property is settled when the pair is made, so its provider declares no update
    // handler.
    (
        "AWS::EC2::KeyPair",
        &[handler::CREATE, handler::READ, handler::DELETE, handler::LIST],
    ),
    // The AWS Lake Formation grant of Data Catalog permissions to a principal: granted, read,
    // enumerated and revoked. Every property of a grant is part of the grant itself — the owning
    // service publishes `GrantPermissions` and `RevokePermissions` and nothing that changes one
    // in place — so its provider declares NO update handler.
    (
        "AWS::LakeFormation::PrincipalPermissions",
        &[handler::CREATE, handler::READ, handler::DELETE, handler::LIST],
    ),
    // The association of Lake Formation tags with a Data Catalog resource: added, read,
    // enumerated and removed. An association IS the pair of a resource and the tags on it, so
    // there is nothing an update could change in place and its provider declares no update
    // handler either.
    (
        "AWS::LakeFormation::TagAssociation",
        &[handler::CREATE, handler::READ, handler::DELETE, handler::LIST],
    ),
    // The AWS Elemental MediaTailor channel assembly resources and the playback configuration.
    // Each of them is created, read, changed in place, enumerated and removed through the
    // owning service's own API — `CreateChannel`/`DescribeChannel`/`UpdateChannel`/
    // `ListChannels`/`DeleteChannel` and the matching families for the source location, the
    // live and VOD sources under it, and the playback configuration.
    ("AWS::MediaTailor::Channel", EVERY_HANDLER),
    // The one exception is a channel's access POLICY, which is the policy OF ONE CHANNEL and
    // is therefore reached through the channel rather than enumerated: the owning service
    // publishes `PutChannelPolicy`, `GetChannelPolicy` and `DeleteChannelPolicy` and no
    // listing operation at all, so its provider declares create, read, update and delete and
    // NO list handler.
    (
        "AWS::MediaTailor::ChannelPolicy",
        &[handler::CREATE, handler::READ, handler::UPDATE, handler::DELETE],
    ),
    ("AWS::MediaTailor::LiveSource", EVERY_HANDLER),
    ("AWS::MediaTailor::PlaybackConfiguration", EVERY_HANDLER),
    ("AWS::MediaTailor::SourceLocation", EVERY_HANDLER),
    ("AWS::MediaTailor::VodSource", EVERY_HANDLER),
    // An EventBridge Scheduler schedule group: created, read, listed and removed. A group
    // carries nothing an update could change beside its tags.
    (
        "AWS::Scheduler::ScheduleGroup",
        &[handler::CREATE, handler::READ, handler::DELETE, handler::LIST],
    ),
    // A CloudWatch Logs LOG GROUP, which its provider answers for in full: that service
    // publishes `CreateLogGroup`, `DescribeLogGroups` (which both reads one and enumerates
    // them), `DeleteLogGroup`, and the calls that change a group in place — its retention
    // policy, its KMS key and its tags — which is the update handler.
    ("AWS::Logs::LogGroup", EVERY_HANDLER),
    // One cell-level filter on a Data Catalog table: created, read, listed and removed through
    // AWS Lake Formation's own `CreateDataCellsFilter`, `GetDataCellsFilter`,
    // `ListDataCellsFilter` and `DeleteDataCellsFilter`. Its provider declares NO update
    // handler — every property of the type carries "Update requires: Replacement", so a filter
    // selecting different cells is a different filter.
    (
        "AWS::LakeFormation::DataCellsFilter",
        &[handler::CREATE, handler::READ, handler::DELETE, handler::LIST],
    ),
    // The three types CloudFormation serves ITSELF inside the stack that declares them: no
    // handler package at all, which is what [`NON_PROVISIONABLE_RESOURCE_TYPES`] states.
    ("AWS::CloudFormation::CustomResource", &[]),
    ("AWS::CloudFormation::WaitCondition", &[]),
    ("AWS::CloudFormation::WaitConditionHandle", &[]),
];

/// The handlers `type_name`'s resource provider declares, or `None` for a type whose handler
/// block this emulator does not record ([`DECLARED_HANDLERS`]).
pub fn declared_handlers(type_name: &str) -> Option<&'static [&'static str]> {
    DECLARED_HANDLERS
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, handlers)| *handlers)
}

/// Every resource type this catalogue records a handler block for.
///
/// A record ABOUT a type is a record OF that type: the registry that reports a type's
/// `handlers` holds a record for every type named here, so the two cannot disagree about which
/// types exist.
pub fn handler_catalogued_resource_types() -> impl Iterator<Item = &'static str> {
    DECLARED_HANDLERS.iter().map(|(type_name, _)| *type_name)
}

/// Whether `type_name`'s resource provider declares `handler` — asked by every API that acts
/// on a resource THROUGH that handler, before it dispatches.
///
/// FAIL-OPEN for a type the catalogue does not record: "this emulator does not know the
/// handler block" is not "the provider declares nothing", so such a type is served exactly as
/// it was. A type the catalogue DOES record is held to its row.
pub fn declares_handler(type_name: &str, handler: &str) -> bool {
    declared_handlers(type_name).is_none_or(|handlers| handlers.contains(&handler))
}

/// The properties a resource type's provider definition schema declares `required`: the ones
/// a model of that type cannot be without, in the order the schema lists them (which is the
/// alphabetical order the type's own reference publishes its properties in).
///
/// Catalog source: the `required` list of each type's published resource provider definition
/// schema, which the "AWS resource and property types reference" of the CloudFormation User
/// Guide publishes property by property as "Required: Yes".
///
/// Two readers, so it lives here once, exactly as the handler block and the identifiers above
/// are: the registry REPORTS this list as the `required` of the type's schema — a client reads
/// the registry to learn which properties a resource of the type cannot be created without —
/// and Cloud Control API REFUSES a model that omits one of them. Held apart, a client could
/// read one required list off the registry and have that API judge a model by another.
///
/// Deliberately PARTIAL, as the handler catalogue is: a type with no row states nothing — the
/// reader that needs an answer for it falls back on what it knows — while a row states the
/// whole `required` list of that type's schema, so a type whose schema requires nothing has no
/// row rather than an empty one.
const DECLARED_REQUIRED_PROPERTIES: &[(&str, &[&str])] = &[
    // `AWS::CloudFormation::Stack`: a stack IS the name it answers to for as long as it is
    // live — CloudFormation's own `CreateStack` declares `StackName` required and no name is
    // generated for a stack — so that name is the one property a model of the type cannot be
    // without.
    ("AWS::CloudFormation::Stack", &["StackName"]),
    // `AWS::CloudFormation::StackSet`: the reference publishes `PermissionModel` ("describes
    // how the IAM roles required for stack set operations are created") and `StackSetName`
    // with "Required: Yes" — a stack set is created under that name and operated through the
    // roles that model decides, and neither is something CloudFormation picks for it.
    (
        "AWS::CloudFormation::StackSet",
        &["PermissionModel", "StackSetName"],
    ),
    // `AWS::CloudWatch::Alarm`: "the arithmetic operation to use when comparing the specified
    // statistic and threshold" and "the number of periods over which data is compared to the
    // specified threshold" are the two the schema declares required.
    (
        "AWS::CloudWatch::Alarm",
        &["ComparisonOperator", "EvaluationPeriods"],
    ),
    // `AWS::Logs::LogStream`: a log stream is a stream INSIDE one log group, so the group it
    // belongs to is required; the stream's own name follows the generated-name rule.
    ("AWS::Logs::LogStream", &["LogGroupName"]),
    // `AWS::SSM::Parameter`: a parameter IS the value it holds, of the kind it is declared as,
    // and its name follows the generated-name rule.
    ("AWS::SSM::Parameter", &["Type", "Value"]),
    // `AWS::StepFunctions::StateMachine`: the role the state machine executes as is the one
    // member the schema declares required, the definition being declarable in either of its
    // forms.
    ("AWS::StepFunctions::StateMachine", &["RoleArn"]),
    // The two types that ARE the access policy of an Amazon SQS queue: each is the document and
    // the queue (or queues) it is installed on, and both schemas declare the document and the
    // queue property required — a model carrying neither describes no policy on any queue.
    ("AWS::SQS::QueuePolicy", &["PolicyDocument", "Queues"]),
    ("AWS::SQS::QueueInlinePolicy", &["PolicyDocument", "Queue"]),
    // `AWS::SecurityAgent::AgentSpace`: an agent space is addressed by the name it is created
    // under, so a model without one describes no agent space at all.
    ("AWS::SecurityAgent::AgentSpace", &["Name"]),
];

/// The properties `type_name`'s schema declares `required`
/// ([`DECLARED_REQUIRED_PROPERTIES`]), or `None` for a type whose `required` list this
/// emulator does not record.
pub fn declared_required_properties(type_name: &str) -> Option<&'static [&'static str]> {
    DECLARED_REQUIRED_PROPERTIES
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, required)| *required)
}

/// The IDENTIFIERS a resource type's schema declares, for the types whose handler block is
/// catalogued above: the `primaryIdentifier` pointers whose values together identify one
/// resource, and each `additionalIdentifiers` set a request may name one by instead.
///
/// Catalog source: the `primaryIdentifier` and `additionalIdentifiers` of each type's
/// published resource provider definition schema, with the `/properties/` prefix of each
/// pointer dropped.
///
/// Two readers, so it lives here once: the registry REPORTS these members as part of the
/// type's schema — a client reads them to learn which property to pass as the identifier of a
/// resource — and Cloud Control API RESOLVES a reference against them. Held apart, a client
/// could read one identifier off the registry and have that API refuse it.
///
/// A type absent from here states nothing: its identifier is whatever the reader that needs
/// one derives, which for Cloud Control API is the property the type's own name convention
/// gives it.
const DECLARED_IDENTIFIERS: &[(&str, DeclaredIdentifiers)] = &[
    (
        "AWS::ApiGateway::RestApi",
        DeclaredIdentifiers {
            primary: &["RestApiId"],
            additional: &[],
        },
    ),
    (
        "AWS::AppConfig::Application",
        DeclaredIdentifiers {
            primary: &["ApplicationId"],
            // An application's NAME addresses it in AWS AppConfig — every
            // `ApplicationIdentifier` member of that service is "the application ID or name" —
            // so the schema publishes it as a second way to name one.
            additional: &[&["Name"]],
        },
    ),
    (
        "AWS::AppConfig::ConfigurationProfile",
        DeclaredIdentifiers {
            primary: &["ApplicationId", "ConfigurationProfileId"],
            additional: &[],
        },
    ),
    (
        "AWS::AppConfig::Environment",
        DeclaredIdentifiers {
            primary: &["ApplicationId", "EnvironmentId"],
            additional: &[],
        },
    ),
    (
        "AWS::AppConfig::HostedConfigurationVersion",
        DeclaredIdentifiers {
            primary: &["ApplicationId", "ConfigurationProfileId", "VersionNumber"],
            additional: &[],
        },
    ),
    (
        "AWS::EC2::KeyPair",
        DeclaredIdentifiers {
            primary: &["KeyName"],
            // Amazon EC2 addresses a key pair by the id it assigned as well as by the name
            // the request supplied, so the schema publishes that id as a second way to name
            // one.
            additional: &[&["KeyPairId"]],
        },
    ),
    (
        "AWS::MediaTailor::ChannelPolicy",
        DeclaredIdentifiers {
            // A channel policy is the access policy OF ONE CHANNEL, so what identifies it is
            // that channel: its schema points `primaryIdentifier` at `/properties/ChannelName`,
            // and the type carries no name or id of its own — the owning service reaches one
            // only through the channel it belongs to.
            primary: &["ChannelName"],
            additional: &[],
        },
    ),
    (
        "AWS::Scheduler::ScheduleGroup",
        DeclaredIdentifiers {
            primary: &["Name"],
            additional: &[],
        },
    ),
];

/// The identifiers one catalogued resource type's schema declares.
#[derive(Debug, Clone, Copy)]
pub struct DeclaredIdentifiers {
    /// The `primaryIdentifier` pointers, in the order the schema lists them — which is the
    /// order their values are joined in where there is more than one.
    pub primary: &'static [&'static str],
    /// Each `additionalIdentifiers` set: one entry per SECONDARY identifier, each the
    /// properties that identifier is made of.
    pub additional: &'static [&'static [&'static str]],
}

/// The identifiers `type_name`'s schema declares ([`DECLARED_IDENTIFIERS`]), or `None` for a
/// type this catalogue states none for.
pub fn declared_identifiers(type_name: &str) -> Option<DeclaredIdentifiers> {
    DECLARED_IDENTIFIERS
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, identifiers)| *identifiers)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The catalogued types are the only ones in the class, and the question is asked of
    /// the WHOLE name: a prefix of one, a suffix of one and a type of another service are
    /// each provisionable as far as this module is concerned.
    #[test]
    fn only_the_catalogued_types_have_no_provider() {
        let cases: &[(&str, bool)] = &[
            ("AWS::CloudFormation::WaitCondition", true),
            ("AWS::CloudFormation::WaitConditionHandle", true),
            ("AWS::CloudFormation::CustomResource", true),
            // A CloudFormation type of its own registry, which a provider does provision.
            ("AWS::CloudFormation::Stack", false),
            // Another service's type, from another namespace entirely.
            ("AWS::SQS::Queue", false),
            // A name that merely CONTAINS a catalogued one, either way round.
            ("AWS::CloudFormation::WaitConditionHandleAlias", false),
            ("My::AWS::CloudFormation::WaitCondition", false),
            // A private extension of a third party, and a value that is no type name.
            ("My::Sample::Resource", false),
            ("", false),
        ];
        for (type_name, expected) in cases {
            let actual = is_non_provisionable(type_name);
            assert_eq!(
                actual, *expected,
                "case {type_name:?}: expected is_non_provisionable {expected}, got {actual}"
            );
        }
    }

    /// The catalogue carries each name once and every entry is a three-segment type name,
    /// so neither a duplicate nor a malformed entry can reach a registry record.
    #[test]
    fn the_catalogue_is_a_set_of_type_names() {
        let mut seen: Vec<&str> = Vec::new();
        for type_name in NON_PROVISIONABLE_RESOURCE_TYPES {
            assert!(
                !seen.contains(type_name),
                "case {type_name:?}: the catalogue carries it twice"
            );
            seen.push(type_name);
            let segments: Vec<&str> = type_name.split("::").collect();
            assert!(
                segments.len() == 3 && segments.iter().all(|segment| !segment.is_empty()),
                "case {type_name:?}: expected three non-empty `::`-separated segments, got \
                 {segments:?}"
            );
        }
    }

    /// RULE: the handler catalogue names each type once, every row names only handlers a
    /// provider definition schema declares, and the two statements about a type with no
    /// provider agree — a type is `NON_PROVISIONABLE` exactly when its catalogued handler set
    /// is missing one of create, read and delete.
    #[test]
    fn the_handler_catalogue_and_the_provisioning_class_agree() {
        let mut seen: Vec<&str> = Vec::new();
        for (type_name, handlers) in DECLARED_HANDLERS {
            assert!(
                !seen.contains(type_name),
                "case {type_name:?}: the handler catalogue carries it twice"
            );
            seen.push(type_name);
            for declared in *handlers {
                assert!(
                    ALL_HANDLERS.contains(declared),
                    "case {type_name:?}: {declared:?} is not a handler a resource provider \
                     definition schema declares, expected one of {ALL_HANDLERS:?}"
                );
            }
            let provisionable = PROVISIONING_HANDLERS
                .iter()
                .all(|required| handlers.contains(required));
            assert_eq!(
                provisionable,
                !is_non_provisionable(type_name),
                "case {type_name:?}: the handler set {handlers:?} and the provisioning class \
                 disagree"
            );
        }
        for type_name in NON_PROVISIONABLE_RESOURCE_TYPES {
            assert_eq!(
                declared_handlers(type_name),
                Some(&[] as &[&str]),
                "case {type_name:?}: a type with no provider must be catalogued with no \
                 handler, got {:?}",
                declared_handlers(type_name)
            );
        }
    }

    /// RULE: the required-property catalogue names each type once, every row states at least
    /// one property (a type whose schema requires nothing has no row at all), and a type
    /// with no row states nothing.
    ///
    /// The rows differ along what the rule generalises over: one required property, several,
    /// and a type the catalogue does not record.
    #[test]
    fn the_required_property_catalogue_states_one_list_per_type() {
        let mut seen: Vec<&str> = Vec::new();
        for (type_name, required) in DECLARED_REQUIRED_PROPERTIES {
            assert!(
                !seen.contains(type_name),
                "case {type_name:?}: the required-property catalogue carries it twice"
            );
            seen.push(type_name);
            assert!(
                !required.is_empty(),
                "case {type_name:?}: a row states the whole required list, so an empty one \
                 must be no row at all"
            );
            let mut sorted = required.to_vec();
            sorted.sort_unstable();
            assert_eq!(
                sorted,
                *required,
                "case {type_name:?}: expected the properties in the order the type's \
                 reference publishes them, got {required:?}"
            );
        }
        let cases: &[(&str, Option<&[&str]>)] = &[
            ("AWS::Logs::LogStream", Some(&["LogGroupName"])),
            ("AWS::SSM::Parameter", Some(&["Type", "Value"])),
            (
                "AWS::CloudFormation::StackSet",
                Some(&["PermissionModel", "StackSetName"]),
            ),
            // Not recorded: the catalogue states nothing about it.
            ("AWS::SQS::Queue", None),
            ("My::Sample::Resource", None),
            ("", None),
        ];
        for (type_name, expected) in cases {
            let actual = declared_required_properties(type_name);
            assert_eq!(
                actual, *expected,
                "case {type_name:?}: expected the required properties {expected:?}, got \
                 {actual:?}"
            );
        }
    }

    /// RULE: a catalogued type is held to its handler set, and a type the catalogue does not
    /// record falls open — every handler is taken to be declared for it, so nothing it serves
    /// today is refused because this catalogue is silent about it.
    #[test]
    fn only_a_catalogued_type_is_held_to_its_handler_set() {
        // The rows differ along which handler is asked for and whether the type declares it:
        // a type with no list handler, one with no update handler, one that declares every
        // handler, a type with no provider at all, a type the catalogue does not record, and
        // a value that is no type name.
        let cases: &[(&str, &str, bool)] = &[
            ("AWS::ACMPCA::Certificate", handler::LIST, false),
            ("AWS::ACMPCA::Certificate", handler::UPDATE, false),
            ("AWS::ACMPCA::Certificate", handler::READ, true),
            ("AWS::ACMPCA::CertificateAuthority", handler::LIST, true),
            ("AWS::ACMPCA::Permission", handler::LIST, false),
            ("AWS::ACMPCA::Permission", handler::UPDATE, false),
            ("AWS::ACMPCA::Permission", handler::READ, true),
            ("AWS::AppRunner::VpcConnector", handler::UPDATE, false),
            ("AWS::AppRunner::VpcConnector", handler::LIST, true),
            ("AWS::Bedrock::Guardrail", handler::LIST, true),
            ("AWS::Bedrock::GuardrailVersion", handler::LIST, false),
            ("AWS::LakeFormation::PrincipalPermissions", handler::UPDATE, false),
            ("AWS::LakeFormation::PrincipalPermissions", handler::LIST, true),
            ("AWS::LakeFormation::PrincipalPermissions", handler::CREATE, true),
            ("AWS::LakeFormation::TagAssociation", handler::UPDATE, false),
            ("AWS::LakeFormation::TagAssociation", handler::LIST, true),
            ("AWS::Scheduler::ScheduleGroup", handler::UPDATE, false),
            ("AWS::LakeFormation::DataCellsFilter", handler::UPDATE, false),
            ("AWS::LakeFormation::DataCellsFilter", handler::LIST, true),
            ("AWS::Logs::LogGroup", handler::UPDATE, true),
            ("AWS::CloudFormation::WaitCondition", handler::READ, false),
            // Not recorded: every handler falls open.
            ("AWS::SQS::Queue", handler::LIST, true),
            ("AWS::Logs::LogStream", handler::UPDATE, true),
            ("My::Sample::Resource", handler::CREATE, true),
            ("", handler::DELETE, true),
        ];
        for (type_name, asked, expected) in cases {
            let actual = declares_handler(type_name, asked);
            assert_eq!(
                actual, *expected,
                "case {type_name:?}/{asked:?}: expected declares_handler {expected}, got \
                 {actual}"
            );
        }
    }
}
