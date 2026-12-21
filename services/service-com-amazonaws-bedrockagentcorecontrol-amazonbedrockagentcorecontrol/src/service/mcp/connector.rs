// SPDX-License-Identifier: CC0-1.0

//! The tools a gateway target backed by a BUILT-IN CONNECTOR contributes to its gateway's
//! MCP surface, and the AWS call a `tools/call` on one of them makes.
//!
//! # Where the tools come from
//!
//! Such a target names a connector and what of it to expose:
//! `ConnectorTargetConfiguration` is `source` (the `connectorId`, "the identifier for the
//! connector integration", and an optional `version`) + `enabled` ("a list of tool names to
//! enable from this connector. If absent, all tools provided by the connector are enabled")
//! + `configurations`, "a list of per-tool configurations for the connector", each naming
//! "the tool or operation name" with the `parameterValues` to "set as fixed or default
//! values when provisioning this tool", an agent-facing `description` override and
//! `parameterOverrides`, "parameters to expose to the agent at runtime, with optional
//! description overrides".
//!
//! A connector is a PRE-BUILT integration with one AWS service, so the tools it provides are
//! that service's own operations — whatever wire protocol that service speaks ([`Called`]) —
//! and the tools of such a target are the ones its
//! configuration selects, each listed under `<targetName>___<OperationName>`
//! ([`crate::state::qualified_tool_name`]):
//!
//! * `enabled`, where it names any, is the selection — the member AWS documents as exactly
//!   that;
//! * otherwise the operations `configurations` PROVISIONS are, for a configuration that
//!   provisions any: what a per-tool configuration carries is what that tool is
//!   "provisioned" with, and the recorded surface of such a target is one tool per
//!   CONFIGURED operation;
//! * otherwise every operation the connector provides, which is what the documented default
//!   of `enabled` leaves.
//!
//! A name outside the connector's own operation set selects nothing, and a `connectorId`
//! naming no connector this emulator carries contributes no tool at all: nothing is listed
//! that a call could not reach. What a target may state at all is judged where it is
//! submitted ([`connector_configuration_refusal`]): one entry per tool, each naming a tool
//! the connector provides.
//!
//! A tool's `inputSchema` is the AGENT-SUPPLIED members of its operation ([`Member`]), typed
//! and constrained as that operation's own model declares them, MINUS every member the
//! target's configuration FIXES a value for: such a value is the target's, not the agent's, so
//! it is not a property a call may carry. The other way round for a parameter that CONFIGURES
//! how the call runs ([`Member::agent_tunable`]): that one is the target's setting, no property
//! of the tool at all until the configuration states one for it, and then it is advertised
//! carrying what the target gave it as its DEFAULT — which `parameterValues` is as much as it is
//! a pin ("fixed or default values") — so a call may state its own. A `parameterOverrides` entry
//! exposes the parameter it names on the same terms, down to the one knob of a configuration it
//! points at. Its `description` is the one the configuration
//! states for that tool, and absent for a tool the configuration describes nowhere: MCP
//! leaves a tool's description optional and nothing is invented for one.
//!
//! Nothing of this is stored on the target: the tools are projected from the configuration
//! `CreateGatewayTarget` persisted whenever the gateway is asked, so an update that rewrites
//! the enabled set or a pin is reflected by the next `tools/list`. The projection is a READ:
//! it writes nothing here and nothing in the connected service.
//!
//! # What a call of one of them does
//!
//! A `tools/call` on such a tool is THAT OPERATION OF THAT SERVICE, called over the
//! in-process transport into this same emulator ([`invoke`]): the connected service's own
//! wire protocol, at the address that protocol addresses the operation by — the one endpoint
//! an `awsJson` service names its operations in a header at, or the route a REST service binds
//! the operation to, with the members it binds to path labels filling that route's labels
//! ([`ConnectorCall::rendered`]) — and a request body carrying the members the tool advertises
//! and the values the configuration states.
//!
//! A call is bound to that request only after it is checked against the tool's OWN
//! advertised schema, before anything is called:
//!
//! * a FIXED parameter is not a property of the tool's input, so a call that nevertheless
//!   names one is REFUSED ([`ConnectorTool::pinned_parameters_set_by`]) — the pin is the
//!   only control a target has over which resource an agent may reach, so an agent-supplied
//!   value for it is a request the gateway will not perform rather than one it quietly
//!   rewrites;
//! * a value outside what the advertised property admits — another type, a string outside
//!   its enumeration, an object whose own properties the property does not declare — is
//!   refused on the gateway's own schema
//!   ([`ConnectorTool::schema_violations`]), so a bad argument is the caller's own failure
//!   rather than a failure of the service the gateway would have called.
//!
//! What is then sent is the advertised members the call carried, the values the
//! configuration states for everything the call left unset, and the connector's own default
//! for a member none of them set
//! ([`Member::connector_default`]) — so an argument naming a member the tool does not
//! advertise is not sent at all, and an agent cannot steer a call away from the resource its
//! target pinned.
//!
//! It is made AS THE GATEWAY'S ROLE, through the one in-process caller every call a gateway
//! makes on a target's behalf goes out by ([`super::role_signed_call`]): which resources the
//! call may reach is the CALLED service's own authorization decision, and its answer —
//! refusal included — is what the tool reports.

use ::aws_smithy_types::{Document, Number};
use ::serde_json::{json, Map, Value};
use ::smithy_server_runtime::OperationContext;

use crate::ops::types::ConnectorTargetConfiguration;

/// The media type an `awsJson1_0` request body travels under.
const AWS_JSON_1_0_CONTENT_TYPE: &str = "application/x-amz-json-1.0";

/// The header an `awsJson` protocol names the called operation in.
const TARGET_HEADER: &str = "x-amz-target";

/// The JSON Schema type a connector tool's properties carry: every member the connector's
/// tools offer is a string one, whether its modelled type is a string or an enum over
/// strings.
const STRING_SCHEMA_TYPE: &str = "string";

/// The JSON Schema type a tool's `inputSchema` is: an object of its properties.
const OBJECT_SCHEMA_TYPE: &str = "object";

/// The remaining JSON Schema type names, which no property of a connector tool is declared
/// with but a call's own argument can BE — what a report of a type it may not carry names it
/// as.
const NUMBER_SCHEMA_TYPE: &str = "number";
/// See [`NUMBER_SCHEMA_TYPE`].
const INTEGER_SCHEMA_TYPE: &str = "integer";
/// See [`NUMBER_SCHEMA_TYPE`].
const BOOLEAN_SCHEMA_TYPE: &str = "boolean";
/// See [`NUMBER_SCHEMA_TYPE`].
const ARRAY_SCHEMA_TYPE: &str = "array";
/// See [`NUMBER_SCHEMA_TYPE`].
const NULL_SCHEMA_TYPE: &str = "null";

/// How deep a pinned value is read out of the stored document. `parameterValues` is a
/// free-form `Document` arriving as the JSON body of `CreateGatewayTarget`, whose own parser
/// bounds nesting well below this; the bound is here so this walk stays total whatever a
/// target holds.
const MAX_PINNED_DEPTH: usize = 32;

/// One member of a connector operation an agent supplies.
#[derive(Debug)]
struct Member {
    /// The member's name, as the operation's model declares it, which is both the property
    /// a call carries it in and the member the request body sends it as.
    name: &'static str,
    /// The JSON Schema type of the member's own modelled type.
    schema_type: &'static str,
    /// Whether the operation declares the member `@required`, which is what the tool's
    /// `inputSchema` requires of a call.
    required: bool,
    /// The values the member's modelled type admits, for a member whose target is an enum;
    /// empty for every other member.
    values: &'static [&'static str],
    /// The value the CONNECTOR sends for this member when neither the call nor the target's
    /// configuration sets one, for a member whose connector default differs from the one the
    /// API itself applies; `None` for every member the connector leaves to the API.
    connector_default: Option<&'static str>,
    /// The members of the member's OWN structure, for a member whose modelled type is a
    /// structure: the properties the object property advertises, each declared exactly as a
    /// top-level member is. Empty for a member whose type is a scalar.
    properties: &'static [Member],
    /// Whether the member is a parameter the TARGET configures and an agent may still tune.
    ///
    /// Such a parameter is no property of the tool's input until the target's configuration
    /// MENTIONS it, and then it is advertised carrying what that configuration gave it as its
    /// DEFAULT, which is what `parameterValues` sets a parameter to ("Parameters to set as
    /// fixed or default values when provisioning this tool",
    /// `smithy_query query=shape shape=ConnectorConfiguration`) — so a value a call carries
    /// for it stands over the target's. Every OTHER member is the agent's own until the
    /// configuration pins it, and a pin of one of those is FIXED: it leaves the schema, and a
    /// call naming it is refused rather than performed on the agent's value.
    agent_tunable: bool,
    /// The parameters this member CARRIES, by the name a `parameterOverrides` path names one
    /// of them by: a path identifies "the parameter" anywhere in the operation's input ("for
    /// example, `/numberOfResults` or `/filter`",
    /// `smithy_query query=shape shape=ConnectorParameterOverride`), and the property it
    /// exposes is the member the call carries it in. Empty for a member that carries none.
    knobs: &'static [&'static str],
}

/// The method and URI one operation of a REST service binds, as its model's `@http` trait
/// declares them.
#[derive(Debug)]
struct Http {
    /// The request method.
    method: &'static str,
    /// The URI, with each `{member}` the path label the member of that name fills.
    uri: &'static str,
}

/// One operation a connector provides as a tool.
#[derive(Debug)]
struct Operation {
    /// The operation's own shape name, which is the tool's name and the name the called
    /// service's protocol addresses it by.
    name: &'static str,
    /// The method and URI this operation binds, for a connector whose service addresses each
    /// operation by its own route ([`Called::RestJson`]); `None` for one whose protocol names
    /// the operation in a header instead.
    http: Option<Http>,
    /// The members an agent supplies, in the order the operation's model declares them.
    members: &'static [Member],
}

/// How the service behind a connector is ADDRESSED, which is what one call of it renders
/// into a request and how a failure of it is read back.
#[derive(Debug)]
enum Called {
    /// An `awsJson` service: every operation is a POST to the one endpoint, named in
    /// [`TARGET_HEADER`] under the prefix its protocol declares, carrying the whole request in
    /// the body. Its error envelope names the failed shape in the body, so a failure of it
    /// states its own type.
    AwsJson {
        /// The prefix [`TARGET_HEADER`] names an operation under.
        target_prefix: &'static str,
    },
    /// A `restJson1` service: each operation is bound to its own method and URI, the members
    /// bound to path labels travel in that URI and the rest in the body. Its error envelope
    /// names the failed shape in a response header rather than in the body, so a failure of
    /// it states no type in the document the gateway reads.
    RestJson,
}

/// One built-in connector: the service it integrates, and how that service is called.
#[derive(Debug)]
struct Connector {
    /// The `connectorId` a target names this connector by.
    id: &'static str,
    /// The connected service's SigV4 signing name, which is what routes a call of it inside
    /// this emulator, what its request is signed under, and the name a report of a failure of
    /// it carries.
    signing_name: &'static str,
    /// How that service addresses its operations.
    called: Called,
    /// The operations it provides as tools, in the order they are listed.
    operations: &'static [Operation],
}

/// A `string` member of an operation.
const fn text(name: &'static str, required: bool) -> Member {
    Member {
        name,
        schema_type: STRING_SCHEMA_TYPE,
        required,
        values: &[],
        connector_default: None,
        properties: &[],
        agent_tunable: false,
        knobs: &[],
    }
}

/// A `string` member the operation binds to a path LABEL of its URI, which is the member its
/// `{name}` segment names ([`Http::uri`]) — so its value travels in the address of the request
/// rather than in its body. A label is part of the address, so the member carrying it is
/// `@required`.
const fn label(name: &'static str) -> Member {
    Member {
        name,
        schema_type: STRING_SCHEMA_TYPE,
        required: true,
        values: &[],
        connector_default: None,
        properties: &[],
        agent_tunable: false,
        knobs: &[],
    }
}

/// A member whose modelled type is a STRUCTURE, advertised as an object property carrying
/// `properties` — the members of that structure an agent supplies.
const fn structure(
    name: &'static str,
    required: bool,
    properties: &'static [Member],
) -> Member {
    Member {
        name,
        schema_type: OBJECT_SCHEMA_TYPE,
        required,
        values: &[],
        connector_default: None,
        properties,
        agent_tunable: false,
        knobs: &[],
    }
}

/// A member whose modelled type is a structure that CONFIGURES how the call runs: the
/// target's own setting, advertised as an object property only where the target's
/// configuration mentions it ([`Member::agent_tunable`]) — by a value for the member itself or
/// by a `parameterOverrides` entry naming it or one of the `knobs` it carries.
const fn configured(
    name: &'static str,
    properties: &'static [Member],
    knobs: &'static [&'static str],
) -> Member {
    Member {
        name,
        schema_type: OBJECT_SCHEMA_TYPE,
        required: false,
        values: &[],
        connector_default: None,
        properties,
        agent_tunable: true,
        knobs,
    }
}

/// An `integer` member of an operation: a count its modelled type bounds, whose bounds the
/// called operation itself judges.
const fn count(name: &'static str) -> Member {
    Member {
        name,
        schema_type: INTEGER_SCHEMA_TYPE,
        required: false,
        values: &[],
        connector_default: None,
        properties: &[],
        agent_tunable: false,
        knobs: &[],
    }
}

/// An enum member of an operation, with the values its target admits.
const fn choice(name: &'static str, values: &'static [&'static str]) -> Member {
    Member {
        name,
        schema_type: STRING_SCHEMA_TYPE,
        required: false,
        values,
        connector_default: None,
        properties: &[],
        agent_tunable: false,
        knobs: &[],
    }
}

/// The same member with the value the CONNECTOR sends when nothing sets one, which is not
/// the value the API itself defaults to ([`Member::connector_default`]).
const fn choice_defaulting(
    name: &'static str,
    values: &'static [&'static str],
    connector_default: &'static str,
) -> Member {
    Member {
        name,
        schema_type: STRING_SCHEMA_TYPE,
        required: false,
        values,
        connector_default: Some(connector_default),
        properties: &[],
        agent_tunable: false,
        knobs: &[],
    }
}

/// `ExecutionStatus`'s full value list
/// (`smithy_query shape=ExecutionStatus` on the Step Functions model).
const EXECUTION_STATUS: &[&str] = &[
    "RUNNING",
    "SUCCEEDED",
    "FAILED",
    "TIMED_OUT",
    "ABORTED",
    "PENDING_REDRIVE",
];

/// `IncludedData`'s full value list (`smithy_query shape=IncludedData`), and the value this
/// connector sends for it when nothing else does.
///
/// The API's own default is `ALL_DATA` — a read that asks for nothing is given the
/// resource's data — but a CONNECTOR tool defaults to the minimising value: the recorded
/// tool answers the `METADATA_ONLY` projection for a call that names only the resource, and
/// reports the data fields (every one of them `@sensitive` in the model) only for an agent
/// that asked for `ALL_DATA`.
const INCLUDED_DATA: &[&str] = &["ALL_DATA", "METADATA_ONLY"];
const INCLUDED_DATA_CONNECTOR_DEFAULT: &str = "METADATA_ONLY";

/// The operations the Step Functions connector provides as tools, and the members an agent
/// supplies for each.
///
/// Every member, its type, its requirement and its value list are the operation's own
/// (`smithy_query query=operation
/// operation="StartExecution,StartSyncExecution,StopExecution,DescribeExecution,DescribeStateMachine,GetExecutionHistory,ListExecutions,SendTaskSuccess,SendTaskFailure,SendTaskHeartbeat"`
/// on the Step Functions model). What is left out is what a CALLER OF THE API supplies for
/// the mechanics of the call rather than what an agent asks for:
///
/// * the `traceHeader` a caller propagates its own trace in, and the execution `name` a
///   caller chooses — the recorded tool for a pinned `StartExecution` advertises the
///   execution's DATA beside its state machine and nothing else;
/// * the PAGINATION window a caller walks a listing with, `maxResults` and `nextToken`;
/// * the members that scope a call to a resource OTHER than the one the target configured —
///   the `mapRunArn` a listing of a Distributed Map's child executions names, and the
///   `redriveFilter` that only applies to such a listing — so the recorded `ListExecutions`
///   tool of a target pinning the state machine offers the execution STATUS alone;
/// * the ordering and inclusion switches a caller reads a history with, `reverseOrder` and
///   `includeExecutionData`;
/// * the `error` and `cause` that ANNOTATE a stop: the recorded `StopExecution` tool offers
///   the execution it stops and nothing else. A TASK REPLY is the other way round, because
///   there the reason IS what the worker reports, exactly as `output` is for the reply that
///   succeeds, so `SendTaskFailure` offers both.
///
/// What is left is each operation's `@required` members and the optional members the agent's
/// own ASK is carried in: the `input` an execution runs on, the reason a task reply reports,
/// the data projection a describe of one resource takes ([`INCLUDED_DATA`]), and the status a
/// listing selects by ([`EXECUTION_STATUS`]).
const STEP_FUNCTIONS_OPERATIONS: &[Operation] = &[
    Operation {
        name: "DescribeExecution",
        http: None,
        members: &[
            text("executionArn", true),
            choice_defaulting(
                "includedData",
                INCLUDED_DATA,
                INCLUDED_DATA_CONNECTOR_DEFAULT,
            ),
        ],
    },
    Operation {
        name: "DescribeStateMachine",
        http: None,
        members: &[
            text("stateMachineArn", true),
            choice_defaulting(
                "includedData",
                INCLUDED_DATA,
                INCLUDED_DATA_CONNECTOR_DEFAULT,
            ),
        ],
    },
    Operation {
        name: "GetExecutionHistory",
        http: None,
        // The execution whose history is asked for, and nothing else.
        members: &[text("executionArn", true)],
    },
    Operation {
        name: "ListExecutions",
        http: None,
        members: &[
            text("stateMachineArn", false),
            choice("statusFilter", EXECUTION_STATUS),
        ],
    },
    Operation {
        name: "SendTaskFailure",
        http: None,
        // The reason the task failed is what this reply REPORTS, as the output is for the
        // reply that succeeds, so the tool offers both members.
        members: &[
            text("taskToken", true),
            text("error", false),
            text("cause", false),
        ],
    },
    Operation {
        name: "SendTaskHeartbeat",
        http: None,
        members: &[text("taskToken", true)],
    },
    Operation {
        name: "SendTaskSuccess",
        http: None,
        members: &[text("taskToken", true), text("output", true)],
    },
    Operation {
        name: "StartExecution",
        http: None,
        members: &[text("stateMachineArn", true), text("input", false)],
    },
    Operation {
        name: "StartSyncExecution",
        http: None,
        // The agent supplies the execution's DATA and nothing else: the recorded tool for
        // this operation offers `input` alone, so the data projection the model declares on
        // it ([`INCLUDED_DATA`]) is not a parameter of the tool either.
        members: &[text("stateMachineArn", true), text("input", false)],
    },
    Operation {
        name: "StopExecution",
        http: None,
        // The execution to stop, and nothing else: the `error` and `cause` of the operation
        // annotate the stop rather than ask for it.
        members: &[text("executionArn", true)],
    },
];

/// The members of `KnowledgeBaseQuery` an agent supplies: the TEXT of the query
/// (`smithy_query query=shape shape=KnowledgeBaseQuery` on the Bedrock Agent Runtime model).
/// Its `type` carries the model's own `@default` of `TEXT` and its `image` is the other
/// modality a multimodal retrieval carries, neither of which a text query's tool asks for;
/// `text` itself carries a `@default` too, so the query object requires nothing.
const KNOWLEDGE_BASE_QUERY: &[Member] = &[text("text", false)];

/// The members of `KnowledgeBaseVectorSearchConfiguration` and of
/// `ManagedSearchConfiguration` — the two searches a retrieval configuration is one of — as
/// each shape declares them
/// (`smithy_query query=shape shape=KnowledgeBaseVectorSearchConfiguration,ManagedSearchConfiguration,SearchType,RerankingModelType`
/// on the Bedrock Agent Runtime model). The structures among them (`filter`, which is a
/// union of comparisons, and the reranking and implicit-filter configurations) are advertised
/// as the objects they are: what each admits is the called operation's to judge, and its
/// answer to one it does not admit is what the tool reports.
const MANAGED_SEARCH_CONFIGURATION: &[Member] = &[
    count("numberOfResults"),
    structure("filter", false, &[]),
    choice("rerankingModelType", RERANKING_MODEL_TYPE),
    structure("rerankingConfiguration", false, &[]),
];
/// `RerankingModelType`'s full value list. See [`MANAGED_SEARCH_CONFIGURATION`].
const RERANKING_MODEL_TYPE: &[&str] = &["CUSTOM", "MANAGED", "NONE"];

/// The members of `KnowledgeBaseRetrievalConfiguration` a knowledge-bases connector tool
/// advertises: the MANAGED search, which "automatically determines the best search strategy
/// based on your data store configuration"
/// (`smithy_query query=shape shape=ManagedSearchConfiguration`) — the search a PRE-BUILT
/// integration performs. The sibling `vectorSearchConfiguration` configures the index-level
/// search of a store its caller manages itself, which is no parameter of such a tool, so the
/// recorded tool of a target that configures the retrieval advertises the managed search
/// alone.
const RETRIEVAL_CONFIGURATION: &[Member] = &[structure(
    "managedSearchConfiguration",
    false,
    MANAGED_SEARCH_CONFIGURATION,
)];

/// The parameters a `KnowledgeBaseRetrievalConfiguration` carries, by the name a
/// `parameterOverrides` path names one of them by: the two search configurations it is one of
/// (`vectorSearchConfiguration`, `managedSearchConfiguration`) and the knobs they carry
/// (`smithy_query query=shape shape=KnowledgeBaseRetrievalConfiguration,KnowledgeBaseVectorSearchConfiguration,ManagedSearchConfiguration`
/// on the Bedrock Agent Runtime model), of which the model's own example of a path names two
/// ("for example, `/numberOfResults` or `/filter`").
const RETRIEVAL_CONFIGURATION_KNOBS: &[&str] = &[
    "vectorSearchConfiguration",
    "managedSearchConfiguration",
    "numberOfResults",
    "overrideSearchType",
    "filter",
    "rerankingModelType",
    "rerankingConfiguration",
    "implicitFilterConfiguration",
];

/// The operations the Bedrock knowledge-bases connector provides as tools, and the members
/// an agent supplies for each.
///
/// `Retrieve` "queries a knowledge base and retrieves information from it", and its members
/// are its own (`smithy_query query=operation operation=Retrieve` on the Bedrock Agent
/// Runtime model): the `@required` `knowledgeBaseId` it binds to a path label, the
/// `@required` `retrievalQuery` the question travels in, and the `retrievalConfiguration`
/// that decides how the search runs — the TARGET's own setting, and so a parameter advertised
/// only where the target's configuration mentions it ([`Member::agent_tunable`]). What is left
/// out is what the target configures and an agent never asks for: the
/// `guardrailConfiguration` applied to every call of the tool and the `userContext` the
/// results are filtered by, each pinned by the target's own configuration, and the `nextToken`
/// of the PAGINATION window a caller walks the results with. So the recorded tool of a target
/// pinning its knowledge base advertises the query text alone, and the one whose target also
/// configures the search advertises that configuration beside it.
const BEDROCK_KNOWLEDGE_BASES_OPERATIONS: &[Operation] = &[Operation {
    name: "Retrieve",
    http: Some(Http {
        method: "POST",
        uri: "/knowledgebases/{knowledgeBaseId}/retrieve",
    }),
    members: &[
        label("knowledgeBaseId"),
        structure("retrievalQuery", true, KNOWLEDGE_BASE_QUERY),
        // Advertised as the object the operation's own `KnowledgeBaseRetrievalConfiguration`
        // is: which search it configures and what each of them admits are that operation's to
        // judge, and its answer to a configuration it does not admit is what the tool reports.
        configured(
            "retrievalConfiguration",
            RETRIEVAL_CONFIGURATION,
            RETRIEVAL_CONFIGURATION_KNOBS,
        ),
    ],
}];

/// The built-in connectors this emulator carries, keyed by the `connectorId` a target names
/// one by.
///
/// Each is addressed as the service it integrates is:
///
/// * the Step Functions connector by SigV4 signing name and endpoint prefix `states`,
///   `awsJson1_0`, with each operation named `AWSStepFunctions.<OperationName>` in
///   [`TARGET_HEADER`];
/// * the Bedrock knowledge-bases connector — the `connectorId` the model itself gives as the
///   example of one (`smithy_query query=shape shape=ConnectorSource`) — by the signing name
///   every Bedrock-family service shares (`bedrock`), `restJson1`, with each operation at the
///   route its own model binds.
///
/// (`smithy_query query=service_info` on each connected service's model.)
const CONNECTORS: &[Connector] = &[
    Connector {
        id: "states",
        signing_name: "states",
        called: Called::AwsJson {
            target_prefix: "AWSStepFunctions",
        },
        operations: STEP_FUNCTIONS_OPERATIONS,
    },
    Connector {
        id: "bedrock-knowledge-bases",
        signing_name: "bedrock",
        called: Called::RestJson,
        operations: BEDROCK_KNOWLEDGE_BASES_OPERATIONS,
    },
];

/// The path through the request to the `name` of the per-tool configuration at `index`, as
/// the `fieldList` of a refusal names it: a caller is told WHICH entry of its own list
/// failed, not only that one did.
fn configuration_name_member(index: usize) -> String {
    format!("targetConfiguration.mcp.connector.configurations[{index}].name")
}

/// Why a per-tool configuration naming an operation outside the connector's set is refused,
/// in the `fieldList` entry the refusal carries for it.
const OPERATION_NOT_PROVIDED: &str = "names a tool the connector does not provide";

/// Why a per-tool configuration naming the tool an EARLIER entry of the same list already
/// configures is refused, in the `fieldList` entry the refusal carries for it.
const OPERATION_CONFIGURED_TWICE: &str = "names the tool an earlier entry already configures";

/// The whole sentence the refusal of a per-tool configuration that the connector does not
/// expose states, for the entry submitted under `name`.
///
/// The API reports a target configuration that fails this check by the `name` the entry was
/// submitted with and by nothing else — not by the connector, and not as a "tool" — so the
/// name, copied verbatim from the request, is the sentence's only variable part.
fn configuration_not_found_message(name: &str) -> String {
    format!("Connector target validation failed: Configuration '{name}': not found in connector.")
}

/// The whole sentence the refusal of a SECOND per-tool configuration of one tool states, for
/// the entry submitted under `name`.
///
/// The configuration list is KEYED by "the tool or operation name"
/// (`smithy_query query=shape shape=ConnectorConfiguration`), so a second entry under one name
/// is a duplicate of that key. The API reports it in the same report that a configuration
/// failed this check, naming the duplicated name — copied verbatim from the request — as the
/// sentence's only variable part, and nothing else of the request.
fn duplicate_configuration_message(name: &str) -> String {
    format!("Connector target validation failed: Duplicate configuration name '{name}'.")
}

/// The modelled validation error a rejected per-tool configuration travels in: the sentence
/// the API states for it, with the entry's own path in the `fieldList` the shape declares for
/// exactly that and `reason` saying a field failed validation.
fn rejected_configuration(
    message: String,
    index: usize,
    why: &str,
) -> crate::ops::types::ValidationException {
    crate::ops::types::ValidationException {
        message,
        reason: crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![crate::ops::types::ValidationExceptionField {
            name: configuration_name_member(index),
            message: why.to_string(),
        }]),
    }
}

/// Whether `configured` — the `name` of a per-tool configuration or of an `enabled` entry —
/// names the connector tool `operation`: the name is matched as it was submitted, so a
/// spelling the connector does not provide (a differing case among them) names no tool of it.
fn names_tool(configured: &str, operation: &str) -> bool {
    configured == operation
}

/// The modelled validation error for a target backed by a built-in connector whose per-tool
/// configurations cannot BE one connector's configuration list, and `None` for a list that
/// can.
///
/// Two rules, both decided from the submitted list alone:
///
/// * A per-tool configuration is what a tool is "provisioned" with, so an entry naming an
///   operation outside the connector's own set asks for a tool the connector could never
///   serve: RECORDED, such a create is refused where the configuration is submitted rather
///   than stored, so the defect does not surface only when an agent calls a tool that is not
///   there. A `connectorId` naming no connector this emulator carries is judged on nothing
///   here — which operations it provides is not known — so such a configuration keeps every
///   name it states, exactly as [`projected_tools`] leaves it.
/// * `configurations` is "a list of per-tool configurations" each naming "the tool or
///   operation name" (`smithy_query query=shape
///   shape=ConnectorTargetConfiguration,ConnectorConfiguration`), so the list is KEYED by
///   that name: one tool has one configuration, and a second entry under a name an earlier
///   entry already carries leaves what that tool is provisioned with — its pinned parameters,
///   its description, what it exposes — ambiguous. RECORDED, such a configuration is refused
///   too, and the ambiguity is judged whichever connector the target names, because it is a
///   property of the list rather than of the connector's operation set.
///
/// The entries are walked IN ORDER and the first that fails either rule is the refusal's
/// subject: `configurations` carries no modelled length
/// (`smithy_query query=shape shape=ConnectorConfigurations`), so one request's refusal
/// states one subject whatever a caller submits. The sentence is the one the API states for
/// the check that failed ([`configuration_not_found_message`],
/// [`duplicate_configuration_message`]): the rejected entry is identified by the `name` it
/// was submitted with and by nothing else.
pub(crate) fn connector_configuration_refusal(
    configuration: &crate::ops::types::TargetConfiguration,
) -> Option<crate::ops::types::ValidationException> {
    let crate::ops::types::TargetConfiguration::Mcp(
        crate::ops::types::McpTargetConfiguration::Connector(wired),
    ) = configuration
    else {
        return None;
    };
    let connector = CONNECTORS
        .iter()
        .find(|connector| connector.id == wired.source.connector_id);
    // The names already configured, compared exactly as [`names_tool`] compares one: a
    // spelling that names a different tool of the connector configures a different tool here
    // too. They are held in an ORDERED SET, so one entry is judged against every earlier name
    // without rescanning them: the list's length is the caller's to choose, and the walk below
    // stays linear in it (one ordered insert per entry) rather than growing with its square.
    let mut configured_tools: ::std::collections::BTreeSet<&str> =
        ::std::collections::BTreeSet::new();
    for (index, named) in wired
        .configurations
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .enumerate()
    {
        if let Some(connector) = connector {
            if !connector
                .operations
                .iter()
                .any(|operation| names_tool(&named.name, operation.name))
            {
                return Some(rejected_configuration(
                    configuration_not_found_message(&named.name),
                    index,
                    OPERATION_NOT_PROVIDED,
                ));
            }
        }
        if !configured_tools.insert(named.name.as_str()) {
            return Some(rejected_configuration(
                duplicate_configuration_message(&named.name),
                index,
                OPERATION_CONFIGURED_TWICE,
            ));
        }
    }
    None
}

/// One tool a connector target contributes to its gateway's MCP surface.
#[derive(Debug)]
pub(super) struct ConnectorTool {
    /// `<targetName>___<OperationName>`, the name the gateway reports and a caller calls.
    pub(super) qualified_name: String,
    /// The agent-facing description the target's configuration states for this tool; absent
    /// for one it describes nowhere.
    pub(super) description: Option<String>,
    /// The connector the tool belongs to, which is how its call is addressed.
    connector: &'static Connector,
    /// The operation the tool calls.
    operation: &'static Operation,
    /// The members the tool ADVERTISES: the operation's agent-supplied ones the
    /// configuration neither pins nor hides, each with the description the configuration
    /// states for it.
    advertised: Vec<Advertised>,
    /// The values the configuration fixes for this tool, sent as it fixed them.
    pinned: Map<String, Value>,
}

/// One member a tool advertises as a property of its input.
#[derive(Debug)]
struct Advertised {
    member: &'static Member,
    /// The JSON Schema the tool publishes for this property: the member's own type, with the
    /// description the configuration states for it and, where the configuration exposes only
    /// some of the parameters the member carries, only those
    /// ([`advertised_schema`]).
    schema: Value,
}

impl ConnectorTool {
    /// The tool's `inputSchema`: one property per advertised member, typed as the
    /// operation's model types it and carrying the values its type admits, with the
    /// required ones listed in the order the operation declares them.
    pub(super) fn input_schema(&self) -> Value {
        let mut properties = Map::new();
        for advertised in &self.advertised {
            properties.insert(
                advertised.member.name.to_string(),
                advertised.schema.clone(),
            );
        }
        let required: Vec<&str> = self
            .advertised
            .iter()
            .filter(|advertised| advertised.member.required)
            .map(|advertised| advertised.member.name)
            .collect();
        json!({
            "type": OBJECT_SCHEMA_TYPE,
            "properties": Value::Object(properties),
            "required": required,
        })
    }

    /// The members `arguments` leaves out of the ones this tool's schema REQUIRES, in the
    /// order the schema declares them.
    pub(super) fn missing_required(&self, arguments: &Value) -> Vec<String> {
        let carried = arguments.as_object();
        self.advertised
            .iter()
            .filter(|advertised| advertised.member.required)
            .filter(|advertised| {
                carried.is_none_or(|carried| !carried.contains_key(advertised.member.name))
            })
            .map(|advertised| advertised.member.name.to_string())
            .collect()
    }

    /// The PINNED parameters `arguments` tries to set, by the member name of each, in the
    /// order the operation declares its members.
    ///
    /// A FIXED value is the target's, not the agent's, so it is no property of the tool's
    /// input ([`projected_tools`]) and a call naming one is a call the gateway will not
    /// perform. A parameter the tool ADVERTISES is not one of those: the configuration gave it
    /// its default, and a call carrying its own value for it is the call that property was
    /// published for. A pin the connector's own model knows no member for is a fixed value
    /// just the same, so it is reported too, after the modelled ones and in name order.
    pub(super) fn pinned_parameters_set_by(&self, arguments: &Value) -> Vec<String> {
        let Some(carried) = arguments.as_object() else {
            return Vec::new();
        };
        let modelled = |name: &str| self.operation.members.iter().any(|m| m.name == name);
        let advertised = |name: &str| {
            self.advertised
                .iter()
                .any(|advertised| advertised.member.name == name)
        };
        let mut named: Vec<&str> = self
            .operation
            .members
            .iter()
            .map(|member| member.name)
            .filter(|name| {
                self.pinned.contains_key(*name)
                    && carried.contains_key(*name)
                    && !advertised(name)
            })
            .collect();
        let mut unmodelled: Vec<&str> = self
            .pinned
            .keys()
            .map(String::as_str)
            .filter(|name| carried.contains_key(*name) && !modelled(name))
            .collect();
        unmodelled.sort_unstable();
        named.extend(unmodelled);
        named.into_iter().map(str::to_string).collect()
    }

    /// What `arguments` carries that the properties this tool ADVERTISES do not admit, one
    /// report per offending property, in the order the schema declares them.
    ///
    /// Each property is checked against the very constraints [`Self::input_schema`]
    /// published for it: the JSON Schema type of the member's own modelled type, for a
    /// member whose target is an enum the values that type admits, and for one whose target
    /// is a structure the same checks over the properties that structure advertises, each
    /// reported under the path the schema declares it at. A member the tool does
    /// not advertise constrains nothing here, because no call carries it to the service
    /// ([`Self::call`]).
    pub(super) fn schema_violations(&self, arguments: &Value) -> Vec<String> {
        let Some(carried) = arguments.as_object() else {
            return Vec::new();
        };
        let mut violations = Vec::new();
        for advertised in &self.advertised {
            member_violations(advertised.member, advertised.member.name, carried, &mut violations);
        }
        violations
    }

    /// The call a `tools/call` carrying `arguments` makes: the operation this tool names,
    /// with the advertised members the call carried, then the values the configuration gave,
    /// and then the connector's own default for a member none of them set — so a FIXED value
    /// is sent whatever the call said about it, the DEFAULT of an advertised parameter is sent
    /// only where the call set nothing, and a member the tool does not advertise is not sent
    /// at all.
    pub(super) fn call(&self, arguments: &Value) -> ConnectorCall {
        let carried = arguments.as_object();
        let mut body = Map::new();
        for advertised in &self.advertised {
            if let Some(value) = carried.and_then(|carried| carried.get(advertised.member.name)) {
                body.insert(advertised.member.name.to_string(), value.clone());
            }
        }
        for (name, value) in &self.pinned {
            // A value the call carried is already in the body, and it is there only for a
            // parameter the tool advertised, whose configured value is that property's
            // default; everything else the configuration states is sent as it fixed it.
            if !body.contains_key(name) {
                body.insert(name.clone(), value.clone());
            }
        }
        // The connector's own defaults close the request: a member whose connector default
        // differs from the API's is sent as the CONNECTOR sends it unless the call or the
        // target's configuration said otherwise.
        for member in self.operation.members {
            if let Some(default) = member.connector_default {
                if !body.contains_key(member.name) {
                    body.insert(member.name.to_string(), json!(default));
                }
            }
        }
        ConnectorCall {
            connector: self.connector,
            operation: self.operation,
            body: Value::Object(body),
        }
    }
}

/// The JSON Schema one advertised member is published as: its modelled type, the values that
/// type admits for an enum, and — for a member whose type is a structure — the properties of
/// that structure with the required ones listed, exactly as a tool's own input object is
/// published.
fn member_schema(member: &Member) -> Value {
    let mut property = Map::new();
    property.insert("type".to_string(), json!(member.schema_type));
    if !member.values.is_empty() {
        property.insert("enum".to_string(), json!(member.values));
    }
    if !member.properties.is_empty() {
        let mut properties = Map::new();
        for nested in member.properties {
            properties.insert(nested.name.to_string(), member_schema(nested));
        }
        property.insert("properties".to_string(), Value::Object(properties));
        let required: Vec<&str> = member
            .properties
            .iter()
            .filter(|nested| nested.required)
            .map(|nested| nested.name)
            .collect();
        // Published only for a structure that requires one of its members: a structure every
        // member of which carries a default requires nothing of a call.
        if !required.is_empty() {
            property.insert("required".to_string(), json!(required));
        }
    }
    Value::Object(property)
}

/// What `carried` holds for the member `member`, published at `path`, that the property
/// advertised for it does not admit, appended to `violations` in the order the schema
/// declares its properties.
fn member_violations(
    member: &Member,
    path: &str,
    carried: &Map<String, Value>,
    violations: &mut Vec<String>,
) {
    let Some(value) = carried.get(member.name) else {
        return;
    };
    if !of_schema_type(member.schema_type, value) {
        violations.push(super::type_validation_failed(
            path,
            schema_type_of(value),
            member.schema_type,
        ));
        return;
    }
    if !member.values.is_empty()
        && value
            .as_str()
            .is_none_or(|carried| !member.values.contains(&carried))
    {
        violations.push(super::enum_validation_failed(path, member.values));
        return;
    }
    // A structure's own properties are checked on the same terms, so an object a call nests
    // is held against what the tool published for it rather than passed on unread.
    let Some(nested_values) = value.as_object() else {
        return;
    };
    for nested in member.properties {
        if nested.required && !nested_values.contains_key(nested.name) {
            violations.push(super::missing_required_fields_report(&[format!(
                "{path}.{}",
                nested.name
            )]));
            continue;
        }
        member_violations(
            nested,
            &format!("{path}.{}", nested.name),
            nested_values,
            violations,
        );
    }
}

/// Whether `value` is of the JSON Schema type `schema_type`, as the property advertising
/// that type admits it.
fn of_schema_type(schema_type: &str, value: &Value) -> bool {
    match schema_type {
        STRING_SCHEMA_TYPE => value.is_string(),
        OBJECT_SCHEMA_TYPE => value.is_object(),
        INTEGER_SCHEMA_TYPE => is_integer(value),
        // Every other property a connector tool advertises is a string, an object or an
        // integer one; a type outside those constrains nothing here.
        _ => true,
    }
}

/// The JSON Schema type `value` IS, which is what a report of a type a property may not
/// carry names it as.
fn schema_type_of(value: &Value) -> &'static str {
    match value {
        Value::Null => NULL_SCHEMA_TYPE,
        Value::Bool(_) => BOOLEAN_SCHEMA_TYPE,
        Value::Number(_) if is_integer(value) => INTEGER_SCHEMA_TYPE,
        Value::Number(_) => NUMBER_SCHEMA_TYPE,
        Value::String(_) => STRING_SCHEMA_TYPE,
        Value::Array(_) => ARRAY_SCHEMA_TYPE,
        Value::Object(_) => OBJECT_SCHEMA_TYPE,
    }
}

/// Whether `value` is a number JSON Schema reads as an `integer`.
fn is_integer(value: &Value) -> bool {
    value.is_i64() || value.is_u64() || value.as_f64().is_some_and(|number| number.fract() == 0.0)
}

/// The ONE request a `tools/call` on a connector tool makes.
#[derive(Debug, Clone)]
pub(super) struct ConnectorCall {
    /// The connector the call is of, which decides how the request is signed, which service
    /// of this emulator it is therefore routed to, and how its protocol names an operation.
    connector: &'static Connector,
    /// The operation it calls, which names it to the called service's protocol and binds the
    /// route a REST service serves it at.
    operation: &'static Operation,
    /// The request body: the members the call carried and the values the target pins.
    body: Value,
}

impl ConnectorCall {
    /// The service this call is made at, named as AWS names it in a request's credential
    /// scope and in its ARNs — which is the name a report of a failure of it carries.
    pub(super) fn service(&self) -> &'static str {
        self.connector.signing_name
    }

    /// The operation this call is of.
    pub(super) fn operation(&self) -> &'static str {
        self.operation.name
    }

    /// Whether a failure of the called service names the failed shape in the BODY it answers
    /// with, which is the document a gateway reads a dependency's failure out of
    /// ([`Called`]).
    pub(super) fn names_error_type_in_body(&self) -> bool {
        matches!(self.connector.called, Called::AwsJson { .. })
    }

    /// What [`TARGET_HEADER`] names: the operation, under its protocol's prefix, for a
    /// service whose protocol names the operation there.
    fn target(&self) -> Option<String> {
        match self.connector.called {
            Called::AwsJson { target_prefix } => {
                Some(format!("{target_prefix}.{}", self.operation.name))
            }
            Called::RestJson => None,
        }
    }

    /// The request this call renders at the emulator endpoint `endpoint`: the method, the
    /// address and the body the called service's own protocol puts the call in.
    ///
    /// `Err` carries what could not be rendered, which is reported as a call nothing
    /// answered: an operation of a REST service whose URI this connector does not bind, and a
    /// path LABEL nothing filled — a label is part of the address, so a call that names no
    /// value for one addresses nothing. A label that IS filled travels percent-encoded, under
    /// the one set this tree encodes a supplied path value away from
    /// ([`super::rest_api_stage::PATH_VALUE`]), so no value a configuration or a call carries
    /// can move the request out of the segment it fills.
    fn rendered(&self, endpoint: &str) -> Result<Rendered, String> {
        let endpoint = endpoint.trim_end_matches('/');
        let Called::RestJson = self.connector.called else {
            return Ok(Rendered {
                method: "POST",
                uri: format!("{endpoint}/"),
                target: self.target(),
                body: self.body.to_string().into_bytes(),
            });
        };
        let Some(http) = &self.operation.http else {
            return Err(format!("{} binds no route", self.operation.name));
        };
        let mut body = match &self.body {
            Value::Object(members) => members.clone(),
            _ => Map::new(),
        };
        let mut path = String::new();
        for segment in http.uri.split('/').skip(1) {
            path.push('/');
            let Some(member) = segment
                .strip_prefix('{')
                .and_then(|label| label.strip_suffix('}'))
            else {
                path.push_str(segment);
                continue;
            };
            // A label travels in the ADDRESS, so it leaves the body.
            let value = body.remove(member).unwrap_or(Value::Null);
            let value = value.as_str().unwrap_or_default();
            if value.is_empty() {
                return Err(format!(
                    "no value fills the path label {member} of {}",
                    self.operation.name
                ));
            }
            path.push_str(&super::rest_api_stage::encoded(
                value,
                super::rest_api_stage::PATH_VALUE,
            ));
        }
        Ok(Rendered {
            method: http.method,
            uri: format!("{endpoint}{path}"),
            target: None,
            body: Value::Object(body).to_string().into_bytes(),
        })
    }
}

/// ONE call as the request it is made as.
#[derive(Debug)]
struct Rendered {
    method: &'static str,
    uri: String,
    /// What [`TARGET_HEADER`] carries, for a protocol that names the operation there.
    target: Option<String>,
    body: Vec<u8>,
}

/// The tools the target `target_name` contributes, for a target backed by a connector.
///
/// Empty for a configuration naming a connector this emulator does not carry, and for one
/// whose selection names no operation of it.
pub(super) fn projected_tools(
    target_name: &str,
    configuration: &ConnectorTargetConfiguration,
) -> Vec<ConnectorTool> {
    let Some(connector) = CONNECTORS
        .iter()
        .find(|connector| connector.id == configuration.source.connector_id)
    else {
        return Vec::new();
    };
    let configurations = configuration.configurations.as_deref().unwrap_or(&[]);
    let enabled = configuration.enabled.as_deref().unwrap_or(&[]);
    let mut tools = Vec::new();
    for operation in connector.operations {
        if !selects(enabled, configurations, operation.name) {
            continue;
        }
        let configured = configurations
            .iter()
            .find(|configured| names_tool(&configured.name, operation.name));
        let pinned = configured
            .and_then(|configured| configured.parameter_values.as_ref())
            .map(pinned_values)
            .unwrap_or_default();
        let overrides = configured
            .and_then(|configured| configured.parameter_overrides.as_deref())
            .unwrap_or(&[]);
        let advertised = operation
            .members
            .iter()
            .filter_map(|member| {
                // The entries that name this member or a parameter it carries: what the
                // configuration exposes of it, and what it states about each.
                let touching: Vec<&crate::ops::types::ConnectorParameterOverride> = overrides
                    .iter()
                    .filter(|over| names_parameter(&over.path, member))
                    .collect();
                // "Parameters to expose to the agent at runtime": one the configuration
                // states is not visible is not a property of the tool's input, and one it
                // names is exposed as a property even where the configuration gave it a
                // value — which is then that property's default.
                if touching.iter().any(|over| over.visible == Some(false)) {
                    return None;
                }
                let exposed = !touching.is_empty();
                let configured = pinned.contains_key(member.name);
                let advertise = if member.agent_tunable {
                    // The target's own setting is a property only where the target states
                    // one, and then it is the default a call may replace.
                    configured || exposed
                } else {
                    // Every other member is the agent's own until the configuration FIXES
                    // it, which takes it out of the tool's input.
                    !configured || exposed
                };
                if !advertise {
                    return None;
                }
                Some(Advertised {
                    member,
                    schema: advertised_schema(member, &touching),
                })
            })
            .collect();
        tools.push(ConnectorTool {
            qualified_name: crate::state::qualified_tool_name(target_name, operation.name),
            description: configured.and_then(|configured| configured.description.clone()),
            connector,
            operation,
            advertised,
            pinned,
        });
    }
    tools
}

/// Whether the target's configuration selects the operation `name` of its connector: the
/// `enabled` list where it names any, else the operations `configurations` provisions where
/// it provisions any, else every operation the connector provides.
fn selects(
    enabled: &[String],
    configurations: &[crate::ops::types::ConnectorConfiguration],
    name: &str,
) -> bool {
    if !enabled.is_empty() {
        return enabled.iter().any(|tool| names_tool(tool, name));
    }
    if !configurations.is_empty() {
        return configurations
            .iter()
            .any(|configured| names_tool(&configured.name, name));
    }
    true
}

/// Whether a `parameterOverrides` path names the member `member`: "a JSON Pointer path
/// identifying the parameter", which is the member itself, a parameter inside it, or one of
/// the [`Member::knobs`] it carries ("for example, `/numberOfResults` or `/filter`") — in
/// every case the property a call sets that parameter in.
fn names_parameter(path: &str, member: &Member) -> bool {
    path_segments(path)
        .first()
        .is_some_and(|first| *first == member.name || member.knobs.contains(first))
}

/// The segments a `parameterOverrides` path names, with the pointer forms a path may be
/// written in stripped.
fn path_segments(path: &str) -> Vec<&str> {
    path.trim_start_matches("$.")
        .trim_start_matches('/')
        .trim_start_matches('.')
        .split(['/', '.'])
        .filter(|segment| !segment.is_empty())
        .collect()
}

/// The JSON Schema a tool publishes for the property `member`, given the
/// `parameterOverrides` entries that name it or a parameter inside it.
///
/// An entry that names the member ITSELF exposes everything it carries, and its description
/// is the property's. An entry that names a parameter INSIDE it exposes that parameter alone:
/// the property then carries only the parameters on the way down to the ones the
/// configuration exposed, each with the description the entry states for it — so an agent is
/// offered exactly the knobs the target meant to offer and none of the rest.
fn advertised_schema(
    member: &'static Member,
    touching: &[&crate::ops::types::ConnectorParameterOverride],
) -> Value {
    let mut whole = touching.is_empty();
    let mut named: Vec<(&str, Option<&str>)> = Vec::new();
    let mut stated: Option<&str> = None;
    for over in touching {
        let segments = path_segments(&over.path);
        let inside = match segments.first() {
            Some(first) if *first == member.name => &segments[1..],
            _ => &segments[..],
        };
        match inside.last() {
            None => {
                whole = true;
                stated = over.description.as_deref();
            }
            Some(leaf) => named.push((leaf, over.description.as_deref())),
        }
    }
    let mut schema = member_schema(member);
    if let Some(property) = schema.as_object_mut() {
        if !whole {
            match pruned_properties(member.properties, &named) {
                Some(pruned) => {
                    property.insert("properties".to_string(), Value::Object(pruned));
                    // A property carrying only some of the parameters its type declares
                    // requires none of the ones it no longer carries.
                    property.remove("required");
                }
                // The configuration exposed a parameter this member does not carry, so
                // nothing of it is published beyond the member itself.
                None => {
                    property.remove("properties");
                    property.remove("required");
                }
            }
        }
        if let Some(description) = stated {
            property.insert("description".to_string(), json!(description));
        }
    }
    schema
}

/// The properties of `members` the configuration exposed: each parameter `named` carries,
/// with the description stated for it, under the properties on the way down to it. `None`
/// where none of them leads to one.
fn pruned_properties(
    members: &'static [Member],
    named: &[(&str, Option<&str>)],
) -> Option<Map<String, Value>> {
    let mut properties = Map::new();
    for member in members {
        if let Some((_, description)) = named.iter().find(|(name, _)| *name == member.name) {
            let mut schema = member_schema(member);
            if let (Some(property), Some(description)) = (schema.as_object_mut(), description) {
                property.insert("description".to_string(), json!(description));
            }
            properties.insert(member.name.to_string(), schema);
            continue;
        }
        if let Some(nested) = pruned_properties(member.properties, named) {
            let mut schema = member_schema(member);
            if let Some(property) = schema.as_object_mut() {
                property.insert("properties".to_string(), Value::Object(nested));
                property.remove("required");
            }
            properties.insert(member.name.to_string(), schema);
        }
    }
    (!properties.is_empty()).then_some(properties)
}

/// The values a tool's configuration pins, as the JSON they are sent as.
///
/// `parameterValues` is a free-form document, so a pin is read as the value it holds; a
/// document that is not an object pins nothing, because a pin is a member of the request.
fn pinned_values(values: &Document) -> Map<String, Value> {
    match pinned_json(values, 0) {
        Value::Object(members) => members,
        _ => Map::new(),
    }
}

/// One stored document as the JSON it is sent as. The walk stops at [`MAX_PINNED_DEPTH`],
/// past which a branch becomes a null, so a deeply nested document cannot grow the stack.
fn pinned_json(document: &Document, depth: usize) -> Value {
    if depth > MAX_PINNED_DEPTH {
        return Value::Null;
    }
    match document {
        Document::Object(members) => Value::Object(
            members
                .iter()
                .map(|(name, member)| (name.clone(), pinned_json(member, depth + 1)))
                .collect(),
        ),
        Document::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| pinned_json(item, depth + 1))
                .collect(),
        ),
        Document::Number(Number::PosInt(value)) => Value::from(*value),
        Document::Number(Number::NegInt(value)) => Value::from(*value),
        Document::Number(Number::Float(value)) => {
            ::serde_json::Number::from_f64(*value).map_or(Value::Null, Value::Number)
        }
        Document::String(value) => Value::String(value.clone()),
        Document::Bool(value) => Value::Bool(*value),
        Document::Null => Value::Null,
    }
}

/// Make the call `call` describes at the connected service, as a session of `role_arn`, and
/// report what that service answered.
///
/// The request is the one the CALLED service's own protocol puts the call in
/// ([`ConnectorCall::rendered`]): one addressed at this emulator's own endpoint, so it is
/// carried over the in-process transport into this same process and no address a request body
/// names is reached over the network.
pub(super) async fn invoke<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    region: &str,
    role_arn: &str,
    call: &ConnectorCall,
) -> super::role_signed_call::Answer {
    let rendered = match call.rendered(ctx.endpoint().as_str()) {
        Ok(rendered) => rendered,
        Err(detail) => {
            return super::role_signed_call::Answer::Unreached(format!(
                "the call does not render a request ({detail})"
            ))
        }
    };
    let content_type = match rendered.target {
        // An `awsJson` request travels under the media type its protocol declares; a REST
        // one under the JSON media type its own body is.
        Some(_) => AWS_JSON_1_0_CONTENT_TYPE,
        None => super::JSON_CONTENT_TYPE,
    };
    let mut builder = ::http::Request::builder()
        .method(rendered.method)
        .uri(rendered.uri)
        .header(::http::header::CONTENT_TYPE, content_type);
    if let Some(target) = &rendered.target {
        builder = builder.header(TARGET_HEADER, target);
    }
    let request = builder.body(rendered.body);
    let request = match request {
        Ok(request) => request,
        Err(error) => {
            return super::role_signed_call::Answer::Unreached(format!(
                "the call does not render a request ({error})"
            ))
        }
    };
    super::role_signed_call::send(
        engine,
        ctx,
        call.service(),
        region,
        role_arn,
        request,
        super::role_signed_call::CALL_TIMEOUT,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{ConnectorConfiguration, ConnectorParameterOverride, ConnectorSource};

    /// A connector configuration naming `connector_id`, enabling `enabled` and carrying
    /// `configurations`.
    fn configuration(
        connector_id: &str,
        enabled: Option<Vec<&str>>,
        configurations: Option<Vec<ConnectorConfiguration>>,
    ) -> ConnectorTargetConfiguration {
        ConnectorTargetConfiguration {
            source: ConnectorSource {
                connector_id: connector_id.to_string(),
                version: None,
            },
            enabled: enabled
                .map(|tools| tools.into_iter().map(ToString::to_string).collect()),
            configurations,
        }
    }

    /// One per-tool configuration of `name`, pinning `parameter_values`.
    fn configured(name: &str, parameter_values: Option<Value>) -> ConnectorConfiguration {
        ConnectorConfiguration {
            name: name.to_string(),
            description: None,
            parameter_values: parameter_values.map(|values| document_of(&values)),
            parameter_overrides: None,
        }
    }

    /// One JSON value as the stored document a pin arrives as.
    fn document_of(value: &Value) -> Document {
        match value {
            Value::Null => Document::Null,
            Value::Bool(flag) => Document::Bool(*flag),
            Value::Number(number) => Document::Number(Number::Float(
                number.as_f64().unwrap_or_default(),
            )),
            Value::String(text) => Document::String(text.clone()),
            Value::Array(items) => Document::Array(items.iter().map(document_of).collect()),
            Value::Object(members) => Document::Object(
                members
                    .iter()
                    .map(|(name, member)| (name.clone(), document_of(member)))
                    .collect(),
            ),
        }
    }

    /// The tool names a configuration contributes, in the order they are listed.
    fn names(configuration: &ConnectorTargetConfiguration) -> Vec<String> {
        projected_tools("wf", configuration)
            .into_iter()
            .map(|tool| tool.qualified_name)
            .collect()
    }

    /// RULE: the tools of a connector target are the operations its configuration selects —
    /// `enabled` where it names any, else the operations `configurations` provisions, else
    /// every operation the connector provides — and a name outside the connector's own
    /// operation set selects nothing.
    #[test]
    fn a_connector_target_contributes_the_operations_its_configuration_selects() {
        let every: Vec<String> = STEP_FUNCTIONS_OPERATIONS
            .iter()
            .map(|operation| format!("wf___{}", operation.name))
            .collect();
        // The rows differ along which member states the selection, how many operations it
        // names, and whether the names are ones the connector provides.
        let rows: Vec<(&str, ConnectorTargetConfiguration, Vec<String>)> = vec![
            (
                "neither member, so every operation",
                configuration("states", None, None),
                every.clone(),
            ),
            (
                "an empty enabled list, so every operation",
                configuration("states", Some(Vec::new()), None),
                every.clone(),
            ),
            (
                "one enabled tool",
                configuration("states", Some(vec!["StartExecution"]), None),
                vec!["wf___StartExecution".to_string()],
            ),
            (
                "two enabled tools, listed in the connector's order",
                configuration(
                    "states",
                    Some(vec!["SendTaskSuccess", "StartExecution"]),
                    None,
                ),
                vec![
                    "wf___SendTaskSuccess".to_string(),
                    "wf___StartExecution".to_string(),
                ],
            ),
            (
                "an enabled tool the connector does not provide",
                configuration("states", Some(vec!["UpdateStateMachine"]), None),
                Vec::new(),
            ),
            (
                "the operations the configurations provision",
                configuration(
                    "states",
                    None,
                    Some(vec![
                        configured("StartExecution", None),
                        configured("SendTaskSuccess", None),
                    ]),
                ),
                vec![
                    "wf___SendTaskSuccess".to_string(),
                    "wf___StartExecution".to_string(),
                ],
            ),
            (
                "enabled beside a configuration, where enabled decides",
                configuration(
                    "states",
                    Some(vec!["DescribeExecution"]),
                    Some(vec![configured("StartExecution", None)]),
                ),
                vec!["wf___DescribeExecution".to_string()],
            ),
            (
                "a connector whose tools are a REST service's operations",
                configuration("bedrock-knowledge-bases", None, None),
                vec!["wf___Retrieve".to_string()],
            ),
            (
                "a connector this emulator does not carry",
                configuration("salesforce", None, None),
                Vec::new(),
            ),
        ];
        for (case, configuration, expected) in rows {
            let actual = names(&configuration);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a tool's schema is its operation's agent-supplied members, typed and
    /// constrained as the operation declares them, minus the ones the configuration pins;
    /// and a call sends the advertised members it carried plus every pinned value, the pin
    /// winning over an argument naming it.
    #[test]
    fn a_pinned_member_leaves_the_schema_and_is_sent_as_the_configuration_fixed_it() {
        let pinned = configuration(
            "states",
            None,
            Some(vec![configured(
                "StartExecution",
                Some(json!({"stateMachineArn": "arn:aws:states:us-west-2:111122223333:stateMachine:pinned"})),
            )]),
        );
        let tools = projected_tools("wf", &pinned);
        let [tool] = tools.as_slice() else {
            panic!("case \"a pinned StartExecution\": expected one tool, got {tools:?}")
        };
        assert_eq!(
            tool.input_schema(),
            json!({
                "type": "object",
                "properties": {"input": {"type": "string"}},
                "required": [],
            }),
            "case \"a pinned StartExecution\": got {}",
            tool.input_schema()
        );

        // (case, the arguments, the body the call sends)
        let rows: Vec<(&str, Value, Value)> = vec![
            (
                "the advertised member",
                json!({"input": "{}"}),
                json!({
                    "input": "{}",
                    "stateMachineArn":
                        "arn:aws:states:us-west-2:111122223333:stateMachine:pinned",
                }),
            ),
            (
                "no arguments at all, which still carries the pin",
                json!({}),
                json!({
                    "stateMachineArn":
                        "arn:aws:states:us-west-2:111122223333:stateMachine:pinned",
                }),
            ),
            (
                "an argument naming the pinned member, which does not override it",
                json!({"stateMachineArn": "arn:aws:states:us-west-2:111122223333:stateMachine:agent"}),
                json!({
                    "stateMachineArn":
                        "arn:aws:states:us-west-2:111122223333:stateMachine:pinned",
                }),
            ),
            (
                "an argument naming no member of the operation, which is not sent",
                json!({"input": "{}", "nonsense": 1}),
                json!({
                    "input": "{}",
                    "stateMachineArn":
                        "arn:aws:states:us-west-2:111122223333:stateMachine:pinned",
                }),
            ),
        ];
        for (case, arguments, expected) in rows {
            let call = tool.call(&arguments);
            assert_eq!(
                call.body, expected,
                "case {case:?}: expected the body {expected}, got {}",
                call.body
            );
            assert_eq!(
                call.target(),
                Some("AWSStepFunctions.StartExecution".to_string()),
                "case {case:?}: expected the operation to be named as its protocol names \
                 it, got {:?}",
                call.target()
            );
        }
    }

    /// RULE: a required member the call leaves out is reported, and an enum member carries
    /// the values its modelled type admits.
    #[test]
    fn a_tool_requires_the_members_its_operation_requires() {
        let tools = projected_tools(
            "wf",
            &configuration(
                "states",
                Some(vec!["SendTaskSuccess", "DescribeExecution", "ListExecutions"]),
                None,
            ),
        );
        let tool = |name: &str| -> &ConnectorTool {
            tools
                .iter()
                .find(|tool| tool.qualified_name == format!("wf___{name}"))
                .unwrap_or_else(|| panic!("expected a {name} tool, got {tools:?}"))
        };
        // (case, the tool, the arguments, the missing required members)
        let rows: Vec<(&str, &str, Value, Vec<&str>)> = vec![
            (
                "both required members carried",
                "SendTaskSuccess",
                json!({"taskToken": "t", "output": "{}"}),
                Vec::new(),
            ),
            (
                "one of two carried",
                "SendTaskSuccess",
                json!({"taskToken": "t"}),
                vec!["output"],
            ),
            (
                "neither carried, reported in the declared order",
                "SendTaskSuccess",
                json!({}),
                vec!["taskToken", "output"],
            ),
            (
                "an operation whose only required member is carried",
                "DescribeExecution",
                json!({"executionArn": "arn"}),
                Vec::new(),
            ),
            (
                "an operation that requires nothing",
                "ListExecutions",
                json!({}),
                Vec::new(),
            ),
        ];
        for (case, name, arguments, expected) in rows {
            let actual = tool(name).missing_required(&arguments);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
        assert_eq!(
            tool("DescribeExecution").input_schema()["required"],
            json!(["executionArn"]),
            "case \"DescribeExecution's required members\": got {}",
            tool("DescribeExecution").input_schema()
        );
        assert_eq!(
            tool("ListExecutions").input_schema()["properties"]["statusFilter"]["enum"],
            json!(EXECUTION_STATUS),
            "case \"an enum member's values\": got {}",
            tool("ListExecutions").input_schema()
        );
    }

    /// RULE: a parameter the configuration states is not visible is no property of the
    /// tool's input, and one it describes carries that description.
    #[test]
    fn a_parameter_override_describes_or_hides_the_member_it_names() {
        let mut configured = configured("ListExecutions", None);
        configured.parameter_overrides = Some(vec![
            ConnectorParameterOverride {
                path: "$.statusFilter".to_string(),
                description: Some("which executions to list".to_string()),
                visible: Some(true),
            },
            ConnectorParameterOverride {
                path: "stateMachineArn".to_string(),
                description: None,
                visible: Some(false),
            },
        ]);
        let tools = projected_tools("wf", &configuration("states", None, Some(vec![configured])));
        let [tool] = tools.as_slice() else {
            panic!("case \"one configured operation\": expected one tool, got {tools:?}")
        };
        let schema = tool.input_schema();
        assert_eq!(
            schema["properties"]["statusFilter"]["description"],
            json!("which executions to list"),
            "case \"a described parameter\": got {schema}"
        );
        assert!(
            schema["properties"].get("stateMachineArn").is_none(),
            "case \"a parameter stated invisible\": expected no property for it, got {schema}"
        );
    }

    /// RULE: a tool of a connector whose service addresses each operation by its own route
    /// renders its call as that route — the members the operation binds to path labels in the
    /// address, the rest in the body — and a member whose modelled type is a structure is
    /// advertised as an object property carrying that structure's own members.
    ///
    /// The rows span what the knowledge-base connector's tool is configured with: the
    /// knowledge base pinned (so the schema advertises the query alone) and a configuration
    /// that selects the tool by name as well.
    #[test]
    fn a_rest_connector_tool_renders_the_route_its_operation_binds() {
        /// The knowledge base a target pins its tool to, in `KnowledgeBaseId`'s own form.
        const KNOWLEDGE_BASE: &str = "ABCDE12345";
        /// The emulator endpoint a call of it is addressed at.
        const ENDPOINT: &str = "https://emulator.invalid";

        // (case, the knowledge base the configuration pins, the segment its value fills in
        // the address)
        //
        // The rows differ along the FORM the pinned identifier takes, which is what the label
        // of the route carries: the bare identifier and the ARN of that knowledge base, whose
        // delimiters travel encoded so the value fills one segment
        // (`KnowledgeBaseIdentifier` admits both forms).
        let rows: Vec<(&str, String, String)> = vec![
            (
                "the bare identifier",
                KNOWLEDGE_BASE.to_string(),
                KNOWLEDGE_BASE.to_string(),
            ),
            (
                "the ARN of that knowledge base",
                format!("arn:aws:bedrock:us-west-2:000000000000:knowledge-base/{KNOWLEDGE_BASE}"),
                format!(
                    "arn:aws:bedrock:us-west-2:000000000000:knowledge-base%2F{KNOWLEDGE_BASE}"
                ),
            ),
        ];
        for (case, pinned, segment) in rows {
            let tools = projected_tools(
                "kb",
                &configuration(
                    "bedrock-knowledge-bases",
                    None,
                    Some(vec![configured(
                        "Retrieve",
                        Some(json!({"knowledgeBaseId": pinned})),
                    )]),
                ),
            );
            let [tool] = tools.as_slice() else {
                panic!("case {case:?}: expected one tool, got {tools:?}")
            };
            assert_eq!(
                tool.qualified_name, "kb___Retrieve",
                "case {case:?}: expected the tool under the operation it calls, got {:?}",
                tool.qualified_name
            );
            assert_eq!(
                tool.input_schema(),
                json!({
                    "type": "object",
                    "properties": {
                        "retrievalQuery": {
                            "type": "object",
                            "properties": {"text": {"type": "string"}},
                        },
                    },
                    "required": ["retrievalQuery"],
                }),
                "case {case:?}: got {}",
                tool.input_schema()
            );
            let call = tool.call(&json!({"retrievalQuery": {"text": "how is the pump serviced"}}));
            assert_eq!(
                call.target(),
                None,
                "case {case:?}: a REST protocol names no operation in a header, got {:?}",
                call.target()
            );
            let rendered = call
                .rendered(ENDPOINT)
                .unwrap_or_else(|detail| panic!("case {case:?}: expected a request, got {detail}"));
            assert_eq!(
                (
                    rendered.method,
                    rendered.uri.as_str(),
                    String::from_utf8_lossy(&rendered.body).to_string()
                ),
                (
                    "POST",
                    format!("{ENDPOINT}/knowledgebases/{segment}/retrieve").as_str(),
                    json!({"retrievalQuery": {"text": "how is the pump serviced"}}).to_string()
                ),
                "case {case:?}: got {rendered:?}"
            );
        }

        // A configuration that also states how the search runs advertises that configuration
        // as the DEFAULT a call may replace, and sends it where the call replaced nothing.
        let tools = projected_tools(
            "kb",
            &configuration(
                "bedrock-knowledge-bases",
                None,
                Some(vec![configured(
                    "Retrieve",
                    Some(json!({
                        "knowledgeBaseId": KNOWLEDGE_BASE,
                        "retrievalConfiguration": {
                            "managedSearchConfiguration": {"rerankingModelType": "CUSTOM"},
                        },
                    })),
                )]),
            ),
        );
        let [tool] = tools.as_slice() else {
            panic!("case \"a configured retrievalConfiguration\": expected one tool, got {tools:?}")
        };
        assert_eq!(
            tool.input_schema(),
            json!({
                "type": "object",
                "properties": {
                    "retrievalQuery": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                    },
                    "retrievalConfiguration": {
                        "type": "object",
                        "properties": {
                            "managedSearchConfiguration": {
                                "type": "object",
                                "properties": {
                                    "numberOfResults": {"type": "integer"},
                                    "filter": {"type": "object"},
                                    "rerankingModelType": {
                                        "type": "string",
                                        "enum": RERANKING_MODEL_TYPE,
                                    },
                                    "rerankingConfiguration": {"type": "object"},
                                },
                            },
                        },
                    },
                },
                "required": ["retrievalQuery"],
            }),
            "case \"a configured retrievalConfiguration\": got {}",
            tool.input_schema()
        );
        // (case, the arguments, the body the call sends)
        let configured_rows: Vec<(&str, Value, Value)> = vec![
            (
                "a call that states no configuration, which takes the target's",
                json!({"retrievalQuery": {"text": "q"}}),
                json!({
                    "retrievalQuery": {"text": "q"},
                    "retrievalConfiguration": {
                        "managedSearchConfiguration": {"rerankingModelType": "CUSTOM"},
                    },
                }),
            ),
            (
                "a call that states its own, which stands over the target's default",
                json!({
                    "retrievalQuery": {"text": "q"},
                    "retrievalConfiguration": {
                        "vectorSearchConfiguration": {"numberOfResults": 2},
                    },
                }),
                json!({
                    "retrievalQuery": {"text": "q"},
                    "retrievalConfiguration": {
                        "vectorSearchConfiguration": {"numberOfResults": 2},
                    },
                }),
            ),
        ];
        for (case, arguments, expected) in configured_rows {
            assert!(
                tool.pinned_parameters_set_by(&arguments).is_empty(),
                "case {case:?}: a parameter the tool advertises may be set by a call, got {:?}",
                tool.pinned_parameters_set_by(&arguments)
            );
            let rendered = tool
                .call(&arguments)
                .rendered(ENDPOINT)
                .unwrap_or_else(|detail| {
                    panic!("case {case:?}: expected a request, got {detail}")
                });
            assert_eq!(
                ::serde_json::from_slice::<Value>(&rendered.body).unwrap_or(Value::Null),
                expected,
                "case {case:?}: got {rendered:?}"
            );
        }

        // A path label nothing filled renders no request at all: a label is part of the
        // address, so a call naming no value for one addresses nothing. One carrying the
        // delimiters of a path still fills the ONE segment of the route its operation binds,
        // because the value travels encoded.
        let tools = projected_tools(
            "kb",
            &configuration(
                "bedrock-knowledge-bases",
                None,
                Some(vec![configured("Retrieve", Some(json!({})))]),
            ),
        );
        let [tool] = tools.as_slice() else {
            panic!("case \"a label nothing filled\": expected one tool, got {tools:?}")
        };
        let rendered = tool
            .call(&json!({"retrievalQuery": {"text": "q"}}))
            .rendered(ENDPOINT);
        assert!(
            rendered.is_err(),
            "case \"a label nothing filled\": expected no request to be rendered, got {rendered:?}"
        );
        let tools = projected_tools(
            "kb",
            &configuration(
                "bedrock-knowledge-bases",
                None,
                Some(vec![configured(
                    "Retrieve",
                    Some(json!({"knowledgeBaseId": "../../gateways"})),
                )]),
            ),
        );
        let [tool] = tools.as_slice() else {
            panic!("case \"a label naming another path\": expected one tool, got {tools:?}")
        };
        let rendered = tool
            .call(&json!({"retrievalQuery": {"text": "q"}}))
            .rendered(ENDPOINT)
            .unwrap_or_else(|detail| {
                panic!("case \"a label naming another path\": expected a request, got {detail}")
            });
        assert_eq!(
            rendered.uri,
            format!("{ENDPOINT}/knowledgebases/..%2F..%2Fgateways/retrieve"),
            "case \"a label naming another path\": expected the value to fill one segment, got \
             {rendered:?}"
        );
    }

    /// RULE: a call's nested object property is held against the properties the tool
    /// published for it, so an argument of the wrong type is the caller's own failure.
    #[test]
    fn a_nested_property_is_checked_against_what_the_tool_published() {
        let tools = projected_tools(
            "kb",
            &configuration(
                "bedrock-knowledge-bases",
                None,
                Some(vec![configured(
                    "Retrieve",
                    Some(json!({"knowledgeBaseId": "ABCDE12345"})),
                )]),
            ),
        );
        let [tool] = tools.as_slice() else {
            panic!("expected one tool, got {tools:?}")
        };
        // (case, the arguments, whether the tool's own schema admits them)
        let rows: Vec<(&str, Value, bool)> = vec![
            (
                "the query as the object it is",
                json!({"retrievalQuery": {"text": "q"}}),
                true,
            ),
            (
                "an empty query object, every member of which carries a default",
                json!({"retrievalQuery": {}}),
                true,
            ),
            (
                "the query as a bare string",
                json!({"retrievalQuery": "q"}),
                false,
            ),
            (
                "the query text as a number",
                json!({"retrievalQuery": {"text": 7}}),
                false,
            ),
        ];
        for (case, arguments, admitted) in rows {
            let violations = tool.schema_violations(&arguments);
            assert_eq!(
                violations.is_empty(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {violations:?}"
            );
        }
    }
}
