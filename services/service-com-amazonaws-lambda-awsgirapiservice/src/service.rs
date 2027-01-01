// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-lambda-awsgirapiservice` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! ## The download plane
//!
//! `GetFunction` hands out `Code$Location`, "A presigned URL that you can use to download
//! the deployment package", and `GetLayerVersion` hands out `Content$Location`, "A link to
//! the layer archive in Amazon S3"; a URL this service announces is a promise that a
//! caller can follow it, so each one is presigned against the base URL this emulator is
//! reached on and carries the object's S3 address — the per-region bucket and the key
//! under it — in its PATH (`crate::state::download_object_path`), a path space no modelled
//! operation binds. Two seams carry them, the same pair any emulated data plane uses:
//!
//! - [`Service::can_handle`] also claims a request addressed to an object of those
//!   published stores, so a URL this service handed out is not answered as a request
//!   naming no operation;
//! - [`Service::override_operation`] serves it, through [`Downloads`], which declares no
//!   auth scheme of its own and so leaves the fetch held to the credential the announced URL
//!   carries: the location is PRESIGNED (`crate::state::download_location`), a presigned
//!   request carries its SigV4 credential in the QUERY rather than in an `Authorization`
//!   header, and the emulator verifies every request signature itself — so the signature,
//!   its expiry and the method and path it was minted for are checked at the front door
//!   before any object is served, and a fetch presenting no credential at all is refused
//!   there. [`Downloads`]'s own note states the same invariant at the impl site.
//!
//! What it serves is the bytes the store HOLDS for the object the URL names: the
//! deployment package of the function revision the location was reported for (a published
//! version froze its own, so its location keeps serving those after the unpublished
//! version's code is replaced), or one layer version's archive. A download is a pure
//! READ: it answers the same bytes twice and changes nothing a later caller sees. A URL
//! whose object this emulator holds no bytes for — an S3-sourced package it does not
//! resolve — is a `404`, because nothing may be served that was not stored.
//!
//! ## The function URL plane
//!
//! `CreateFunctionUrlConfig` hands out "a dedicated HTTP(S) endpoint that you can use to
//! invoke your function", and a request to that endpoint names no modelled operation either,
//! so it is carried by the same two seams: [`Service::can_handle`] claims a request
//! addressed to a function URL this store HOLDS, and [`Service::override_operation`] serves
//! it through [`function_url::FunctionUrlPlane`], which runs the function the URL is attached
//! to and answers what the run produced. Unlike a download, it is mounted TWICE — once per
//! `AuthType` — because which callers a URL admits is carried by the auth schemes the serving
//! operation declares, so the emulator still verifies every signature and this service checks
//! none. See that module's own header.
//!
//! ## The Region a request is addressed to
//!
//! Lambda is reached through a REGIONAL endpoint, and a Region the account has not turned on
//! serves it nothing at all: every request a client addresses there is refused ahead of
//! dispatch rather than answered out of this account's store, because an answer served out of
//! it would report one Region's functions at every Region's endpoint. [`region_admission`]
//! takes that decision, in front of the audit record, the IAM decision and every handler, for
//! every dispatch this file mounts for the modelled API; which Regions are on for the account
//! is the ACCOUNT API's own state, read through [`crate::state::region_opt_in`].
//!
//! ## How a broken constraint is stated
//!
//! An AWS constraint message is built from the REQUEST — `1 validation error detected:
//! Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>` — and
//! the value between the quotes is the one the caller SUBMITTED, whole. One part of that
//! sentence the framework cannot produce from the violations alone is exactly that value:
//! its constraint walk stores the echo ELIDED (a byte-bounded prefix plus
//! `... [<n> bytes]`, a marker AWS never emits), because the clause interpolates whatever
//! is stored and a caller controls the length, and the unelided value is recoverable only
//! from the built input — which [`Service::override_refusal`] is never handed.
//!
//! [`StatedPerOperation`] is where it comes from: every modelled operation is served
//! wrapped in it, the wrapper asks `service_common::validation` for the framework's OWN
//! violations against that operation's input schema with each echo restored to the bytes
//! the caller sent (up to [`LARGEST_QUOTED_VALUE_BYTES`]), and [`stated_violations`] —
//! which `override_refusal` goes through as well — words them, so the two refusal paths
//! cannot drift.
//!
//! One value is never restored: that of a member the model marks `@sensitive`. AWS states
//! such a clause as the member and the requirement with NOTHING between them, because the
//! value is the thing the mark says not to disclose — so the framework's own redaction of it
//! STANDS, and the restoration above puts back the echo of every other member only.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_schema_server::ProtocolError;
use aws_smithy_types::body::SdkBody;
use service_common::event_stream::EventStreamRoute;
use service_common::shared_path::SharedPathArn;
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext,
    OperationRoutingTable, Refusal, Refused, ServerHttpProtocol, Service, Violation,
    ViolationKind,
};
use std::sync::Arc;

/// How a value the request BODY carries that the protocol cannot READ into its member's
/// modelled type is refused, which is not the class of failure a broken constraint is; see
/// the module's own header.
mod body_value_coercion;

/// WHY a read of a function's code-signing association that finds none still answers a
/// 200, and why that answer still carries both of the read's members; see the module's own
/// header.
mod absent_association;

/// WHICH runtime identifiers a layer listing's compatibility filter admits — a set wider
/// than the one the model's `Runtime` enum publishes — and the sentence a value outside it
/// is refused with; see the module's own header.
pub(crate) mod accepted_runtimes;

/// The CLASS this service's validator holds a member with an OPEN `@pattern` to — a value of a
/// single line — which the engines that compile one leave unenforced; see the module's own
/// header.
mod applied_patterns;

/// The DATA leg of this front door: which of this service's calls CloudTrail records as data
/// events of the function they run, and how one such record reaches the account's trails; see
/// the module's own header.
pub mod data_events;

/// The AUTHORIZATION gate every modelled control-plane call of this service is served behind:
/// which action and which resource IAM decides it against; see the module's own header.
pub mod control_plane_authorization;

/// The class of fault every error body of this service names in its `Type` member, which
/// no raise site carries because it is a property of the failure rather than of the call.
/// Applied to every response [`StatedPerOperation`] answers; see the module's own header.
pub mod fault_class;

/// The FUNCTION URL data plane: how a request to the endpoint `CreateFunctionUrlConfig`
/// handed out is served by the function that URL is attached to; see the module's own
/// header.
pub mod function_url;

/// How a request to a function URL that the emulator's authentication layer turned away is
/// worded; see the module's own header.
mod function_url_refusal;

/// The envelope every refusal of a request following one of this service's presigned download
/// URLs travels in, and which class an unusable presigned credential belongs to; see the
/// module's own header.
mod download_refusal;

/// The MANAGEMENT leg of this front door: every control-plane call it serves is a management
/// event of the account, recorded in the event history CloudTrail's `LookupEvents` reads; see
/// the module's own header.
pub mod management_events;

/// The media type an INVOCATION's response announces, which is the media type of the
/// document the function produced rather than of the binding it travels in; see the
/// module's own header.
mod invoke_media_type;

/// The ORDER the clauses about ONE member are stated in, which is a property of the shape the
/// member targets; see the module's own header.
mod clause_order;

/// The members of this model whose broken constraint is stated as AWS's own fixed sentence
/// rather than as the constraint envelope, because AWS keeps the value opaque; see the
/// module's own header.
mod opaque_members;

/// WHERE this service answers for a resource-based policy that is too large, and why that
/// answer is not stated at this layer; see the module's own header.
mod policy_length;

/// Whether the resource-based policy a policy READ reports grants public access, which that
/// read states beside the document; see the module's own header.
pub mod public_access;

/// WHICH expression a `@pattern` requirement quotes, where the expression the service
/// publishes for a shape is not the one the model snapshot writes; see the module's own
/// header.
pub(crate) mod published_patterns;

/// WHICH SigV4 presentation this API endpoint authenticates a request by, and the refusal of
/// one that presents its credential in the query alone; see the module's own header.
pub mod query_signed_request;

/// Whether the regional endpoint a request reached serves this account AT ALL, decided ahead of
/// every operation this service's API front door serves; see the module's own header.
pub mod region_admission;

/// The size a request to one operation of this service may reach, and the `413` refusal for
/// one that passes it; see the module's own header.
pub(crate) mod request_quota;

/// The header every answer of this service names the request it answered in, which is where
/// an SDK reads its response metadata's `RequestId` from; see the module's own header.
pub mod request_id_header;

/// How a value bound into the request URI that the protocol cannot CONVERT to its member's
/// modelled type is refused, which is not the class of failure a broken constraint is; see
/// the module's own header.
mod uri_value_coercion;

/// WHERE a constraint broken by a COLLECTION's elements is stated, and what that clause says
/// an element has to satisfy; see the module's own header.
mod validation;

/// The LIST a clause about a collection member quotes, where the validating walk holds only a
/// summary of its size; see the module's own header.
mod submitted_collections;

/// The DECLARATION of this service's hand-authored type modules, which cannot live in the
/// generated `ops/types/mod.rs`; see the module's own header.
#[path = "ops/types_local/mod.rs"]
pub mod types_local;

/// The largest single value ONE clause of this service's validation refusal quotes back.
///
/// An AWS constraint message always quotes the value it refused IN FULL — that is the one
/// thing the sentence's value half is for — and the shared restorer's own ceiling
/// (`service_common::validation`, 16 KiB) is sized for the members most models declare, so a
/// value longer than it would be quoted as a prefix plus a `... [<n> bytes]` marker AWS never
/// emits. A caller breaks a `@length` maximum by sending MORE than it, so the ceiling cannot
/// be the maximum itself: it is that maximum times a fixed factor, wide enough for the
/// OVERSHOOTS this service is recorded quoting in full — the largest `@length` maximum this
/// model puts on a string member, `ResourcePolicy`'s 20480
/// (`smithy_query(query="shape", shape="ResourcePolicy")`), times eight, which carries a
/// document several times that maximum (the recorded `PutResourcePolicy` refusal of corpus
/// `simparity-behavioral-aws-v1`, check `lambda.put-resource-policy-length-exceeded`, quotes
/// one roughly four and a half times it) with headroom.
///
/// It is a MODEL constant times a fixed factor, not a request-sized one: past it the
/// framework's own shortened rendering stands, so a message can never be sized by the request
/// however much a caller sends, and that one divergence stays where it belongs — the frozen
/// crate stores only the elided value, which `services/common/src/validation.rs` records as
/// the core seam this whole re-read exists until.
pub(crate) const LARGEST_QUOTED_VALUE_BYTES: usize = 8 * 20_480;

/// Serve one `crate::ops::<module>::<Operation>` per line through `table`: behind this
/// service's AUTHORIZATION gate ([`control_plane_authorization::Authorized`], so IAM decides
/// every one of these calls ahead of the handler), AUDITED, as a
/// call of the read/write class the management-event catalog states for it
/// ([`management_events::recorded_class`]), and still wrapped in [`StatedPerOperation`] —
/// inside the recorder, so a record reports the operation's own typed input and outcome
/// while the refusal wording stays this service's. Each row is keyed by its operation shape
/// name, the routing key `ServerHttpProtocol::routing_key` resolves and the generated table
/// is keyed by.
///
/// A row the catalog holds no class for is skipped rather than guessed at: those are the
/// INVOCATIONS, which [`data_events`] files as data events of the function they run. So the
/// list below and that catalog cannot disagree about which calls are management events.
///
/// Outside all of that sits the endpoint's own REGION ADMISSION
/// ([`region_admission::RegionAdmitted`]): a request addressed to a Region this account has not
/// turned on is refused before the record, the IAM decision and the handler, because it is a
/// fact of the endpoint the request reached rather than of the operation it named.
macro_rules! wrap_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            if let Some(kind) = management_events::recorded_class(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
            ) {
                let admitting = ::std::sync::Arc::clone(&$engine);
                $table.serve_behind(
                    control_plane_authorization::Authorized::new(
                        crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
                        ::std::sync::Arc::clone(&$engine),
                    ),
                    kind,
                    move |audited, _envelope| {
                        region_admission::RegionAdmitted::new(
                            admitting,
                            StatedPerOperation::new(audited),
                        )
                    },
                );
            }
        )+
    };
}

/// The order this service states one enum's value set in, one row per enum.
///
/// The value SET is the model's and the CHECK is the framework's; only the order the
/// sentence lists the set in is chosen here, because no model records it: AWS states a
/// value set in neither the model's declaration order nor ascending order, so each row
/// is RECORDED from an AWS answer rather than computed, and each row below names the
/// corpus units its order was recorded from.
///
/// A row is matched by its value SET rather than by the member the clause names (see
/// [`reported_enum_order`]), because the order is a property of the enum SHAPE: every
/// member targeting that enum, in any operation, is stated alike. An enum with no row —
/// every other enum this model declares — keeps the model's declaration order, which is
/// the only order there is evidence for.
const REPORTED_ENUM_ORDERS: &[&[&str]] = &[
    // com.amazonaws.lambda#UpdateRuntimeOn (`Auto | Manual | FunctionUpdate` in the
    // model), reported by AWS as below. Source: the answer the corpus unit
    // `lambda.put-runtime-management-config-invalid-mode-rejected` carries for an
    // `UpdateRuntimeOn` outside its value set.
    &["FunctionUpdate", "Manual", "Auto"],
    // com.amazonaws.lambda#InvocationType (`Event | RequestResponse | DryRun` in the
    // model), reported by AWS as below. Source: the answers the corpus units
    // `lambda-batch-diag-submit-wrapper-function-handle-mistakes`,
    // `lambda-function-invocation-paths` and `lambda-lsrno-traj-invoke-reproduces-timeout`
    // carry for an `InvocationType` outside its value set. The response-streaming entry
    // point admits the same three values and reports them in the same order — recorded from
    // the answer the corpus unit `invoke-stream-invocation-type-enum-is-case-sensitive`
    // carries for one outside the set — so this one row states both members, which is what
    // matching a row by its value SET is for
    // (`crate::ops::invoke_with_response_stream`).
    &["DryRun", "RequestResponse", "Event"],
    // com.amazonaws.lambda#EventSourcePosition (`TRIM_HORIZON | LATEST | AT_TIMESTAMP` in
    // the model), reported by AWS as below. Source: the answers the corpus units
    // `lambda.msk-esm-invalid-starting-position-rejected` and
    // `lambda.msk-esm-topics-list-too-long-rejected` carry for a `StartingPosition`
    // outside its value set.
    &["LATEST", "AT_TIMESTAMP", "TRIM_HORIZON"],
    // com.amazonaws.lambda#KafkaSchemaRegistryAuthType (`BASIC_AUTH |
    // CLIENT_CERTIFICATE_TLS_AUTH | SERVER_ROOT_CA_CERTIFICATE | OAUTHBEARER_AUTH` in the
    // model), reported by AWS as below. Source: the answer the corpus unit
    // `lambda__secretsmanager.kafka-esm-schema-registry-config-invalid-shape-rejected`
    // carries for a schema registry access configuration's `Type` outside its value set.
    &[
        "CLIENT_CERTIFICATE_TLS_AUTH",
        "OAUTHBEARER_AUTH",
        "SERVER_ROOT_CA_CERTIFICATE",
        "BASIC_AUTH",
    ],
    // com.amazonaws.lambda#SourceAccessType (`BASIC_AUTH | VPC_SUBNET | VPC_SECURITY_GROUP |
    // SASL_SCRAM_512_AUTH | SASL_SCRAM_256_AUTH | VIRTUAL_HOST | CLIENT_CERTIFICATE_TLS_AUTH |
    // SERVER_ROOT_CA_CERTIFICATE | OAUTHBEARER_AUTH | OAUTHBEARER_SCOPE |
    // OAUTHBEARER_AUDIENCE | OAUTHBEARER_LOGICAL_CLUSTER | OAUTHBEARER_IDENTITY_POOL |
    // IAM_AUTH | IAM_OAUTHBEARER_AUTH` in the model), reported by AWS as below. Source: the
    // recorded answer the corpus unit `lambda-rmq-traj-mapping-request-shape-mistakes`
    // carries for a source access configuration's `Type` outside its value set — its whole
    // message, which that unit replays clean against value for value.
    &[
        "CLIENT_CERTIFICATE_TLS_AUTH",
        "OAUTHBEARER_AUDIENCE",
        "OAUTHBEARER_SCOPE",
        "OAUTHBEARER_AUTH",
        "IAM_AUTH",
        "VPC_SUBNET",
        "OAUTHBEARER_IDENTITY_POOL",
        "VPC_SECURITY_GROUP",
        "SERVER_ROOT_CA_CERTIFICATE",
        "IAM_OAUTHBEARER_AUTH",
        "BASIC_AUTH",
        "SASL_SCRAM_512_AUTH",
        "VIRTUAL_HOST",
        "OAUTHBEARER_LOGICAL_CLUSTER",
        "SASL_SCRAM_256_AUTH",
    ],
    // com.amazonaws.lambda#CapacityProviderState (`Pending | Active | Failed | Deleting` in
    // the model), reported by AWS as below. Source: the answer the corpus unit
    // `list-capacity-providers-state-filter-enum-values` carries for a `State` filter outside
    // its value set.
    &["Active", "Deleting", "Pending", "Failed"],
    // com.amazonaws.lambda#LogType (`Tail | None` in the model), reported by AWS as below.
    // Source: the answers the corpus units
    // `invoke-stream-log-type-outside-enum-refused-tail-carries-log` and
    // `lambda__logs.invoke-with-unknown-log-type-rejected-and-runs-no-handler` carry for a
    // `LogType` outside its value set — the response-streaming entry point and the buffered
    // one, which target the same enum and so are stated alike by the one row.
    &["Tail", "None"],
    // com.amazonaws.lambda#SystemLogLevel (`DEBUG | INFO | WARN` in the model), reported by
    // AWS as below. Source: the answer the corpus unit
    // `lambda__logs.system-log-level-outside-debug-info-warn-rejected` carries for a logging
    // configuration's `SystemLogLevel` outside its value set.
    &["WARN", "INFO", "DEBUG"],
    // com.amazonaws.lambda#ApplicationLogLevel (`TRACE | DEBUG | INFO | WARN | ERROR | FATAL`
    // in the model), reported by AWS as below. Source: the answer the corpus unit
    // `lambda.create-function-application-log-level-outside-enum-rejected` carries for a
    // logging configuration's `ApplicationLogLevel` outside its value set. Every member
    // targeting that enum — the create and the update of a function's configuration — is
    // stated alike, which is what matching a row by its value SET is for.
    &["FATAL", "TRACE", "WARN", "ERROR", "INFO", "DEBUG"],
    // com.amazonaws.lambda#CapacityProviderPredefinedMetricType
    // (`LambdaCapacityProviderAverageCPUUtilization |
    // LambdaCapacityProviderAverageGPUUtilization` in the model), reported by AWS as below.
    // Source: the answer the corpus unit
    // `lambda-create-capacity-provider-predefined-metric-type-enum` carries for a scaling
    // policy's `PredefinedMetricType` outside its value set.
    &[
        "LambdaCapacityProviderAverageGPUUtilization",
        "LambdaCapacityProviderAverageCPUUtilization",
    ],
    // com.amazonaws.lambda#CodeSigningPolicy (`Warn | Enforce` in the model), reported by AWS
    // as below. Source: the answer the corpus unit
    // `lambda-create-code-signing-config-untrusted-artifact-policy-enum` carries for a code
    // signing policy's `UntrustedArtifactOnDeployment` outside its value set.
    &["Enforce", "Warn"],
    // com.amazonaws.lambda#FunctionUrlAuthType (`NONE | AWS_IAM` in the model), reported by
    // AWS as below. Source: the answer the corpus unit
    // `lambda-create-function-url-config-auth-type-enum` carries for an `AuthType` outside its
    // value set.
    &["AWS_IAM", "NONE"],
    // com.amazonaws.lambda#RecursiveLoop (`Allow | Terminate` in the model), reported by AWS
    // as below. Source: the answer the corpus unit
    // `lambda-recursion-config-loop-value-outside-enum-rejected` carries for a
    // `RecursiveLoop` outside its value set.
    &["Terminate", "Allow"],
    // com.amazonaws.lambda#S3ObjectStorageMode (`COPY | REFERENCE` in the model), reported by
    // AWS as below. Source: the answer the corpus unit
    // `lambda__s3.create-function-unknown-s3-object-storage-mode-rejected` carries for a
    // code location's `S3ObjectStorageMode` outside its value set. Every member targeting
    // that enum — a function's `Code` on both writes and a layer version's content — is
    // stated alike, which is what matching a row by its value SET is for.
    &["REFERENCE", "COPY"],
    // com.amazonaws.lambda#InvokeMode (`BUFFERED | RESPONSE_STREAM` in the model), reported
    // by AWS as below. Source: the answer the corpus unit
    // `lambda-update-function-url-config-auth-and-invoke-mode-enums` carries for an
    // `InvokeMode` outside its value set. Both writes of a function URL and its read target
    // that enum, so the one row states them all.
    &["RESPONSE_STREAM", "BUFFERED"],
    // com.amazonaws.lambda#ExecutionStatus (`RUNNING | SUCCEEDED | FAILED | TIMED_OUT |
    // STOPPED | DELETING | PAUSING | PAUSED` in the model), reported by AWS as below. Source:
    // the answer the corpus unit `lambda.durable-list-unknown-status-filter-rejected` carries
    // for a `ListDurableExecutionsByFunction` `Statuses` element outside its value set.
    &[
        "SUCCEEDED",
        "TIMED_OUT",
        "DELETING",
        "STOPPED",
        "PAUSED",
        "PAUSING",
        "FAILED",
        "RUNNING",
    ],
    // com.amazonaws.lambda#OperationAction (`START | SUCCEED | FAIL | RETRY | CANCEL` in the
    // model), reported by AWS as below. Source: the answer the corpus unit
    // `lambda.checkpoint-durable-execution-unknown-update-action-rejected` carries for an
    // `OperationUpdate$Action` outside its value set — `CheckpointDurableExecution`'s own
    // `Updates[].Action`, the one member of this model that targets that enum.
    &["SUCCEED", "START", "RETRY", "CANCEL", "FAIL"],
];

/// The value sets this service PUBLISHES for an enumerated type whose published set is not
/// the one the on-disk model declares, as `(declared, published)` rows
/// (`service_common::validation_message::StatedEnumValueSets`, whose reader matches the
/// declared half as a SET and states the published half).
///
/// A refusal reports the values the SERVICE admits, which for a type the service has grown
/// since this model was captured lists more than the model declares — so the row cannot be
/// matched by set equality the way [`REPORTED_ENUM_ORDERS`] matches one, and the published
/// values are stated in the order the recorded refusal lists them. Which values a member
/// ADMITS is still the model's: a value the schema does not declare is refused by the
/// framework's own check, whatever this table lists.
const PUBLISHED_ENUM_VALUE_SETS: &service_common::validation_message::StatedEnumValueSets<
    'static,
> = &[(
    // com.amazonaws.lambda#OperationType, declared by this model as the six values below and
    // published by the service with `DISTRIBUTED_MAP` beside them, in the order the recorded
    // refusal lists. Source: the answer the corpus unit
    // `lambda.checkpoint-durable-execution-unknown-operation-type-rejected` carries for an
    // `OperationUpdate$Type` outside the value set.
    &[
        "EXECUTION",
        "CONTEXT",
        "STEP",
        "WAIT",
        "CALLBACK",
        "CHAINED_INVOKE",
    ],
    &[
        "DISTRIBUTED_MAP",
        "CALLBACK",
        "STEP",
        "CONTEXT",
        "WAIT",
        "CHAINED_INVOKE",
        "EXECUTION",
    ],
)];

/// The enum value set this service NAMES at one MEMBER, where the set its refusal lists is
/// not the values that member admits at all, as `(member path, the set it names)` rows.
///
/// [`PUBLISHED_ENUM_VALUE_SETS`] is the other half of the same question and cannot carry
/// these: that table states the set a TYPE is published with, so it is matched by the
/// declared values and holds every one of them — the service grew the type and the sentence
/// lists more than the model declares. A row here states the literal a refusal of ONE MEMBER
/// was recorded naming, which lists neither more nor fewer of the member's values but other
/// text entirely, so it is keyed by the member path the clause is stated at and nothing is
/// derived from it.
///
/// Which values the member ADMITS is untouched either way: a value the schema does not
/// declare is refused by the framework's own check, and one it declares is accepted, whatever
/// this table lists.
const STATED_MEMBER_ENUM_VALUE_SETS: &[(&str, &[&str])] = &[(
    // `TracingConfig$Mode` targets com.amazonaws.lambda#TracingMode (`Active | PassThrough`),
    // and the refusal of a value outside it names the set below instead — neither mode, and
    // nothing the model or this service could derive. Source: the answer the corpus unit
    // `lambda.create-function-tracing-mode-outside-enum-rejected` carries for a
    // `TracingConfig$Mode` outside the value set. The member is spelled the same by every
    // operation that nests that structure, so the one row states them all.
    "tracingConfig.mode",
    &["event"],
)];

/// The value set this service states at the member path `member`, or `None` for every member
/// whose clause lists the values the member admits ([`reported_enum_order`]).
fn stated_member_enum_value_set(member: &str) -> Option<Vec<String>> {
    STATED_MEMBER_ENUM_VALUE_SETS
        .iter()
        .find(|(path, _)| *path == member)
        .map(|(_, stated)| stated.iter().map(|value| (*value).to_string()).collect())
}

/// `allowed` in the order this service reports that enum in, or in the order the model
/// declares it (the order it arrived in) when there is no recorded order for it — the
/// only order there is evidence for.
fn reported_enum_order(allowed: &[String]) -> Vec<String> {
    // A type whose PUBLISHED set differs from the declared one is stated from that set,
    // which carries its own order ([`PUBLISHED_ENUM_VALUE_SETS`]).
    if let Some(published) =
        service_common::validation_message::stated_enum_value_set(allowed, PUBLISHED_ENUM_VALUE_SETS)
    {
        return published.iter().map(|value| (*value).to_string()).collect();
    }
    match REPORTED_ENUM_ORDERS
        .iter()
        .find(|reported| is_same_set(reported, allowed))
    {
        Some(reported) => reported.iter().map(|value| (*value).to_string()).collect(),
        None => allowed.to_vec(),
    }
}

/// Whether two value sets hold the same values. An enum's values are unique by
/// definition, so equal lengths plus containment is set equality.
fn is_same_set(reported: &[&str], allowed: &[String]) -> bool {
    reported.len() == allowed.len()
        && reported
            .iter()
            .all(|value| allowed.iter().any(|candidate| candidate == value))
}

/// The literal first URI path segments that LEAD to the `{Resource}` ARN label of the
/// one path space this model and a peer signing as `lambda` bind IDENTICALLY:
/// `ListTags` (`GET`), `TagResource` (`POST`) and `UntagResource` (`DELETE`) are all
/// bound to `/2017-03-31/tags/{Resource}` here AND in the Lambda MicroVMs model, so the
/// model-derived path discriminator alone cannot separate the two there. Source:
/// `smithy_query(query="digest", …)` on both models.
const SHARED_TAGGING_PATH: &[&str] = &["2017-03-31", "tags"];

/// The `aws.api#service$arnNamespace` every service signing as `lambda` shares
/// (`smithy_query(query="service_info")`: `arnNamespace: lambda` for all four), and so
/// the only service field an ARN any of their tagging operations addresses can carry.
const SHARED_ARN_NAMESPACE: &str = "lambda";

/// The ARN resource types reachable on [`SHARED_TAGGING_PATH`] that belong to a PEER
/// service rather than to this one.
///
/// A resource belongs to the service whose own operations MINT it: `microvm-image` is
/// minted by `CreateMicrovmImage` in the Lambda MicroVMs service, whose model binds the
/// same tagging URIs and whose `TaggableResource` pattern accepts it (this model's does
/// not). Every other type that pattern accepts here — `function`, `layer`,
/// `code-signing-config`, `event-source-mapping`, `capacity-provider`,
/// `network-connector` — is minted by this
/// service or has no other claimant, so it stays with this endpoint, whose own identity
/// IS the shared signing name (`sdkId: Lambda`, `endpointPrefix: lambda`). Source:
/// `smithy_query(query="shape", shape="TaggableResource")` on both models.
const PEER_TAGGING_RESOURCE_TYPES: &[&str] = &["microvm-image"];

/// Whether this service claims a request on the `/2017-03-31/tags/{Resource}` path space
/// it shares with the Lambda MicroVMs service.
///
/// The ARN in the path names the resource, and a resource belongs to exactly one of the
/// two endpoints, so the resource type decides: this endpoint claims every tagging
/// request EXCEPT one whose ARN names a peer's resource. Everything else on the shared
/// API-date segment stays here — a label that names no recognisable `lambda` resource, and
/// a path under that segment neither model binds — because this is the service the shared
/// signing name belongs to, so exactly one service claims every request on it.
fn claims_shared_tagging_path(parts: &http::request::Parts) -> bool {
    match service_common::shared_path::shared_path_arn(
        parts.uri.path(),
        SHARED_TAGGING_PATH,
        SHARED_ARN_NAMESPACE,
    ) {
        SharedPathArn::NotShared | SharedPathArn::Unrecognised => true,
        SharedPathArn::Resource(kind) => !PEER_TAGGING_RESOURCE_TYPES.contains(&kind.as_str()),
    }
}

/// The `com-amazonaws-lambda-awsgirapiservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: function_url_refusal::FunctionUrlRefusals<Eng>,
    /// Serves the download URLs `GetFunction` and `GetLayerVersion` announce, from the
    /// SAME shared engine the generated entry threads into every operation — not a
    /// second copy of the store.
    downloads: Downloads<Eng>,
    /// Serves `InvokeWithResponseStream`, whose `@streaming`-union output the generated
    /// routing-table entry declines; from the same shared engine, for the same reason.
    ///
    /// It is served NAMING its request, as every other answer of this service is: a
    /// response-streaming invocation is an invocation, so its answer carries the id of the
    /// invocation it ran (see [`request_id_header`]) — and behind the same REGION ADMISSION
    /// every other dispatch of this front door carries ([`region_admission`]).
    response_stream: region_admission::RegionAdmitted<
        Eng,
        NamingItsRequest<
            EventStreamRoute<crate::ops::invoke_with_response_stream::ResponseStreamEntry<Eng>>,
        >,
    >,
    /// Serves the FUNCTION URL endpoints `CreateFunctionUrlConfig` hands out, from the same
    /// shared engine, for the same reason as [`Downloads`]: a request to one names no
    /// modelled operation at all. Mounted once per KIND OF CALLER, because which callers a
    /// request is admitted as is carried by the auth schemes the serving operation declares
    /// (see [`function_url`]): this one serves a `NONE` URL to a request presenting no
    /// credential, which the emulator therefore authenticates nobody of.
    function_urls_anonymous: function_url::FunctionUrlPlane<Eng>,
    /// See [`Self::function_urls_anonymous`]: the mounting that serves a `NONE` URL to a
    /// request that PRESENTS a credential, which the emulator verifies because this mounting
    /// declares the SigV4 scheme.
    function_urls_signed_public: function_url::FunctionUrlPlane<Eng>,
    /// See [`Self::function_urls_anonymous`]: the mounting that serves the URLs whose
    /// `AuthType` is `AWS_IAM`.
    function_urls_aws_iam: function_url::FunctionUrlPlane<Eng>,
    /// Answers the request that presented its SigV4 credential in the QUERY alone, which this
    /// API endpoint reads no authentication of ([`query_signed_request`]). One dispatch for
    /// every modelled operation alike, because the decision is a fact of the endpoint the
    /// request reached rather than of the operation it named.
    query_signed: query_signed_request::QuerySignedRequests,
    /// The same modelled operations the generated table holds, each wrapped in
    /// [`StatedPerOperation`] so a refused request QUOTES the value it refused rather
    /// than the framework's shortened rendering of it, and each behind the endpoint's own
    /// REGION ADMISSION ([`region_admission`]). Keyed by the routing key the
    /// protocol resolves — the key the generated table uses — and built from the SAME
    /// shared engine, so a wrapped operation reads and writes the one store.
    stated: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // The one engine every crate that mounts this service names, spelled once so the
        // operation list below reads as it did when this constructor was generic.
        type Eng = ::engine::InMemoryEngine;
        // The table every modelled operation of this service is served through: the AUDIT
        // table, so each control-plane call it serves is recorded in the account's event
        // history where CloudTrail's `LookupEvents` reads it (see [`management_events`]) —
        // one code path for all of them, rather than a recorder per handler.
        let mut table = management_events::recording_table(&engine);
        // EVERY operation the generated table holds, because the rule is the SERVICE's and
        // not one operation's: an operation whose input declares no constraint simply never
        // has a violation to state, which the wrapper reads off that operation's own input
        // schema. An operation added later is added here too, or its refusal quotes the
        // shortened value again and its calls are served unrecorded;
        // `every_modelled_operation_is_wrapped` below fails when one is missing.
        // `InvokeWithResponseStream` is the one exception, and not an omission:
        // its output binds a `@streaming` union, so it implements no
        // `smithy_server_runtime::Operation` at all and is served by `response_stream`
        // below, which reads and checks its own input against the model.
        wrap_operations!(
            table,
            engine,
            add_layer_version_permission::AddLayerVersionPermission,
            add_permission::AddPermission,
            cancel_durable_execution_job::CancelDurableExecutionJob,
            checkpoint_durable_execution::CheckpointDurableExecution,
            create_alias::CreateAlias,
            create_capacity_provider::CreateCapacityProvider,
            create_code_signing_config::CreateCodeSigningConfig,
            create_event_source_mapping::CreateEventSourceMapping,
            create_function::CreateFunction,
            create_function_url_config::CreateFunctionUrlConfig,
            create_layer::CreateLayer,
            delete_alias::DeleteAlias,
            delete_capacity_provider::DeleteCapacityProvider,
            delete_code_signing_config::DeleteCodeSigningConfig,
            delete_durable_execution::DeleteDurableExecution,
            delete_event_source_mapping::DeleteEventSourceMapping,
            delete_function::DeleteFunction,
            delete_function_code_signing_config::DeleteFunctionCodeSigningConfig,
            delete_function_concurrency::DeleteFunctionConcurrency,
            delete_function_event_invoke_config::DeleteFunctionEventInvokeConfig,
            delete_function_url_config::DeleteFunctionUrlConfig,
            delete_layer::DeleteLayer,
            delete_layer_version::DeleteLayerVersion,
            delete_provisioned_concurrency_config::DeleteProvisionedConcurrencyConfig,
            delete_resource_policy::DeleteResourcePolicy,
            get_account_settings::GetAccountSettings,
            get_alias::GetAlias,
            get_capacity_provider::GetCapacityProvider,
            get_code_signing_config::GetCodeSigningConfig,
            get_durable_execution::GetDurableExecution,
            get_durable_execution_history::GetDurableExecutionHistory,
            get_durable_execution_job::GetDurableExecutionJob,
            get_durable_execution_state::GetDurableExecutionState,
            get_event_source_mapping::GetEventSourceMapping,
            get_function::GetFunction,
            get_function_code_signing_config::GetFunctionCodeSigningConfig,
            get_function_concurrency::GetFunctionConcurrency,
            get_function_configuration::GetFunctionConfiguration,
            get_function_event_invoke_config::GetFunctionEventInvokeConfig,
            get_function_recursion_config::GetFunctionRecursionConfig,
            get_function_scaling_config::GetFunctionScalingConfig,
            get_function_url_config::GetFunctionUrlConfig,
            get_layer::GetLayer,
            get_layer_version::GetLayerVersion,
            get_layer_version_by_arn::GetLayerVersionByArn,
            get_layer_version_policy::GetLayerVersionPolicy,
            get_policy::GetPolicy,
            get_provisioned_concurrency_config::GetProvisionedConcurrencyConfig,
            get_resource_policy::GetResourcePolicy,
            get_runtime_management_config::GetRuntimeManagementConfig,
            list_aliases::ListAliases,
            list_capacity_providers::ListCapacityProviders,
            list_code_signing_configs::ListCodeSigningConfigs,
            list_durable_execution_jobs::ListDurableExecutionJobs,
            list_durable_executions_by_function::ListDurableExecutionsByFunction,
            list_event_source_mappings::ListEventSourceMappings,
            list_function_event_invoke_configs::ListFunctionEventInvokeConfigs,
            list_function_url_configs::ListFunctionUrlConfigs,
            list_function_versions_by_capacity_provider::ListFunctionVersionsByCapacityProvider,
            list_functions::ListFunctions,
            list_functions_by_code_signing_config::ListFunctionsByCodeSigningConfig,
            list_layer_versions::ListLayerVersions,
            list_layers::ListLayers,
            list_provisioned_concurrency_configs::ListProvisionedConcurrencyConfigs,
            list_tags::ListTags,
            list_versions_by_function::ListVersionsByFunction,
            pause_durable_execution::PauseDurableExecution,
            publish_layer_version::PublishLayerVersion,
            publish_version::PublishVersion,
            put_function_code_signing_config::PutFunctionCodeSigningConfig,
            put_function_concurrency::PutFunctionConcurrency,
            put_function_event_invoke_config::PutFunctionEventInvokeConfig,
            put_function_recursion_config::PutFunctionRecursionConfig,
            put_function_scaling_config::PutFunctionScalingConfig,
            put_provisioned_concurrency_config::PutProvisionedConcurrencyConfig,
            put_resource_policy::PutResourcePolicy,
            put_runtime_management_config::PutRuntimeManagementConfig,
            remove_layer_version_permission::RemoveLayerVersionPermission,
            remove_permission::RemovePermission,
            resume_durable_execution::ResumeDurableExecution,
            send_durable_execution_callback_failure::SendDurableExecutionCallbackFailure,
            send_durable_execution_callback_heartbeat::SendDurableExecutionCallbackHeartbeat,
            send_durable_execution_callback_success::SendDurableExecutionCallbackSuccess,
            stop_durable_execution::StopDurableExecution,
            stop_durable_executions_by_function::StopDurableExecutionsByFunction,
            tag_resource::TagResource,
            untag_resource::UntagResource,
            update_alias::UpdateAlias,
            update_capacity_provider::UpdateCapacityProvider,
            update_code_signing_config::UpdateCodeSigningConfig,
            update_event_source_mapping::UpdateEventSourceMapping,
            update_function_code::UpdateFunctionCode,
            update_function_configuration::UpdateFunctionConfiguration,
            update_function_event_invoke_config::UpdateFunctionEventInvokeConfig,
            update_function_url_config::UpdateFunctionUrlConfig,
            update_layer::UpdateLayer,
        );
        let mut stated = table.finish();
        // The INVOCATIONS, which are the two rows above that are NOT management events of the
        // account: a call that runs a function acts on that function's contents, which
        // CloudTrail records as a DATA event and delivers only into the bucket of a trail
        // whose event selectors admit it (see [`data_events`]). Each one is served behind the
        // same `StatedPerOperation` wrapper every other row carries — the record is built
        // inside it, from the operation's own typed input and outcome, and the delivery is
        // made outside it, once the response that names the request exists.
        data_events::serve_invocation_data_events(&mut stated, &engine);
        Self {
            entry: function_url_refusal::FunctionUrlRefusals::new(Arc::clone(&engine)),
            response_stream: region_admission::RegionAdmitted::new(
                Arc::clone(&engine),
                NamingItsRequest(EventStreamRoute(
                    crate::ops::invoke_with_response_stream::ResponseStreamEntry::new(Arc::clone(
                        &engine,
                    )),
                )),
            ),
            downloads: Downloads {
                engine: Arc::clone(&engine),
            },
            function_urls_anonymous: function_url::FunctionUrlPlane::anonymous(Arc::clone(&engine)),
            function_urls_signed_public: function_url::FunctionUrlPlane::signed_public(
                Arc::clone(&engine),
            ),
            function_urls_aws_iam: function_url::FunctionUrlPlane::aws_iam(Arc::clone(&engine)),
            query_signed: query_signed_request::QuerySignedRequests,
            stated,
        }
    }
}

/// Serves one operation that is NOT wrapped in [`StatedPerOperation`] — the
/// response-streaming invocation, which implements no `smithy_server_runtime::Operation` to
/// wrap — and names the request on its answer.
///
/// It adds nothing else: the request, the service and the context are handed to the inner
/// entry unchanged, so its input check, its handler and its event-stream body are its own.
/// The naming is the service's one rule for every answer it sends, including the id of an
/// invocation the call ran (see [`request_id_header`]).
struct NamingItsRequest<O>(O);

impl<O: ErasedOperation + 'static> ErasedOperation for NamingItsRequest<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // `run` already answers a boxed future, which is what the scope takes.
        Box::pin(request_id_header::naming_its_request(
            self.0.run(svc, req, ctx),
        ))
    }

    /// The inner entry's modelled auth schemes: naming a response must not change which
    /// schemes sign the request.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.0.auth_schemes()
    }
}

/// One modelled operation, served so that a refused request is stated the way this service
/// states it: with the value as SUBMITTED between the quotes.
///
/// Nothing else is re-implemented. A request this wrapper does not refuse is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error. The violations come from the framework's
/// own machinery ([`stated_refusal`]), so this cannot refuse a request the framework's own
/// walk would accept, nor accept one it would refuse, and the WORDING is the same
/// [`stated_violations`] that [`Service::override_refusal`] uses — so the two refusal paths
/// cannot drift. The cost is that a request this wrapper does not refuse is read twice,
/// once here and once in the operation's own sequence, because the framework hands no
/// already-built input to an operation — including on the data-plane operations, where a
/// `Payload` blob makes that second read the larger one. What the second read KEEPS is
/// bounded whatever the request's size (`service_common::validation` collects at most 256
/// leaves, and at most 64 KiB of them or the one ceiling this service states for a single
/// quoted value, [`LARGEST_QUOTED_VALUE_BYTES`], whichever is larger — a blob contributes no
/// leaf at all), so only the parse is paid twice; removing even that needs the core seam
/// `services/common/src/validation.rs` records — handing a handler, or `override_refusal`,
/// the input the framework already built.
struct StatedPerOperation<O> {
    operation: O,
}

impl<O> StatedPerOperation<O> {
    /// Wrap one operation, already constructed from the shared engine.
    fn new(operation: O) -> Self {
        Self { operation }
    }
}

/// This service's answer to every modelled constraint `req` breaks, for the operation `O`:
/// the violations the framework's own walk finds — each value echo restored to the bytes
/// the caller sent, up to [`LARGEST_QUOTED_VALUE_BYTES`] — and the wording
/// [`stated_violations`] gives them. `None` when the request breaks none, and for a failure
/// that is NOT a refusal (a body the codec cannot read at all, a member of the wrong type),
/// which the framework's own walk answers in its own envelope.
///
/// The same ONE read also yields the request's own LISTS, which a clause stated at a list
/// member quotes and no violation carries (see [`validation`]): both halves come out of the
/// walk that already built the input, so the request is not read a third time for them. The
/// MAP a clause stated at a map member quotes is read beside them
/// ([`validation::submitted_maps`]), out of the request itself, because the shared walk reads
/// a map back only for a map of strings and this model declares one of doubles.
///
/// A member's modelled `@pattern` is a rule about the request whatever the expression is
/// written with, and AWS holds a value to it END TO END: the expressions this model writes
/// with a look-around, and the ones whose top-level alternation sits outside the `^`/`$` pair
/// the model wrapped it in, are therefore decided here too
/// (`service_common::unapplied_patterns`, which reads which members carry one off this
/// operation's own input schema) and stated together with what the walk itself found, in the
/// order this service's validator aggregates one request's clauses in: the members as the
/// input shape declares them
/// (`service_common::unapplied_patterns::stated_together_keeping_clause_order`), and the
/// clauses about ONE member in the order that validator EVALUATES that member's own
/// requirements ([`clause_order`], applied where the refusal is worded).
fn stated_refusal<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, Refused)> {
    stated_refusal_reading(
        &RefusalReads {
            name: O::NAME,
            schema: O::INPUT_SCHEMA,
            walked: walked_violations::<O>,
            unapplied: unapplied_violations::<O>,
            unaccounted: unaccounted_violations::<O>,
            lists: service_common::validation::submitted_request_lists::<O>,
            quoting: submitted_collections::quoting_the_submitted_lists::<O>,
        },
        protocol,
        req,
    )
}

/// The collections one refusal of this service may quote, keyed by the member path the clause
/// about each is stated at: a list or a map the request carried, rendered as the value AWS
/// states at that member.
type RenderedCollections = ::std::collections::HashMap<String, String>;

/// The shared collecting walk for ONE operation, with the lists it rebuilt beside the
/// violations ([`RefusalReads::walked`]).
type WalkedViolations =
    fn(&dyn ServerHttpProtocol, &RtRequest) -> (Vec<Violation>, RenderedCollections);

/// A walk of ONE operation's request that answers violations alone
/// ([`RefusalReads::unapplied`], [`RefusalReads::unaccounted`]).
type ViolationsOf = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// The read of ONE operation's own collections ([`RefusalReads::lists`]).
type CollectionsOf = fn(&dyn ServerHttpProtocol, &RtRequest) -> RenderedCollections;

/// The restoration of the lists ONE operation's clauses quote ([`RefusalReads::quoting`]).
type QuotingLists = fn(&dyn ServerHttpProtocol, &RtRequest, Vec<Violation>) -> Vec<Violation>;

/// What reading a refusal of ONE operation's input needs off that operation's own TYPE, taken
/// as plain values: the operation's name and input schema, and the four walks for it as
/// function pointers.
///
/// Why: the ORDER those reads are taken in, and everything decided about what they return, is
/// the same for every operation of this service, while a body compiled per operation is paid
/// once per operation in every binary this service is linked into — and a binary linking every
/// service of this workspace has to stay small enough to link. The walks themselves already
/// keep one body each for the whole workspace (`service_common::validation::read_of`); this
/// keeps the deciding around them one body too.
struct RefusalReads {
    /// The operation, as the model names it ([`Operation::NAME`]).
    name: &'static str,
    /// Its input schema ([`Operation::INPUT_SCHEMA`]).
    schema: &'static ::aws_smithy_schema::Schema,
    /// The shared collecting walk for it, with the lists it rebuilt beside the violations.
    walked: WalkedViolations,
    /// The modelled expressions neither engine applied, judged over whole values.
    unapplied: ViolationsOf,
    /// The values outside the class this service's validator holds an OPEN expression to.
    unaccounted: ViolationsOf,
    /// The request's own lists of scalars, keyed by the member path a clause is stated at.
    lists: CollectionsOf,
    /// The clauses about a list of STRUCTURES, with that list quoted into them.
    quoting: QuotingLists,
}

/// The shared collecting walk for `O`, quoting up to this service's own ceiling.
fn walked_violations<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> (Vec<Violation>, RenderedCollections) {
    service_common::validation::refusing_violations_with_lists_withholding_sensitive_quoting_up_to::<O>(
        protocol,
        req,
        LARGEST_QUOTED_VALUE_BYTES,
    )
}

/// The modelled expressions neither engine applied to `O`'s request, judged over whole values.
fn unapplied_violations<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    service_common::unapplied_patterns::unapplied_violations_over_whole_values_under::<O>(
        protocol,
        req,
        // The structures this model's writes NEST, which no input schema names
        // ([`validation::NESTED_BODY_SHAPES`]): a member of one carries its modelled
        // expression exactly as a top-level member does.
        validation::NESTED_BODY_SHAPES,
        // The one expression of this model a LAYER of this service judges end to end,
        // because that layer reaches a member of a nested structure and this walk reaches
        // only what an input schema names (see [`crate::state::arn_member_form`]).
        |pattern| pattern == crate::state::ARN_OR_EMPTY_PATTERN,
    )
}

/// The values of `O`'s request outside the class this service's validator holds a member with
/// an OPEN expression to, which neither engine applies: such a member is one of a single line
/// ([`applied_patterns`]). The violation quotes the member's DECLARED expression, so a clause
/// reads exactly like one the walk itself stated, and the echo collected beside it is dropped
/// here — every clause of this service quotes the value the violation already carries.
fn unaccounted_violations<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    service_common::unapplied_patterns::violations_outside_the_applied_class::<O>(
        protocol,
        req,
        applied_patterns::applied_class,
        validation::NESTED_BODY_SHAPES,
    )
    .into_iter()
    .map(|(violation, _echo)| violation)
    .collect()
}

/// [`stated_refusal`] for a caller holding those reads as VALUES, and the one body of that
/// reading: the same walks in the same order, with nothing in this body about the operation's
/// own type.
fn stated_refusal_reading(
    reads: &RefusalReads,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, Refused)> {
    let (walked, mut collections) = (reads.walked)(protocol, req);
    let unapplied = (reads.unapplied)(protocol, req);
    let violations = service_common::unapplied_patterns::stated_together_keeping_clause_order(
        reads.schema,
        walked,
        unapplied,
    );
    // And the CLASS this service's validator holds a member with an OPEN expression to
    // ([`unaccounted_violations`]).
    let unaccounted = (reads.unaccounted)(protocol, req);
    let stated_a_class = !unaccounted.is_empty();
    let violations = service_common::unapplied_patterns::stated_together_keeping_clause_order(
        reads.schema,
        violations,
        unaccounted,
    );
    // A clause stated at a COLLECTION member quotes the collection the request carried, and the
    // walk above rebuilds one only for a collection IT refused: a request whose only broken
    // requirement is the applied class leaves that walk with nothing, so the request's own lists
    // are read for it here, through the shared reader of a list of scalars
    // (`service_common::validation::submitted_request_lists`, under its own bounds). Read only
    // when such a clause is in the refusal at all, so a request refused by the walk alone pays
    // for no second reading, and the walk's own renderings stand wherever it has one.
    if stated_a_class {
        for (member, rendered) in (reads.lists)(protocol, req) {
            collections.entry(member).or_insert(rendered);
        }
    }
    // And a clause about a LIST member quotes the list the request carried, which the walk
    // above rebuilds only from a list of SCALARS: a list of STRUCTURES is rendered here, so
    // one clause does not state the member and the bound with no value at all
    // ([`submitted_collections`]).
    let violations = (reads.quoting)(protocol, req, violations);
    // And a clause about a MAP member's own `@length` quotes the map the request carried,
    // which the walk has no text rendering for and reports its own `<n> entries` summary of
    // ([`validation::quoting_the_submitted_maps`]).
    let violations = validation::quoting_the_submitted_maps(req, violations);
    collections.extend(validation::submitted_maps(req, &violations));
    let stated = stated_violations(Some(reads.name), &violations, &collections)?;
    Some((violations, stated))
}

/// How this service words a constraint refusal, from the violations alone: the code and the
/// envelope are `service-common`'s, the expression a `@pattern` requirement quotes is
/// [`published_patterns`]'s — which for one member depends on the OPERATION that refused, so
/// `operation` names it where the refusal path knows it and is `None` where it does not — and
/// the ORDER an enum's value set is listed in is this service's ([`reported_enum_order`]).
///
/// The ONE renderer both refusal paths go through — [`StatedPerOperation`] for a request a
/// wrapped operation refuses, and [`Service::override_refusal`] for one the centralized
/// walk refuses — so a caller cannot be told the same broken constraint two ways.
///
/// A member this service refuses OPAQUELY is answered first, with the whole fixed sentence
/// AWS gives it instead of the envelope over its clause (see [`opaque_members`]): the
/// envelope would quote back a token the caller cannot compose and the form a minted one
/// has, neither of which AWS discloses.
///
/// The ORDER the clauses about ONE member are stated in is the order this service's validator
/// EVALUATES that member's requirements, which is a property of the SHAPE the member targets:
/// the bound on the value (`@length`, `@range`) before the expression it has to match for most
/// shapes of this model, and the expression first for the few whose recordings show that order
/// ([`clause_order`]).
///
/// A constraint one of a COLLECTION's elements broke is stated at the COLLECTION member,
/// over the whole set of requirements an element of it has ([`validation`]) and quoting what
/// that member held — which is `collections`, keyed by the member path the clause is stated
/// at. The refusal path that is handed the violations ALONE passes none, so such a clause
/// states the member and the set with no value, exactly as it does for a collection whose
/// own `@length` was broken.
///
/// A constraint one of a MAP's VALUES broke is the same clause about the other collection, so
/// it is stated through the same grouping ([`grouped_onto_its_collection`]) rather than beside
/// it: one member, one value, one nested set, deduped however many entries broke it.
fn stated_violations(
    operation: Option<&str>,
    violations: &[Violation],
    collections: &std::collections::HashMap<String, String>,
) -> Option<Refused> {
    if violations.is_empty() {
        return None;
    }
    if let Some(opaque) = opaque_members::opaque_refusal(violations) {
        return Some(opaque);
    }
    // The MEMBERS are stated in the order they were collected — the order the operation's
    // input shape declares them — and the clauses about ONE member in the order this
    // service's validator evaluates that member's own requirements
    // ([`clause_order`], which is where the few shapes whose expression is evaluated before
    // their bound are named; every other member keeps the bound-first order the collecting
    // walk placed).
    let ordered = clause_order::as_the_validator_evaluates_them(violations);
    let restated: Vec<Violation> = ordered
        .iter()
        .enumerate()
        .map(|(position, violation)| {
            let stated = match &violation.kind {
                ViolationKind::EnumValue(allowed) => {
                    let member = grouped_onto_its_collection(&violation.path, position);
                    // The set this service NAMES at that member, where its refusal was
                    // recorded naming one the member's own values do not make up
                    // ([`STATED_MEMBER_ENUM_VALUE_SETS`]) — and everywhere else the member's
                    // own values, in the order this service reports that enum in.
                    let listed = stated_member_enum_value_set(&member)
                        .unwrap_or_else(|| reported_enum_order(allowed));
                    Violation {
                        path: member,
                        kind: ViolationKind::EnumValue(listed),
                        value: violation.value.clone(),
                        sensitive: violation.sensitive,
                    }
                }
                _ => Violation {
                    path: grouped_onto_its_collection(&violation.path, position),
                    ..violation.clone()
                },
            };
            // And WHICH constraint a value broke, where one reading of a member folds two of
            // them into one (see [`published_patterns`]).
            published_patterns::as_published_constraint_for(operation, stated)
        })
        .collect();
    service_common::validation_message::aws_validation_refusal_over_elements_stating(
        &Refusal::Invalid(restated),
        |pattern| published_patterns::quoted_pattern_for(operation, pattern),
        |collection| collections.get(collection).cloned(),
        validation::element_set,
    )
}

/// How this service words the refusal of a request the HAND-WRITTEN entry read for itself:
/// the same renderer every other refusal of this service goes through ([`stated_violations`]),
/// so one broken constraint is stated one way whichever seam found it.
///
/// `operation` is always named here — the entry knows which operation it serves — and no
/// collection is quoted, because the walk reports the violations alone: a clause about a
/// collection states the member and the set with no value, exactly as it does on the
/// centralized path that is handed the violations by themselves.
pub(crate) fn stated_request_refusal(operation: &str, violations: &[Violation]) -> Option<Refused> {
    stated_violations(
        Some(operation),
        violations,
        &std::collections::HashMap::new(),
    )
}

/// `path` as the grouping above reads a violation inside a COLLECTION: unchanged for every
/// violation but one of a MAP's values, which is re-stated as the collection step that
/// grouping names a collection's child by.
///
/// A map entry's value is reported at `<map member>.<key>` and a list element's at
/// `<collection>.<position>.member`, and AWS states the two in the same clause — the
/// collection member, the collection as the value, the element shape's whole set — so the one
/// grouping states both, and the path a map's violation arrives under is the only difference
/// between them. `position` is this violation's own place among the refusal's violations,
/// which keeps two values of one map on two paths: the clause each produces is identical, and
/// the grouping states an identical clause once.
fn grouped_onto_its_collection(path: &str, position: usize) -> String {
    match validation::map_of_entry(path) {
        // The step a collection's child is named by is the framework's own spelling
        // (`aws_smithy_schema_server::constraints::path::element`), over a position that is
        // this violation's place among the refusal's own violations rather than the entry's
        // place in the map, which the walk does not report.
        Some(map) => format!(
            "{map}.{}",
            ::aws_smithy_schema_server::constraints::path::element(position + 1)
        ),
        None => path.to_string(),
    }
}

impl<O> ErasedOperation for StatedPerOperation<O>
where
    O: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // Every answer names the request it answered, and an answer that started an
        // INVOCATION names that invocation (see [`request_id_header`]): the whole run is
        // served inside that scope, so the operation can state the invocation it started at
        // the moment it mints it.
        //
        // What this shim does is take off the operation's own types the three things only they
        // can answer — its NAME, its INPUT SCHEMA and the reading of a refusal of its own input
        // ([`stated_refusal`], handed over as a function to call rather than called here, so the
        // order and the laziness below are exactly what they were) — and hand them to the one
        // body beside it as plain data. That body names no operation type, so a binary linking
        // every service of this workspace carries one copy of it rather than one per operation
        // served through this layer, which is what keeps this layer's compiled size a count of
        // the services it wraps rather than of their operations.
        Box::pin(request_id_header::naming_its_request(Box::pin(
            served_per_operation(
                O::NAME,
                O::INPUT_SCHEMA,
                stated_refusal::<O>,
                &self.operation,
                svc,
                req,
                ctx,
            ),
        )))
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// How the layer above reads a refusal of ONE operation's own input: the one thing it hands
/// over as code rather than as data, because reading an input needs that operation's own type
/// ([`stated_refusal`]).
type StatedRefusal = fn(&dyn ServerHttpProtocol, &RtRequest) -> Option<(Vec<Violation>, Refused)>;

/// What every modelled operation of this service is served through, with nothing of the
/// operation's own types in it: `name` and `input_schema` are the operation's, `refusal` reads
/// a refusal of its input, and `operation` is the dispatch behind this layer.
///
/// One copy of this body serves every operation of this service (see [`StatedPerOperation`]).
/// The order is the layer's own and is unchanged: a request past the published body quota is
/// refused on its size before its input is read at all, a value that could not be converted to
/// its modelled type is answered in the framework's own envelope before the constraint walk, and
/// only then is the input walked for the constraints it breaks.
async fn served_per_operation<'r>(
    name: &'static str,
    input_schema: &'static ::aws_smithy_schema::Schema,
    refusal: StatedRefusal,
    operation: &'r dyn ErasedOperation,
    svc: &'r dyn Service,
    req: &'r RtRequest,
    ctx: &'r OperationContext<'r>,
) -> RtResponse {
    // A request whose BODY is past the quota published for this operation is
    // refused on its size alone, before it is read as an input at all: that is
    // what makes the refusal a 413 about the request rather than a 400 about what
    // the request would have stored (see [`request_quota`]).
    if let Some(refused) = request_quota::refusing_body(name, req) {
        return fault_class::with_fault_class(name, refused);
    }
    // A value bound into the request URI that cannot be CONVERTED to the modelled
    // type of its member never becomes a value at all, so it fails in the protocol's
    // deserializer rather than against a constraint this model declares: it is
    // answered in the framework's own error envelope, ahead of the constraint walk
    // below, because a request that never became an input has no constraint
    // violations for that walk to state (see [`uri_value_coercion`]).
    if let Some(unconvertible) = uri_value_coercion::refusal_for(input_schema, req.uri()) {
        return uri_value_coercion::serialization_exception(&unconvertible);
    }
    // And the same for a value the request BODY carries: a JSON value the modelled member it
    // is bound to cannot be read from never became a value either, so it is answered in that
    // same envelope, ahead of the constraint walk below (see [`body_value_coercion`]).
    if let Some(unreadable) =
        body_value_coercion::refusal_for(input_schema, req.body().bytes().unwrap_or_default())
    {
        return uri_value_coercion::serialization_exception(&unreadable);
    }
    // The definition is read, used and dropped inside this statement:
    // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
    // below would make this future non-`Send`.
    let refused = refusal(svc.definition().protocol(), req);
    if let Some((violations, stated)) = refused {
        // An OPAQUE refusal is answered as the message alone: the body AWS
        // records for it carries no other member, so it does not name the
        // class of its fault either (see [`opaque_members`]).
        let names_no_fault_class = opaque_members::names_no_fault_class(&violations);
        let response = svc
            .definition()
            .refusal_response(ProtocolError::Invalid(violations), Some(stated), req);
        return if names_no_fault_class {
            response
        } else {
            fault_class::with_fault_class(name, response)
        };
    }
    // A policy read also states whether the policy it reports grants public
    // access (see [`public_access`]); every other answer passes through.
    let answered =
        public_access::with_public_access_allowed(name, operation.run(svc, req, ctx).await);
    // An INVOCATION's response body is the document the function produced, which
    // is announced as the JSON it is (see [`invoke_media_type`]).
    let answered = invoke_media_type::announced(name, answered);
    fault_class::with_fault_class(name, answered)
}

/// Serves a deployment package or a layer archive from the bytes [`crate::state`] holds.
///
/// This is the data plane behind the URLs `GetFunction` and `GetLayerVersion` announce.
/// It is NOT a modelled operation — AWS serves those objects from a presigned S3 URL, and
/// this emulator serves them at the path it published in that URL, on its OWN endpoint,
/// because a URL it announces has to be one a caller can reach. It only READS.
struct Downloads<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> ErasedOperation for Downloads<Eng> {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // An object is READ, so `GET` carries it and `HEAD` reports its metadata
            // without the bytes; anything else is refused as the method it is.
            if !matches!(req.method(), "GET" | "HEAD") {
                return download_error(405, METHOD_NOT_ALLOWED_CODE, METHOD_NOT_ALLOWED_MESSAGE);
            }
            let Some(target) = request_target(req) else {
                return download_error(404, "NoSuchKey", NO_SUCH_KEY_MESSAGE);
            };
            let Some(state) = crate::state::service_state(&*self.engine) else {
                return download_error(
                    500,
                    "ServiceException",
                    "Lambda state is not reachable on this engine",
                );
            };
            let store = state.lock();
            let held = match &target {
                crate::state::DownloadTarget::FunctionPackage { name, revision_id } => store
                    .functions
                    .get(name)
                    .and_then(|function| function.package_at_revision(revision_id))
                    .and_then(crate::state::held_package_bytes),
                crate::state::DownloadTarget::LayerArchive {
                    region,
                    name,
                    version,
                } => store
                    .layer(region, name)
                    .and_then(|layer| layer.versions.get(version))
                    .and_then(|held| held.archive.zip_bytes.as_deref()),
            };
            // A URL whose object this store no longer holds — a deleted function or layer
            // version, a revision that has been replaced — names no object, and so does
            // one whose bytes were never held here at all.
            let Some(bytes) = held else {
                return download_error(404, "NoSuchKey", NO_SUCH_KEY_MESSAGE);
            };
            download_response(bytes, req.method() == "GET")
        })
    }

    // No `auth_schemes` answer of its own, so this plane declares nothing about its own
    // authentication and the emulator's front door holds a fetch to the credential the
    // announced URL carries: the location is PRESIGNED
    // ([`crate::state::download_location`]), a presigned request carries its SigV4
    // credential in the QUERY rather than in an `Authorization` header, and the emulator
    // verifies every request signature itself — so the signature, its expiry and the
    // method and path it was minted for are checked before any object is served, and a
    // fetch presenting no credential at all is refused there. Opting out of a scheme here
    // would be the one way this unmodelled path could serve stored bytes to a caller the
    // front door would otherwise refuse.
}

/// What this service's download message says for an object it does not hold.
const NO_SUCH_KEY_MESSAGE: &str = "The specified key does not exist.";

/// The code and the sentence it answers a method a download does not serve with.
const METHOD_NOT_ALLOWED_CODE: &str = "MethodNotAllowed";
/// See [`METHOD_NOT_ALLOWED_CODE`].
const METHOD_NOT_ALLOWED_MESSAGE: &str = "The specified method is not allowed against this resource.";

/// The object a download request names, or `None` when it names none.
///
/// The PATH is what says which object is addressed — the published store's bucket and the
/// key under it — and `crate::state` reads it back from the same two parts it builds the
/// announced URL out of, so the URL this service mints and the request it serves cannot
/// disagree about either. The path is taken by `service_common`'s one reader of a request
/// URI, so this plane and every other service's claim read a URI the same way.
fn request_target(req: &RtRequest) -> Option<crate::state::DownloadTarget> {
    crate::state::parse_download_target(service_common::request_path(req.uri()))
}

/// Whether the request addresses an object in one of the published download stores.
///
/// The PATH is what makes a request this plane's: a URL this service announced is addressed
/// to its own endpoint, which every modelled operation is addressed to as well, so the
/// published bucket the path opens with is what tells the two apart. The KEY is not part of
/// that reading, so a key naming no object this store holds is answered by the plane as the
/// object it does not hold, not by the router as a request naming no operation.
fn addresses_download_object(req: &RtRequest) -> bool {
    crate::state::addresses_download_store(service_common::request_path(req.uri()))
}

/// Serve one stored object: its own bytes, under its own length.
///
/// `with_body` is false for a `HEAD`, which reports the object's metadata without its
/// bytes.
fn download_response(bytes: &[u8], with_body: bool) -> RtResponse {
    let body = if with_body {
        SdkBody::from(bytes.to_vec())
    } else {
        SdkBody::empty()
    };
    let mut response = RtResponse::new(download_status(200), body);
    // A deployment package and a layer archive are both .zip archives, which is what the
    // store holds for them.
    response
        .headers_mut()
        .insert("content-type", "application/zip");
    response
        .headers_mut()
        .insert("content-length", bytes.len().to_string());
    response
}

/// One refusal of a download request, in the `<Error>` document an object store answers with.
///
/// The path is not a modelled operation and the URL that led here is a presigned OBJECT
/// address, so the refusal is worded in that store's envelope rather than in this service's
/// restJson1 one — the same envelope a refusal of the credential such a URL carries travels
/// in ([`download_refusal`]), so a client of one of these URLs reads every refusal of it the
/// one way.
fn download_error(code: u16, error_code: &str, message: &str) -> RtResponse {
    download_refusal::object_error(code, error_code, message)
}

/// A status a served object is answered with. Every call site passes a constant, so the
/// conversion cannot fail.
fn download_status(code: u16) -> StatusCode {
    StatusCode::try_from(code).expect("the download plane's statuses are valid constants")
}

/// [`addresses_download_object`] for the buffered request `can_handle` is handed, read by
/// the same rule, so the claim and the serving seam cannot disagree about which requests
/// belong to this plane.
fn claims_download_object(parts: &http::request::Parts) -> bool {
    crate::state::addresses_download_store(parts.uri.path())
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // This service signs as `lambda` — a signing name it SHARES with every other
        // emulated service in the Lambda family (Lambda Core, Lambda MicroVMs and
        // Lambda Web; `smithy_query(query="service_info")` gives all four
        // `sigv4Name: lambda`). The router resolves a request's routing key from the
        // SigV4 credential scope first, so all four see the key `lambda`: claiming on
        // the signing name alone makes each one claim the others' traffic, which the
        // router answers `500 AmbiguousService` instead of serving any of them —
        // leaving every Lambda operation unreachable.
        //
        // So the claim is narrowed to this service's own request space, by the one rule
        // `service-common` states for a shared signing name: this model is `restJson1`
        // (a REST protocol, so the `rpc_service_shape_id` argument is `None`), and a
        // REST service's own surface is the modelled URI path space its generated
        // `ROUTE_PATH_SEGMENTS` publishes — here the API-date segments this model binds
        // (`2015-03-31`, `2018-10-31`, …), which are disjoint from the peers' own
        // (`2026-04-04`, `2025-09-09`, `2025-03-07`) except for the shared tagging path
        // `/2017-03-31/tags/{Resource}`, where the ARN decides (see
        // [`claims_shared_tagging_path`]).
        service_common::claims_request(
            parts,
            self.entry.identity().signing_name(),
            crate::ROUTE_PATH_SEGMENTS,
            None,
        ) && claims_shared_tagging_path(parts)
            // And a request addressed to an object in one of the DOWNLOAD stores this
            // service publishes its presigned URLs into, which is a path space of its own
            // that no modelled operation binds: without this the router answers a URL this
            // service handed out as a request naming no operation. See the module docs.
            || claims_download_object(parts)
            // And a request addressed to a FUNCTION URL this service holds, for the same
            // reason: the endpoint `CreateFunctionUrlConfig` handed out names no service
            // in its first label either, and a client that cannot resolve that host
            // reaches the emulator's own endpoint carrying the url id in the path. The
            // claim is narrowed to a URL this store HOLDS (see
            // [`function_url::FunctionUrlPlane::claims`]), so no control-plane request
            // and no other service's traffic is claimed by it.
            || self.function_urls_anonymous.claims(parts)
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        //
        // The download plane is the one such request: a fetch of a URL this service
        // announced names no modelled operation at all, so there is no routing key to
        // resolve for it (see the module docs). Every method addressed to a published
        // download object reaches the plane, which decides the method itself: a read is
        // served and anything else is refused as a method, rather than falling through to
        // the router's answer for an unrouted request.
        //
        // WHO may fetch it is settled before the plane runs, and not by this claim: the
        // plane overrides no `auth_schemes`, so the emulator's front door holds the fetch to
        // the credential the announced URL carries — the location is PRESIGNED
        // ([`crate::state::download_location`]) and the emulator verifies every request
        // signature itself, so the signature, its expiry and the method and path it was
        // minted for are checked there and a fetch carrying none is refused with the object
        // store's own `<Error>` document ([`download_refusal`]). The address below therefore
        // decides only WHICH object a verified fetch names, never whether it is served
        // ([`Downloads`] states the same rule beside the plane itself, and
        // `tests/all/download_plane_presign_verification.rs` pins it on the wire).
        if addresses_download_object(req) {
            return Some(&self.downloads as &dyn ErasedOperation);
        }
        // And a request to a FUNCTION URL this service holds, which names no modelled
        // operation either: the url id is read off the request's address and the serving
        // mounting is the one the stored `AuthType` and the request's own credential name, so
        // a URL restricted to authenticated callers is served only to a request the emulator
        // verified a signature for — and so is a request that PRESENTS a credential to a
        // public URL, because the caller offered an identity and the emulator holds it to it
        // (see [`function_url`]).
        //
        // Every such request is NAMED, including a CORS preflight the addressed URL's own
        // configuration answers: naming it is what keeps the front door's own checks in
        // front of this plane — the refusal of a request whose browser-set headers say a
        // browser sent it from another site, and the signature verification of every mounting
        // that declares a scheme — so nothing this service serves steps around them.
        //
        // A request that addresses a CONFIGURED url is answered HERE and nowhere else: the
        // mounting is chosen from the stored `AuthType` and the request's own credential, and
        // the readings below never reach the block after this one, which is the mounting that
        // declares NO scheme. A pair no mounting claims — unreachable while the three
        // readings stay exhaustive over (`AuthType`, credential) — therefore fails CLOSED, on
        // the mounting that declares the restricted scheme, whose signature the emulator
        // verifies and whose caller the plane holds to the function's own policy.
        if let Some(target) = self.function_urls_anonymous.target(req) {
            // A CORS PREFLIGHT the addressed URL's own configuration answers is served by the
            // mounting that declares NO scheme, whatever that URL's `AuthType` says about the
            // requests that FOLLOW it: a browser attaches no credentials to a preflight, so
            // there is no caller to authenticate, and the plane answers it out of the `Cors`
            // settings alone with nothing invoked
            // ([`function_url::answers_the_preflight_itself`]). Every other request is served
            // by the mounting the stored `AuthType` and the request's own credential name.
            if function_url::answers_the_preflight_itself(&target, req) {
                return Some(&self.function_urls_anonymous as &dyn ErasedOperation);
            }
            let credential = crate::state::invoke_authorization::presented_credential(
                req.headers().get(http::header::AUTHORIZATION.as_str()),
            );
            let serving = [
                &self.function_urls_aws_iam,
                &self.function_urls_signed_public,
                &self.function_urls_anonymous,
            ]
            .into_iter()
            .find(|mounting| mounting.serves(&target.auth_type, credential.as_deref()))
            .unwrap_or(&self.function_urls_aws_iam);
            return Some(serving as &dyn ErasedOperation);
        }
        // An address of that plane no configuration sits behind is served by it too, by the
        // mounting that admits every caller: with no stored `AuthType` there is no
        // restriction to enforce, and the plane answers the one thing there is to say about
        // such an address (see [`function_url`]). Reached only for an address `target` above
        // resolved NOTHING for, so no configured url is ever served by it.
        if self.function_urls_anonymous.addressed(req) {
            return Some(&self.function_urls_anonymous as &dyn ErasedOperation);
        }
        // Every surface this service hands PRESIGNED URLs out for is served above, so what
        // remains is the modelled API — which AWS authenticates by the `Authorization` header
        // alone. A request that presented its credential in the QUERY alone presented this
        // endpoint nothing it reads, so it is answered as carrying no authentication token at
        // all, ahead of any routing key and before any resource is looked up (see
        // [`query_signed_request`]). The signature itself is still the emulator's to verify:
        // the front door reads a request's auth schemes off the MODELLED operation its routing
        // key names, which this never stands in for.
        if query_signed_request::presents_its_credential_in_the_query_alone(req) {
            return Some(&self.query_signed as &dyn ErasedOperation);
        }
        // And `InvokeWithResponseStream`: its output binds a `@streaming` union, which
        // the generated routing-table entry declines (that entry is still what the router
        // reads the model's auth schemes off, so the operation stays signed exactly as the
        // model declares). The match is the operation's own route, applied by the function
        // that lives beside the handler, so routing and handling cannot disagree about
        // which requests it claims.
        if crate::ops::invoke_with_response_stream::addresses_response_streaming_invocations(req) {
            return Some(&self.response_stream as &dyn ErasedOperation);
        }
        // Every other modelled operation is served WRAPPED. This is NOT a re-route: the
        // key is the one the generated table's own protocol resolves, and the operation it
        // names is the one served — wrapped in `StatedPerOperation` so a refused request
        // quotes the value it refused (see that type). A key the model does not name
        // resolves to `None` here exactly as it does in the generated table, so the
        // router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.stated.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it. Everything about the envelope — the `N validation error(s)
        // detected:` prefix, the member paths, the echoed value and every requirement
        // sentence — is the framework's, so the two refusal paths cannot drift.
        //
        // THREE renderings are stated here, none of which a model records:
        //
        // * the ORDER of an enum's value set (see [`reported_enum_order`]);
        // * how a `@pattern` requirement quotes its expression. AWS states it WITHOUT
        //   the `^`/`$` anchors a whole-value Smithy pattern wraps it in, so a
        //   `TaggableResource` the tagging URIs refuse is reported as
        //   `Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*):lambda:…`
        //   rather than `^arn:…$`. That wording is shared by every service on a JSON
        //   protocol, so it lives in `service-common` and is delegated to rather than
        //   restated — the CHECK still uses the model's pattern as written, and only
        //   the rendering drops the pair.
        // * WHICH expression that requirement quotes, and which constraint a value broke, for
        //   a member whose constraints are read differently by different operations (see
        //   [`published_patterns`]). A refusal reaches HERE with the violations alone, naming
        //   no operation, so it states the reading the refused member TARGETS — which is the
        //   right answer on this path because EVERY modelled operation of this service is
        //   served wrapped ([`StatedPerOperation`], mounted for every routing key below), so a
        //   refusal that reaches here is one no modelled operation saw and no layer operation
        //   can produce.
        //
        // Both live in [`stated_violations`], which is also what every wrapped operation
        // words its refusal through. What this path cannot do is quote the value as
        // SUBMITTED: a refusal reaches here with the violations alone, and the unelided
        // value is only recoverable from the built input — which is why the operations are
        // wrapped. A refusal that reaches here is one no wrapped operation saw.
        let Refusal::Invalid(violations) = refusal else {
            // An unauthenticated caller keeps the framework's 403 code and wording.
            return None;
        };
        // The clause ORDER is the framework walk's own, which is the order this service's
        // validator evaluates a member's requirements in (the bound before the expression) —
        // the same order the wrapped path states, so the two cannot report one request's two
        // broken requirements in two orders.
        stated_violations(None, violations, &std::collections::HashMap::new())
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        //
        // The envelope stays the framework's; what is added is the one header every answer
        // of this service names the request it answered in (see [`request_id_header`]), so a
        // client correlating on it has an id for a refused route as much as for a served
        // call.
        Some(request_id_header::with_request_id_header(
            self.entry.routing_error_response(req),
        ))
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}

#[cfg(test)]
mod tests {
    //! The one thing about the wiring above that a wire test cannot see: that the
    //! hand-maintained `wrap_operations!` list is the WHOLE surface, and that every row of
    //! [`REPORTED_ENUM_ORDERS`] still names exactly one enumerated type of the model.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time
    /// rather than embedded: it is JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-lambda-awsgirapiservice.json"
    );

    /// The one modelled operation `wrap_operations!` does not carry, because it
    /// implements no `smithy_server_runtime::Operation` to wrap: its output binds a
    /// `@streaming` union, so it is served by its own hand-written entry, which reads and
    /// checks its own input against the model (`crate::ops::invoke_with_response_stream`).
    const SERVED_BY_ITS_OWN_ENTRY: &str = "InvokeWithResponseStream";

    /// RULE applied to the whole surface: every operation the model declares is served
    /// behind [`StatedPerOperation`], under the same key the generated routing table is
    /// keyed by — so every one of them quotes a refused value as submitted.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an operation
    /// added to the model and not to `wrap_operations!` fails here instead of silently
    /// answering a refusal with the value shortened, and a key spelled differently from
    /// the generated table's fails here instead of silently never being reached by
    /// `override_operation`.
    #[test]
    fn every_modelled_operation_is_wrapped() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .filter(|name| *name != SERVED_BY_ITS_OWN_ENTRY)
            .collect();
        assert!(
            operations.len() > 80,
            "case the model's surface: expected this service's whole operation surface, \
             got {} operations",
            operations.len()
        );

        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.stated.get(operation).is_some(),
                "case {operation}: every modelled operation is served behind \
                 StatedPerOperation; this one is missing from wrap_operations!, so a value \
                 its refusal quotes is the framework's shortened rendering instead of the \
                 bytes the caller sent"
            );
        }
    }

    /// Every enumerated type the model declares, as a set of its values keyed by the shape's
    /// short name.
    fn modelled_enum_value_sets() -> Vec<(String, std::collections::BTreeSet<String>)> {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes")
            .clone();
        shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "enum")
            .map(|(id, shape)| {
                let name = id.rsplit('#').next().unwrap_or(id).to_string();
                let values = shape["members"]
                    .as_object()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|(member, declaration)| {
                        declaration["traits"]["smithy.api#enumValue"]
                            .as_str()
                            .unwrap_or(member)
                            .to_string()
                    })
                    .collect();
                (name, values)
            })
            .collect()
    }

    /// RULE applied to the whole table: a row of [`REPORTED_ENUM_ORDERS`] states the order of
    /// ONE enumerated type, matched by its value SET — so each row must hold exactly the
    /// values some enum of this model declares, and no two rows may hold the same set.
    ///
    /// Without this a row whose values drifted from the shape it was recorded for would
    /// simply never be found (the set would match nothing) and the enum would silently fall
    /// back to the model's declaration order, and two rows over one set would make which
    /// order is stated depend on the order the rows happen to be written in.
    #[test]
    fn every_reported_enum_order_names_one_enum_of_the_model() {
        let modelled = modelled_enum_value_sets();
        let mut seen: Vec<std::collections::BTreeSet<String>> = Vec::new();
        for row in REPORTED_ENUM_ORDERS {
            let stated: std::collections::BTreeSet<String> =
                row.iter().map(|value| (*value).to_string()).collect();
            assert_eq!(
                stated.len(),
                row.len(),
                "case {row:?}: a value set lists each value once"
            );
            let naming: Vec<&str> = modelled
                .iter()
                .filter(|(_, values)| *values == stated)
                .map(|(name, _)| name.as_str())
                .collect();
            assert!(
                !naming.is_empty(),
                "case {row:?}: every row states the order of one enum of this model, and this \
                 set matches none — so the order it records would never be reached"
            );
            assert!(
                !seen.contains(&stated),
                "case {row:?}: two rows state the same value set ({naming:?}), so which order \
                 is reported depends on the order the rows are written in"
            );
            seen.push(stated);
        }
    }

    /// RULE applied to [`PUBLISHED_ENUM_VALUE_SETS`]: each row's DECLARED half must hold
    /// exactly the values some enum of this model declares — otherwise the row would never be
    /// found — and its PUBLISHED half must hold every one of those values once, beside the
    /// ones the service grew, so no value a member admits is left out of the sentence that
    /// lists them.
    #[test]
    fn every_published_enum_value_set_states_one_enum_of_the_model() {
        let modelled = modelled_enum_value_sets();
        for (declared, published) in PUBLISHED_ENUM_VALUE_SETS {
            let asked: std::collections::BTreeSet<String> =
                declared.iter().map(|value| (*value).to_string()).collect();
            assert!(
                modelled.iter().any(|(_, values)| *values == asked),
                "case {declared:?}: every row states the published set of one enum of this \
                 model, and this set matches none — so the values it records would never be \
                 reached"
            );
            let stated: std::collections::BTreeSet<String> =
                published.iter().map(|value| (*value).to_string()).collect();
            assert_eq!(
                stated.len(),
                published.len(),
                "case {published:?}: a value set lists each value once"
            );
            assert!(
                asked.iter().all(|value| stated.contains(value)),
                "case {published:?}: the published set lists every value the member admits, \
                 and this one leaves out {:?}",
                asked.difference(&stated).collect::<Vec<_>>()
            );
            // …and the reader states that published set for the declared one, whatever order
            // the schema presented it in.
            let presented: Vec<String> =
                declared.iter().rev().map(|value| (*value).to_string()).collect();
            let reported = reported_enum_order(&presented);
            let expected: Vec<String> =
                published.iter().map(|value| (*value).to_string()).collect();
            assert_eq!(
                reported, expected,
                "case {declared:?}: expected the published set {expected:?}, got {reported:?}"
            );
        }
    }

    /// RULE applied to [`STATED_MEMBER_ENUM_VALUE_SETS`]: the set a clause lists is the one
    /// recorded for the MEMBER it is stated at, and every other member's clause lists the
    /// values that member admits.
    ///
    /// Stated over the renderer both refusal paths go through, so what is pinned is the
    /// sentence a caller reads and not just the table.
    #[test]
    fn a_member_with_a_recorded_value_set_states_it_and_no_other_member_does() {
        // (case, the member path the clause is stated at, the values the schema presented,
        //  the set the clause must list)
        let rows: &[(&str, &str, &[&str], &str)] = &[
            (
                "the member whose set was recorded",
                "tracingConfig.mode",
                &["Active", "PassThrough"],
                "event",
            ),
            (
                // The same enum at a member no row names keeps the values it admits, so the
                // row is keyed by the member and not by the type.
                "another member targeting the same values",
                "mode",
                &["Active", "PassThrough"],
                "Active, PassThrough",
            ),
            (
                // And a member of another enum entirely is untouched.
                "a member of another enum",
                "loggingConfig.applicationLogLevel",
                &["TRACE", "DEBUG", "INFO", "WARN", "ERROR", "FATAL"],
                "FATAL, TRACE, WARN, ERROR, INFO, DEBUG",
            ),
        ];
        for (case, member, presented, listed) in rows {
            let violation = Violation {
                path: (*member).to_string(),
                kind: ViolationKind::EnumValue(
                    presented.iter().map(|value| (*value).to_string()).collect(),
                ),
                value: Some("Passthrough".to_string()),
                sensitive: false,
            };
            let refused = stated_request_refusal("CreateFunction", &[violation]);
            let message = refused.map(|refused| refused.message).unwrap_or_default();
            let expected = format!(
                "1 validation error detected: Value 'Passthrough' at '{member}' failed to \
                 satisfy constraint: Member must satisfy enum value set: [{listed}]"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
