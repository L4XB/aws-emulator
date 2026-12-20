// SPDX-License-Identifier: CC0-1.0

//! What a request that breaks a MODELLED input constraint is answered with, where the answer
//! is NOT the per-member sentence [`crate::enum_value_and_combination_refusals`] and
//! [`crate::modelled_constraint_refusals`] already pin.
//!
//! The rule under test, in two halves:
//!
//! * a value outside a modelled `@enum` is answered as the fault the operation MODELS for a
//!   value it cannot take — HTTP 400 with the `awsQuery` code `InvalidParameterValue` — and,
//!   for a member the service words no sentence of its own for, with the one template it states
//!   such a value in: `Invalid parameter value for <Member>:<value>.`, naming the member as the
//!   model spells it and the value the request sent. Never the generic constraint prose under a
//!   validation code no operation of this service declares: a client catching the modelled
//!   `InvalidParameterValueException` has to catch it.
//! * where the service RESOLVES or READS a member's value — against the account's resources,
//!   against the engines a capability exists for, as a mode or a product name it normalises, or
//!   as a grammar it parses — the modelled form is not held against the request ahead of that
//!   reading: the answer is the handler's own modelled fault, so a shard id or a user-group id
//!   outside its `@pattern` is the modelled 404 for the resource nothing holds, an engine
//!   outside the RBAC surface is the capability refusal, a mode or an integration the API does
//!   serve is served however it is spelled, and an access string that names no rule at all
//!   states none and is SERVED.
//!
//! The tables are inputs, not the one recorded request each row came from: the rows differ
//! along what the rule generalises over — which member the value is at, which operation takes
//! it, how the value misses the enum (a value of another enum of this API, a value the enum
//! holds in the wrong case, a word no vocabulary holds, nothing at all), how an identifier
//! misses its form, which case a value the service reads is written in, the position a bad
//! element arrives at, and which of the four RBAC operations reads the engine.
//!
//! Every assertion goes over the wire through the same router the production emulator mounts.
//! The expected sentences are written out here on purpose: a test that built them from the same
//! constant the service reads would pass whatever that constant said.

use crate::harness::{assert_refusal, params, poll_until, Emulator, REGION};

/// The `awsQuery` error code ElastiCache names a bad parameter value with, which is what
/// `InvalidParameterValueException` renders as.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// AWS's refusal for an `Engine` that access control does not exist for: wholly fixed text,
/// naming neither the member nor the engine the request asked for.
const ACCESS_CONTROL_ENGINE: &str = "Access control options are available for Redis version 6.0 \
                                     onwards.";

/// The sentence the service states a value outside a modelled enum in, at a member it words no
/// sentence of its own for.
fn invalid_parameter_value(member: &str, value: &str) -> String {
    format!("Invalid parameter value for {member}:{value}.")
}

/// One enum-valued member under test: the operation that takes it, what the request needs
/// beside it, the member as an awsQuery request spells it, the member as the MODEL spells it
/// (which is what the sentence names), one value the enum holds, and one value of ANOTHER enum
/// of this API.
struct EnumMember {
    action: &'static str,
    companion: &'static [(&'static str, &'static str)],
    member: &'static str,
    modelled: &'static str,
    inside: &'static str,
    another: &'static str,
}

/// The enum-valued members this suite walks, over the operations that take them.
///
/// The vocabularies are the model's (`smithy_query(query="shape",
/// shape="NetworkType,TransitEncryptionMode,IpDiscovery,ClusterMode,AZMode,Durability,ConnectionType")`:
/// `NetworkType` = ipv4 | ipv6 | dual_stack, `TransitEncryptionMode` = preferred | required,
/// `IpDiscovery` = ipv4 | ipv6, `ClusterMode` = enabled | disabled | compatible, `AZMode` =
/// single-az | cross-az, `Durability` = default | async | sync | disabled, `ConnectionType` =
/// vpc | public), so each row's `another` is a value of a DIFFERENT enum of this same API and
/// each row's `inside` is one its own enum holds.
///
/// Each row's companion pairs are the members the model REQUIRES of that operation, so the
/// request is refused for the value under test rather than for a parameter it omits.
const ENUM_MEMBERS: &[EnumMember] = &[
    EnumMember {
        action: "CreateReplicationGroup",
        companion: &[
            ("ReplicationGroupId", "enum-group"),
            ("ReplicationGroupDescription", "a constraint row"),
        ],
        member: "NetworkType",
        modelled: "NetworkType",
        inside: "ipv6",
        another: "vpc",
    },
    EnumMember {
        action: "CreateCacheCluster",
        companion: &[("CacheClusterId", "enum-cluster")],
        member: "NetworkType",
        modelled: "NetworkType",
        inside: "dual_stack",
        another: "public",
    },
    EnumMember {
        action: "CreateServerlessCache",
        companion: &[
            ("ServerlessCacheName", "enum-cache"),
            ("Engine", "valkey"),
        ],
        member: "NetworkType",
        modelled: "NetworkType",
        inside: "ipv4",
        another: "cross-az",
    },
    EnumMember {
        action: "ModifyReplicationGroup",
        companion: &[("ReplicationGroupId", "enum-group")],
        member: "IpDiscovery",
        modelled: "IpDiscovery",
        inside: "ipv4",
        another: "dual_stack",
    },
    EnumMember {
        action: "CreateReplicationGroup",
        companion: &[
            ("ReplicationGroupId", "enum-group"),
            ("ReplicationGroupDescription", "a constraint row"),
        ],
        member: "ClusterMode",
        modelled: "ClusterMode",
        inside: "enabled",
        another: "ipv4",
    },
    EnumMember {
        action: "CreateCacheCluster",
        companion: &[("CacheClusterId", "enum-cluster")],
        member: "AZMode",
        modelled: "AZMode",
        inside: "single-az",
        another: "enabled",
    },
    EnumMember {
        action: "CreateReplicationGroup",
        companion: &[
            ("ReplicationGroupId", "enum-group"),
            ("ReplicationGroupDescription", "a constraint row"),
        ],
        member: "Durability",
        modelled: "Durability",
        inside: "default",
        another: "ipv4",
    },
    EnumMember {
        action: "CreateServerlessCache",
        companion: &[
            ("ServerlessCacheName", "enum-cache"),
            ("Engine", "valkey"),
        ],
        member: "ConnectionType",
        modelled: "ConnectionType",
        inside: "vpc",
        another: "ipv4",
    },
];

/// A value outside a modelled enum is answered as the modelled bad parameter value, in the one
/// sentence the service states such a value in — whichever member it is at and whichever
/// operation takes it.
#[tokio::test]
async fn a_value_outside_a_modelled_enum_answers_the_modelled_bad_parameter_value() {
    for row in ENUM_MEMBERS {
        let emulator = Emulator::new();
        // The axis: how the value misses the enum. Each is outside the member's own vocabulary
        // while being a real value of another enum of this API, the member's own value in the
        // wrong case, a word no vocabulary holds, or nothing at all.
        for (misses, value) in [
            ("a value of another enum of this API", row.another.to_string()),
            (
                "a value the enum holds, in upper case",
                row.inside.to_ascii_uppercase(),
            ),
            ("a word no vocabulary holds", "notarealvalue".to_string()),
            ("nothing at all", String::new()),
        ] {
            let mut pairs = params(row.companion);
            pairs.extend(params(&[(row.member, value.as_str())]));
            let refused = emulator.call(row.action, &pairs).await;
            assert_refusal(
                &format!("{} {} with {misses}", row.action, row.member),
                &refused,
                400,
                INVALID_PARAMETER_VALUE,
                &invalid_parameter_value(row.modelled, &value),
            );
        }

        // A value the enum DOES hold is not answered on this member at all: whatever the
        // request is then judged on, it is not the value under test.
        let mut pairs = params(row.companion);
        pairs.extend(params(&[(row.member, row.inside)]));
        let served = emulator.call(row.action, &pairs).await;
        let case = format!("{} {} with a value the enum holds", row.action, row.member);
        assert!(
            !served
                .error_message()
                .starts_with(&format!("Invalid parameter value for {}:", row.modelled)),
            "case {case:?}: a value inside the enum must not be refused on that member, got {} {}",
            served.status,
            served.body
        );
    }
}

/// One integration-type row: the case, the `Integrations` members the request carries, and the
/// type the refusal must name.
type IntegrationRow = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static str,
);

/// An `Integrations` element is READ as the integration it names: the type the API offers names
/// it however it is written, and a type naming no integration this API offers is answered as
/// that — naming the type the request sent and neither the member nor the position it arrived
/// at.
#[tokio::test]
async fn an_integration_type_outside_the_enum_is_answered_as_an_unsupported_integration() {
    // The axis: how the type misses the one integration this API offers
    // (`smithy_query(query="shape", shape="IntegrationType")`: dynamodb) — a shortened product
    // name, another engine's name, and the POSITION it arrives at: on its own, and behind an
    // element naming the integration the API does offer, which the sentence must not report.
    let rows: &[IntegrationRow] = &[
        (
            "a shortened product name",
            &[(
                "Integrations.IntegrationRequest.1.IntegrationType",
                "dynamo",
            )],
            "dynamo",
        ),
        (
            "another engine's name",
            &[(
                "Integrations.IntegrationRequest.1.IntegrationType",
                "postgresql",
            )],
            "postgresql",
        ),
        (
            "a type no vocabulary holds behind the one the API offers",
            &[
                (
                    "Integrations.IntegrationRequest.1.IntegrationType",
                    "dynamodb",
                ),
                (
                    "Integrations.IntegrationRequest.2.IntegrationType",
                    "notanintegration",
                ),
            ],
            "notanintegration",
        ),
    ];

    for (case, members, rejected) in rows {
        let emulator = Emulator::new();
        let mut pairs = params(&[
            ("ServerlessCacheName", "integration-cache"),
            ("Engine", "valkey"),
            ("MajorEngineVersion", "9"),
        ]);
        pairs.extend(params(members));
        let refused = emulator.call("CreateServerlessCache", &pairs).await;
        assert_refusal(
            case,
            &refused,
            400,
            INVALID_PARAMETER_VALUE,
            &format!("Integration type {rejected} not supported."),
        );
    }

    // An element that carries NO type asks for an integration without saying which, which is
    // the member's own refusal rather than an unsupported integration.
    let emulator = Emulator::new();
    let unnamed = emulator
        .call(
            "CreateServerlessCache",
            &params(&[
                ("ServerlessCacheName", "integration-cache"),
                ("Engine", "valkey"),
                ("MajorEngineVersion", "9"),
                ("Integrations.IntegrationRequest.1.IntegrationType", ""),
            ]),
        )
        .await;
    assert_refusal(
        "an element naming no integration type at all",
        &unnamed,
        400,
        INVALID_PARAMETER_VALUE,
        "Invalid value for Integrations: an integration must name the IntegrationType to enable.",
    );

    // The integration the API DOES offer is enabled however the request spells its name: the
    // cache is created and reports the integration under the name the service stores it by.
    for (case, spelling) in [
        ("the enum's own spelling", "dynamodb"),
        ("the product's own spelling", "DynamoDB"),
        ("upper case", "DYNAMODB"),
    ] {
        let emulator = Emulator::new();
        let created = emulator
            .call(
                "CreateServerlessCache",
                &params(&[
                    ("ServerlessCacheName", "integration-cache"),
                    ("Engine", "valkey"),
                    ("MajorEngineVersion", "9"),
                    (
                        "Integrations.IntegrationRequest.1.IntegrationType",
                        spelling,
                    ),
                ]),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the integration must be enabled, got {} {}",
            created.status, created.body
        );
        assert_eq!(
            created.text("Integrations/Integration/IntegrationType"),
            Some("dynamodb"),
            "case {case:?}: the cache must report the stored spelling, got {}",
            created.body
        );
    }
}

/// A `TransitEncryptionMode` is READ as the mode it names: a mode the enum holds names that
/// mode however it is written and the call is judged on the rest of the request, while a value
/// naming neither mode is answered as the modelled bad parameter value.
#[tokio::test]
async fn a_transit_encryption_mode_is_read_as_the_mode_it_names() {
    let emulator = Emulator::new();
    let absent_group = "no-such-encrypted-group";

    // The axis: how the value misses `TransitEncryptionMode`
    // (`smithy_query(query="shape", shape="TransitEncryptionMode")`: preferred | required) — a
    // third mode of the same kind, a value of another enum of this API, a word no vocabulary
    // holds, and nothing at all — over both operations that take the member.
    for action in ["CreateReplicationGroup", "ModifyReplicationGroup"] {
        for (misses, mode) in [
            ("a mode the service does not serve", "optional"),
            ("a value of another enum of this API", "disabled"),
            ("a word no vocabulary holds", "notamode"),
            ("nothing at all", ""),
        ] {
            let mut pairs = params(&[("ReplicationGroupId", absent_group)]);
            if action == "CreateReplicationGroup" {
                pairs.extend(params(&[("ReplicationGroupDescription", "an encryption row")]));
            }
            pairs.extend(params(&[("TransitEncryptionMode", mode)]));
            let refused = emulator.call(action, &pairs).await;
            assert_refusal(
                &format!("{action} with {misses}"),
                &refused,
                400,
                INVALID_PARAMETER_VALUE,
                &invalid_parameter_value("TransitEncryptionMode", mode),
            );
        }
    }

    // A mode the enum holds, in any case the request writes it in, names that mode: the change
    // goes on to resolve the group it is about, which this account does not hold.
    for (case, mode) in [
        ("the lexical spelling", "preferred"),
        ("capitalised", "Preferred"),
        ("upper case", "REQUIRED"),
        ("the other mode as modelled", "required"),
    ] {
        let refused = emulator
            .call(
                "ModifyReplicationGroup",
                &params(&[
                    ("ReplicationGroupId", absent_group),
                    ("TransitEncryptionMode", mode),
                ]),
            )
            .await;
        assert_refusal(
            &format!("a transit encryption mode in {case}"),
            &refused,
            404,
            "ReplicationGroupNotFoundFault",
            &format!("Replication group '{absent_group}' not found"),
        );
    }
}

/// The form pairs of a `CreateReplicationGroup` for one group this suite can act on.
fn group_request(id: &str) -> Vec<(String, String)> {
    params(&[
        ("ReplicationGroupId", id),
        ("ReplicationGroupDescription", "a constraint suite group"),
        ("NumCacheClusters", "2"),
        ("AutomaticFailoverEnabled", "true"),
    ])
}

/// Create one replication group and look again until the clock has settled it at `available`:
/// the state a group this suite acts on is in. Waits for the CONDITION, never for a span.
async fn available_group(emulator: &Emulator, case: &str, id: &str) {
    let created = emulator
        .call("CreateReplicationGroup", &group_request(id))
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateReplicationGroup must answer 200, got {} {}",
        created.status, created.body
    );
    poll_until(
        emulator,
        REGION,
        case,
        &format!("the replication group {id} settling at available"),
        "DescribeReplicationGroups",
        &params(&[("ReplicationGroupId", id)]),
        |reply| reply.text("ReplicationGroup/Status") == Some("available"),
    )
    .await;
}

/// A `NodeGroupId` outside the modelled digit form is RESOLVED against the group's shards, so
/// the answer is the modelled not-found of the shard nothing holds — a 404, not a 400 about the
/// form.
#[tokio::test]
async fn a_node_group_id_outside_its_modelled_form_is_resolved_rather_than_refused() {
    let emulator = Emulator::new();
    let id = "node-group-form";
    available_group(&emulator, "a group to fail over", id).await;

    // The axis: how the id misses `AllowedNodeGroupId`'s `^\d+$`
    // (`smithy_query(query="shape", shape="AllowedNodeGroupId")`) — a letter among the digits at
    // either end, letters alone, a separator between digits, and the shortest and longest values
    // the member's `@length(1, 4)` window admits.
    for (misses, node_group_id) in [
        ("a letter among the digits", "00a1"),
        ("a trailing letter", "001a"),
        ("letters alone", "abcd"),
        ("a separator between digits", "0-1"),
        ("one character, a letter", "a"),
    ] {
        let refused = emulator
            .call(
                "TestFailover",
                &params(&[
                    ("ReplicationGroupId", id),
                    ("NodeGroupId", node_group_id),
                ]),
            )
            .await;
        assert_refusal(
            &format!("a node group id with {misses}"),
            &refused,
            404,
            "NodeGroupNotFoundFault",
            &format!("Node group {node_group_id} was not found for replication group {id}"),
        );
    }
}

/// A user-group id outside the modelled identifier form is RESOLVED against the account's user
/// groups, at both members that carry one, so the answer is the modelled 404 for the group
/// nothing holds rather than a 400 about the form.
#[tokio::test]
async fn a_user_group_id_outside_its_modelled_form_is_resolved_rather_than_refused() {
    let emulator = Emulator::new();
    let id = "user-group-form";
    available_group(&emulator, "a group to attach user groups to", id).await;

    // The axis: how the id misses `UserGroupId`'s `^[a-zA-Z][a-zA-Z0-9\-]*$`
    // (`smithy_query(query="shape", shape="UserGroupIdList")`), and which member carries it —
    // the two a change names user groups in, and the one a create names them in.
    let malformed = [
        ("an id beginning with a digit", "2sim-probe-group"),
        ("an id carrying a character the form excludes", "group_one"),
        ("an id that is one digit", "7"),
    ];
    for (misses, named) in malformed {
        for member in ["UserGroupIdsToAdd", "UserGroupIdsToRemove"] {
            let refused = emulator
                .call(
                    "ModifyReplicationGroup",
                    &params(&[
                        ("ReplicationGroupId", id),
                        (&format!("{member}.member.1"), named),
                    ]),
                )
                .await;
            assert_refusal(
                &format!("ModifyReplicationGroup {member} with {misses}"),
                &refused,
                404,
                "UserGroupNotFound",
                &format!("User group {named} not found."),
            );
        }

        let refused = emulator
            .call(
                "CreateReplicationGroup",
                &params(&[
                    ("ReplicationGroupId", "created-with-a-user-group"),
                    ("ReplicationGroupDescription", "a user group row"),
                    ("UserGroupIds.member.1", named),
                ]),
            )
            .await;
        assert_refusal(
            &format!("CreateReplicationGroup UserGroupIds with {misses}"),
            &refused,
            404,
            "UserGroupNotFound",
            &format!("User group {named} not found."),
        );
    }
}

/// One RBAC operation that reads an `Engine`: the operation and the members the model requires
/// of it beside the engine.
struct EngineReader {
    action: &'static str,
    companion: &'static [(&'static str, &'static str)],
}

/// Every operation of this API that takes an `Engine` naming the engine an RBAC record is
/// listed for (`smithy_query(query="operation",
/// operation="CreateUser,ModifyUser,CreateUserGroup,ModifyUserGroup")`). None of the resources
/// the rows name exists: the engine is read before anything is resolved, which is what makes
/// the refusal the engine's.
const ENGINE_READERS: &[EngineReader] = &[
    EngineReader {
        action: "CreateUser",
        companion: &[
            ("UserId", "engine-user"),
            ("UserName", "engine-user"),
            ("AccessString", "on ~* +@all"),
            ("NoPasswordRequired", "true"),
        ],
    },
    EngineReader {
        action: "ModifyUser",
        companion: &[("UserId", "engine-user")],
    },
    EngineReader {
        action: "CreateUserGroup",
        companion: &[("UserGroupId", "engine-group"), ("UserIds.member.1", "default")],
    },
    EngineReader {
        action: "ModifyUserGroup",
        companion: &[
            ("UserGroupId", "engine-group"),
            ("UserIdsToAdd.member.1", "default"),
        ],
    },
];

/// An `Engine` the modelled `@pattern` excludes is READ as the engine it names: the answer is
/// the capability refusal access control is stated in, not a report of the pattern.
#[tokio::test]
async fn an_engine_outside_the_modelled_pattern_is_answered_on_the_access_control_capability() {
    for reader in ENGINE_READERS {
        let emulator = Emulator::new();
        // The axis: how the engine misses `EngineType`'s `^[a-zA-Z]*$`
        // (`smithy_query(query="shape", shape="EngineType")`) — a version number on the engine's
        // name, a dotted version, and a separator — and, for the last row, a name the pattern
        // ADMITS that names no engine access control exists for, so the rows show the refusal is
        // about the engine rather than about the characters.
        for (misses, engine) in [
            ("a version number on the name", "redis7"),
            ("a dotted version on the name", "redis6.0"),
            ("a separator in the name", "valkey-7"),
            ("a name the pattern admits, of another engine", "memcached"),
        ] {
            let mut pairs = params(reader.companion);
            pairs.extend(params(&[("Engine", engine)]));
            let refused = emulator.call(reader.action, &pairs).await;
            assert_refusal(
                &format!("{} Engine with {misses}", reader.action),
                &refused,
                400,
                INVALID_PARAMETER_VALUE,
                ACCESS_CONTROL_ENGINE,
            );
        }
    }
}

/// A `SourceTlsMode` is READ as the mode it names: a mode the enum holds in any case gets past
/// it and the call is judged on the cache it names, while a mode naming no modelled mode at all
/// is refused as the unknown mode it is.
#[tokio::test]
async fn a_source_tls_mode_is_read_as_the_mode_it_names() {
    let emulator = Emulator::new();
    let absent_cache = "no-such-migration-cache";
    let source = params(&[
        ("ServerlessCacheName", absent_cache),
        (
            "CustomerNodeEndpointList.member.1.Address",
            "one.source.example.internal",
        ),
        ("CustomerNodeEndpointList.member.1.Port", "6379"),
    ]);

    // The axis: how the mode misses `TlsMode` (`smithy_query(query="shape", shape="TlsMode")`:
    // none | verify-ca) — a stricter mode of the same vocabulary family, a word no vocabulary
    // holds, a protocol name, and one of the modelled modes spelled with another separator.
    for (misses, mode) in [
        ("a stricter mode the service does not serve", "verify-full"),
        ("a word no vocabulary holds", "notamode"),
        ("a protocol name", "tls"),
        ("the modelled mode with another separator", "verify_ca"),
    ] {
        let mut pairs = source.clone();
        pairs.extend(params(&[("SourceTlsConfiguration.SourceTlsMode", mode)]));
        let refused = emulator.call("PrepareMigration", &pairs).await;
        assert_refusal(
            &format!("a source TLS mode that is {misses}"),
            &refused,
            400,
            INVALID_PARAMETER_VALUE,
            &format!("Unknown TLS mode: {mode}"),
        );
    }

    // A mode the enum holds, in any case the request writes it in, names that mode: the call
    // goes on to resolve the cache it is about, which this account does not hold.
    for (case, mode) in [
        ("the lexical spelling", "none"),
        ("upper case", "NONE"),
        ("mixed case", "Verify-CA"),
        ("the other mode as modelled", "verify-ca"),
    ] {
        let mut pairs = source.clone();
        pairs.extend(params(&[("SourceTlsConfiguration.SourceTlsMode", mode)]));
        let refused = emulator.call("PrepareMigration", &pairs).await;
        assert_refusal(
            &format!("a source TLS mode in {case}"),
            &refused,
            404,
            "ServerlessCacheNotFoundFault",
            &format!("Serverless cache with name {absent_cache} not found."),
        );
    }
}

/// An access string that names no rule states none: the change is SERVED, whichever member
/// carries it, and what it leaves behind is what the member SAYS — the whole list stated empty,
/// or nothing added to the list the user has.
#[tokio::test]
async fn an_access_string_that_names_no_rule_is_served_and_states_no_rule() {
    let emulator = Emulator::new();

    // The command baseline the service stores a rule list under when the list names no command
    // rule of its own, which is the whole of the EMPTY list: every command denied. (Source: the
    // expanded form this service stores every access string in — a new user starts with no
    // permission at all and a list's rules are applied on top of that.)
    const EMPTY_LIST: &str = "-@all";

    // The axis: which member carries the rule list — the one that STATES the whole list and the
    // one that ADDS to it — and what the value is made of, where every row names no ACL rule at
    // all: one space, several, and whitespace of another kind. `keeps` says whether the user
    // keeps the list it had.
    for (index, (case, member, value, keeps)) in [
        ("an append of one space", "AppendAccessString", " ", true),
        (
            "an append of several spaces",
            "AppendAccessString",
            "   ",
            true,
        ),
        ("an append of a tab", "AppendAccessString", "\t", true),
        (
            "an append of spaces around a tab",
            "AppendAccessString",
            " \t ",
            true,
        ),
        ("a stated list of one space", "AccessString", " ", false),
        (
            "a stated list of several spaces",
            "AccessString",
            "   ",
            false,
        ),
        ("a stated list of whitespace", "AccessString", " \t ", false),
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("no-rule-user-{index}");
        let created = emulator
            .call(
                "CreateUser",
                &params(&[
                    ("UserId", id.as_str()),
                    ("UserName", id.as_str()),
                    ("Engine", "redis"),
                    ("AccessString", "on ~* +@all"),
                    ("NoPasswordRequired", "true"),
                ]),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateUser must answer 200, got {} {}",
            created.status, created.body
        );
        // The list the user HAS, as the service stores it — read off the create's own answer
        // rather than written down here, so a row that keeps it asserts that the change left it
        // alone and not that it matches a constant.
        let before = created
            .text("AccessString")
            .expect("a created user reports its access string")
            .to_string();
        let expected = if keeps { before } else { EMPTY_LIST.to_string() };

        let modified = emulator
            .call(
                "ModifyUser",
                &params(&[("UserId", id.as_str()), (member, value)]),
            )
            .await;
        assert_eq!(
            modified.status, 200,
            "case {case:?}: a change naming no rule must be served, got {} {}",
            modified.status, modified.body
        );
        assert_eq!(
            modified.text("UserId"),
            Some(id.as_str()),
            "case {case:?}: the answer must carry the user document, got {}",
            modified.body
        );
        assert_eq!(
            modified.text("AccessString"),
            Some(expected.as_str()),
            "case {case:?}: expected the access string {expected:?}, got {:?}",
            modified.text("AccessString")
        );

        // And the STORED user is what the answer reported.
        let described = emulator
            .call("DescribeUsers", &params(&[("UserId", id.as_str())]))
            .await;
        assert_eq!(
            described.text("AccessString"),
            Some(expected.as_str()),
            "case {case:?}: the stored access string must be {expected:?}, got {} {}",
            described.status,
            described.body
        );
    }

    // An append that DOES name a rule still adds it, so the rule above is about an append that
    // names none rather than about appending at all.
    let created = emulator
        .call(
            "CreateUser",
            &params(&[
                ("UserId", "appending-user"),
                ("UserName", "appending-user"),
                ("Engine", "redis"),
                ("AccessString", "on ~* +@all"),
                ("NoPasswordRequired", "true"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "CreateUser must answer 200, got {} {}",
        created.status, created.body
    );
    let appended = emulator
        .call(
            "ModifyUser",
            &params(&[
                ("UserId", "appending-user"),
                ("AppendAccessString", "~audit:*"),
            ]),
        )
        .await;
    assert_eq!(
        appended.status, 200,
        "an append naming a rule must be served, got {} {}",
        appended.status, appended.body
    );
    let stored = appended
        .text("AccessString")
        .expect("the modified user reports its access string");
    assert!(
        stored.split_whitespace().any(|rule| rule == "~audit:*"),
        "expected the appended rule in the stored list, got {stored:?}"
    );
}
