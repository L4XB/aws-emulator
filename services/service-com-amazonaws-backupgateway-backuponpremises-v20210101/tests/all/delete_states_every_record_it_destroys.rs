// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about the deletes of this service: what a delete DESTROYS, and where
//! that scope is stated.
//!
//! The rule under test: a record that exists only as part of another resource is destroyed
//! with that resource and with nothing else, and the operation whose call destroys it — the
//! file declared the only file to touch for that operation — states every resource class it
//! takes with it, because that file is the whole contract a caller or a maintainer reads for
//! the call.
//!
//! In this store the dependent class is the virtual machine: a `StoredVirtualMachine` is a
//! machine ON a hypervisor, no operation of this model creates or deletes one, and
//! `remove_hypervisor` takes the machines of the deleted hypervisor's inventory — the AWS
//! tags a client wrote on them included — with the record. `remove_gateway` takes nothing
//! beside the gateway. Which delete does which is DERIVED from the crate's own sources here
//! rather than listed by hand, so a delete that starts (or stops) cascading fails this suite
//! until its own file states the scope it now has.
//!
//! The first test holds every record-removing operation of this service to the doc half of
//! the rule: its `@op` summary names exactly the resource classes its store call removes
//! records of, a cascading call is cited by name in the summary and stated in the handler's
//! own comments, and the state module's own documentation names the method that performs it.
//! The second and third tests drive the behaviour half over the wire, over inventories
//! spanning count and how many machines a client tagged: a delete destroys the dependent
//! records of the resource it names, their tags with them, and no record of any other
//! resource — including the inventory of a hypervisor the call did not name, and every
//! machine a gateway delete leaves alone.
//!
//! Every wire case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`
//! — the harness of `gateway_lifecycle`. Nothing waits for a clock: a machine is reported
//! from the instant the store was handed when it was recorded, so no case depends on how fast
//! the host runs.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::time::SystemTime;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{service_state, MissingResource};

use crate::error_census_states_what_the_handler_answers::operation_sources;
use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, persisted_client_tags, Reply,
};
use crate::hypervisor_property_mappings::import;
use crate::taggable_resolution_is_one_path::record_machine;
use crate::validation_census_names_every_cause::{ops_dir, src_dir};

/// The record maps this store owns, each beside the word its resource class is named by in
/// prose — the three resources `src/state.rs` documents this store as owning (`gateways`,
/// `hypervisors`, `virtual_machines`).
const MAPS: [(&str, &str); 3] = [
    ("gateways", "gateway"),
    ("hypervisors", "hypervisor"),
    ("virtual_machines", "virtual-machine"),
];

/// The tag pair a client writes on a machine in the wire cases below.
const CLIENT_TAG: (&str, &str) = ("env", "delete-scope");

/// The source of one operation's file, documentation and all.
fn operation_file(source: &str) -> String {
    let path = ops_dir().join(source);
    fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "case {source:?}: the operation's own file must be readable at {}, got {error}",
            path.display()
        )
    })
}

/// The source of `src/state.rs`, where this service's store methods live.
fn state_file() -> String {
    let path = src_dir().join("state.rs");
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("the state module must be readable, got {error}"))
}

/// Every `//!` line of `text` as one run of words — the module documentation of a file,
/// however its lines happen to wrap.
///
/// Shared with the other suites of this crate that are held against the source itself, so
/// "what does this file's module doc state?" is asked one way.
pub(crate) fn module_doc(text: &str) -> String {
    text.lines()
        .filter_map(|line| line.trim_end().strip_prefix("//!"))
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The operation a file serves, read off its own `//! @op <Operation>` header.
fn operation_of(text: &str, source: &str) -> String {
    text.lines()
        .find_map(|line| line.trim_end().strip_prefix("//! @op "))
        .unwrap_or_else(|| panic!("case {source:?}: the file must name the operation it serves"))
        .to_string()
}

/// The `@op` summary of a file as one line: the doc lines under `//! @op <Operation>` up to
/// the blank doc line that closes the summary paragraph.
fn op_summary(text: &str, source: &str) -> String {
    let operation = operation_of(text, source);
    let opening = format!("//! @op {operation}");
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let start = lines
        .iter()
        .position(|line| *line == opening)
        .unwrap_or_else(|| panic!("case {source:?}: the module doc must open with {opening:?}"));
    let summary: Vec<&str> = lines[start + 1..]
        .iter()
        .take_while(|line| line.starts_with("//!") && **line != "//!")
        .map(|line| line.trim_start_matches("//!").trim())
        .collect();
    assert!(
        !summary.is_empty(),
        "case {source:?}: the module doc must carry a summary under {opening:?}"
    );
    summary.join(" ")
}

/// `summary` with the intra-doc links it cites removed: a link names a RUST PATH (which
/// spells this service's own name), not a resource class, so the prose is what states which
/// classes the call destroys.
fn prose_of(summary: &str) -> String {
    let mut prose = String::new();
    let mut rest = summary;
    while let Some(open) = rest.find("[`") {
        prose.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        match after.find("`]") {
            Some(close) => rest = &after[close + 2..],
            None => {
                rest = "";
                break;
            }
        }
    }
    prose.push_str(rest);
    prose
}

/// The body of `src/state.rs`'s `pub fn <name>`, with every whitespace run dropped, so a call
/// is one token however the source wrapped it.
fn store_fn_body(state: &str, name: &str) -> String {
    let opening = format!("    pub fn {name}(");
    let from = state
        .find(&opening)
        .unwrap_or_else(|| panic!("the state module must declare {name}"));
    let body = &state[from..];
    let end = body
        .find("\n    }")
        .unwrap_or_else(|| panic!("{name} must be a method of the store"));
    body[..end].split_whitespace().collect()
}

/// Every store method an operation's handler calls that removes RECORDS, beside the maps it
/// removes them from: a method is read off the handler's own code and its reach off its own
/// body in `src/state.rs`, so neither half is written out here.
fn record_removals(code: &str, state: &str) -> Vec<(String, BTreeSet<&'static str>)> {
    let mut removals = Vec::new();
    let mut names = BTreeSet::new();
    for fragment in code.split(".remove_").skip(1) {
        let name: String = fragment
            .chars()
            .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
            .collect();
        let name = format!("remove_{name}");
        if !state.contains(&format!("    pub fn {name}(")) || !names.insert(name.clone()) {
            continue;
        }
        let body = store_fn_body(state, &name);
        let maps: BTreeSet<&'static str> = MAPS
            .iter()
            .filter(|(map, _)| {
                let touch = format!("self.{map}");
                [".remove(", ".retain("]
                    .iter()
                    .any(|verb| body.contains(&format!("{touch}{verb}")))
            })
            .map(|(map, _)| *map)
            .collect();
        // A method that removes no record of any map (the tag writers, which take keys off a
        // record this store keeps) is not a delete of a resource: nothing of this rule is
        // about it.
        if !maps.is_empty() {
            removals.push((name, maps));
        }
    }
    removals
}

/// The map a `remove_<resource>` method is named for: the records it is asked to remove, as
/// against the ones it takes with them.
fn subject_map(name: &str) -> String {
    format!("{}s", name.trim_start_matches("remove_"))
}

/// RULE (the doc half): every operation of this service whose handler removes records states
/// exactly which resource classes it destroys in its own `@op` summary — the class its input
/// names and every class the store call takes with it, and no class the call leaves alone —
/// and a call that reaches beyond the resource the operation names is cited by name in the
/// summary, stated in the handler's own comments, and documented where the store declares it.
///
/// The span is derived: every operation whose handler calls a store method that removes
/// records, and for each the maps that method really removes from.
#[test]
fn every_delete_states_the_resource_classes_it_destroys() {
    let state = state_file();
    let state_doc = module_doc(&state);
    let mut deletes = 0usize;

    for source in operation_sources() {
        let text = operation_file(&source);
        // The handler's code, its documentation dropped: what the operation DOES, not what it
        // says about itself.
        let code: String = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");

        for (name, destroyed) in record_removals(&code, &state) {
            deletes += 1;
            let case = format!("{source} / {name}");
            let summary = op_summary(&text, &source);
            let prose = prose_of(&summary);

            for (map, word) in MAPS {
                assert_eq!(
                    prose.contains(word),
                    destroyed.contains(map),
                    "case {case:?}: this call removes records from {:?}, so the summary must \
                     name {:?} exactly when it is among them — got {prose:?}",
                    destroyed,
                    word
                );
            }

            let subject = subject_map(&name);
            let cascaded: BTreeSet<&'static str> = destroyed
                .iter()
                .copied()
                .filter(|map| *map != subject)
                .collect();
            if cascaded.is_empty() {
                continue;
            }

            assert!(
                summary.contains(&name),
                "case {case:?}: this call destroys records of another resource class \
                 ({cascaded:?}), so its summary must cite the store method that does it, got \
                 {summary:?}"
            );
            // The handler's own comments, the second thing read in this file, state it too:
            // the line beside the call is where a maintainer looks for what the call does.
            let comments: String = text
                .lines()
                .filter_map(|line| line.trim_start().strip_prefix("// "))
                .collect::<Vec<_>>()
                .join(" ");
            for map in cascaded.iter().copied() {
                let word = MAPS
                    .iter()
                    .find_map(|(candidate, word)| (*candidate == map).then_some(*word))
                    .expect("every map above is one of this store's own");
                assert!(
                    comments.contains(word),
                    "case {case:?}: the handler's comments must state that the call destroys \
                     the {word} records it takes with the record it names, got {comments:?}"
                );
            }
            assert!(
                state_doc.contains(&name),
                "case {case:?}: the store's own documentation must name {name}, the one event \
                 that takes a record of {cascaded:?} out of this store"
            );
        }
    }

    assert!(
        deletes > 1,
        "case the operations directory: several operations of this service remove records, \
         derived {deletes}"
    );
}

/// Whether the STORE holds a virtual-machine record under `arn` at all, whatever the clock
/// has reached.
fn machine_is_stored(engine: &std::sync::Arc<engine::InMemoryEngine>, arn: &str) -> bool {
    service_state(&**engine)
        .expect("the in-memory engine must expose this state")
        .lock()
        .virtual_machine(arn)
        .is_some()
}

/// Whether the STORE holds a hypervisor record under `arn`.
fn hypervisor_is_stored(engine: &std::sync::Arc<engine::InMemoryEngine>, arn: &str) -> bool {
    service_state(&**engine)
        .expect("the in-memory engine must expose this state")
        .lock()
        .hypervisor(arn)
        .is_some()
}

async fn tag(router: &MultiServiceRouter, arn: &str, pair: (&str, &str)) {
    let reply = call(
        router,
        "TagResource",
        &json!({
            "ResourceARN": arn,
            "Tags": [{ "Key": pair.0, "Value": pair.1 }],
        }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "the fixture's tag must be written on {arn}, got {} {:?}",
        reply.status, reply.body
    );
}

async fn list_tags(router: &MultiServiceRouter, arn: &str) -> Reply {
    call(router, "ListTagsForResource", &json!({ "ResourceArn": arn })).await
}

async fn get_machine(router: &MultiServiceRouter, arn: &str) -> Reply {
    call(router, "GetVirtualMachine", &json!({ "ResourceArn": arn })).await
}

/// The machine ARNs `ListVirtualMachines` reports for `hypervisor_arn`, in the order the
/// listing carries them.
async fn listed_machines(router: &MultiServiceRouter, hypervisor_arn: &str) -> Vec<String> {
    let reply = call(
        router,
        "ListVirtualMachines",
        &json!({ "HypervisorArn": hypervisor_arn }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "ListVirtualMachines must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .body
        .get("VirtualMachines")
        .and_then(Value::as_array)
        .map(|machines| {
            machines
                .iter()
                .map(|machine| {
                    machine["ResourceArn"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What one answer carried: its status, the shape it named, and the two members this
/// service's refusals state the condition in.
type Refusal<'a> = (u16, Option<&'a str>, Option<&'a str>, Option<&'a str>);

/// What this service answers for an ARN it reports no machine under, as the one place that
/// refusal is composed states it.
fn missing_machine() -> Refusal<'static> {
    (
        MissingResource::VirtualMachine.status(),
        Some("ResourceNotFoundException"),
        Some(MissingResource::VirtualMachine.error_code()),
        Some(MissingResource::VirtualMachine.message()),
    )
}

fn refusal_of(reply: &Reply) -> Refusal<'_> {
    (
        reply.status,
        reply.code.as_deref(),
        reply.str_at("/ErrorCode"),
        reply.str_at("/Message"),
    )
}

/// One inventory the rule is measured over: how many machines the hypervisor's inventory
/// holds, and which of them a client tagged.
#[derive(Debug)]
struct Row {
    case: &'static str,
    machines: usize,
    tagged: &'static [usize],
}

/// The rows span what the rule generalises over: the SIZE of the destroyed inventory, from
/// none through one to several, crossed with how many of its machines carry state a client
/// wrote and so stands to be lost.
const ROWS: [Row; 4] = [
    Row {
        case: "a hypervisor whose inventory holds no machine",
        machines: 0,
        tagged: &[],
    },
    Row {
        case: "one machine, none of it tagged by a client",
        machines: 1,
        tagged: &[],
    },
    Row {
        case: "one machine, tagged by a client",
        machines: 1,
        tagged: &[0],
    },
    Row {
        case: "three machines, the first and the last tagged by a client",
        machines: 3,
        tagged: &[0, 2],
    },
];

/// RULE (the behaviour half): deleting a hypervisor destroys the virtual-machine records of
/// ITS inventory and the client tags on them — every operation that resolves one reports none
/// afterwards — while the response names only the hypervisor, and the inventory of a
/// hypervisor the call did not name is left whole, tags included.
#[tokio::test]
async fn deleting_a_hypervisor_destroys_its_inventory_and_nothing_elses() {
    for (index, row) in ROWS.iter().enumerate() {
        let engine = build_engine();
        let router = build_router(&engine);

        let subject = import(&router, "hv-delete-scope", &format!("198.51.100.{index}")).await;
        let bystander = import(
            &router,
            "hv-delete-scope-other",
            &format!("198.51.100.1{index}"),
        )
        .await;

        let mut doomed = Vec::new();
        let mut spared = Vec::new();
        for machine in 0..row.machines {
            let path = format!("vm-{index}-{machine}");
            doomed.push(record_machine(
                &engine,
                &subject,
                &format!("{path}-doomed"),
                SystemTime::now(),
            ));
            spared.push(record_machine(
                &engine,
                &bystander,
                &format!("{path}-spared"),
                SystemTime::now(),
            ));
        }
        for tagged in row.tagged {
            tag(&router, &doomed[*tagged], CLIENT_TAG).await;
            tag(&router, &spared[*tagged], CLIENT_TAG).await;
        }

        // The machines the delete is measured against are machines this service REPORTS
        // before it: a record no reader resolved could not be lost by the call.
        for arn in doomed.iter().chain(spared.iter()) {
            let reply = get_machine(&router, arn).await;
            assert_eq!(
                reply.status, 200,
                "case {:?}: the fixture's machine {arn} must be reported before the delete, \
                 got {} {:?}",
                row.case, reply.status, reply.body
            );
        }

        let deleted = call(
            &router,
            "DeleteHypervisor",
            &json!({ "HypervisorArn": subject }),
        )
        .await;
        assert_eq!(
            (deleted.status, &deleted.body),
            (200, &json!({ "HypervisorArn": subject })),
            "case {:?}: the delete must succeed naming the hypervisor it removed and nothing \
             else, got {} {:?}",
            row.case,
            deleted.status,
            deleted.body
        );

        assert!(
            !hypervisor_is_stored(&engine, &subject),
            "case {:?}: the deleted hypervisor must be gone from the store",
            row.case
        );

        for arn in &doomed {
            assert!(
                !machine_is_stored(&engine, arn),
                "case {:?}: the machine {arn} was part of the deleted hypervisor's inventory, \
                 so the store must hold no record under it",
                row.case
            );
            let read = get_machine(&router, arn).await;
            assert_eq!(
                refusal_of(&read),
                missing_machine(),
                "case {:?}: GetVirtualMachine on {arn} must answer the one missing-machine \
                 refusal, got {} {:?}",
                row.case,
                read.status,
                read.body
            );
            let tags = list_tags(&router, arn).await;
            assert_eq!(
                refusal_of(&tags),
                missing_machine(),
                "case {:?}: ListTagsForResource on {arn} must answer the one missing-machine \
                 refusal — the tags went with the record — got {} {:?}",
                row.case,
                tags.status,
                tags.body
            );
        }

        assert_eq!(
            listed_machines(&router, &subject).await,
            Vec::<String>::new(),
            "case {:?}: the deleted hypervisor's inventory must be reported by nothing",
            row.case
        );

        // The other hypervisor's inventory is untouched: the delete reached the records of
        // the resource it named and no other's.
        assert_eq!(
            listed_machines(&router, &bystander).await,
            spared,
            "case {:?}: the hypervisor the call did not name must keep its whole inventory",
            row.case
        );
        for (position, arn) in spared.iter().enumerate() {
            let expected: BTreeMap<String, String> = if row.tagged.contains(&position) {
                [(CLIENT_TAG.0.to_string(), CLIENT_TAG.1.to_string())]
                    .into_iter()
                    .collect()
            } else {
                BTreeMap::new()
            };
            assert_eq!(
                persisted_client_tags(&engine, arn),
                expected,
                "case {:?}: the spared machine {arn} must keep exactly the tags a client wrote \
                 on it",
                row.case
            );
            let reply = list_tags(&router, arn).await;
            assert_eq!(
                (reply.status, reply.tags()),
                (200, expected),
                "case {:?}: the spared machine {arn} must still report its tags, got {} {:?}",
                row.case,
                reply.status,
                reply.body
            );
        }
    }
}

/// RULE (the other half of the span): a delete whose store call removes records of ONE class
/// destroys nothing else — deleting a gateway leaves every hypervisor and every machine of
/// every inventory where it was, so the scope each delete's own file states is the scope each
/// one really has.
#[tokio::test]
async fn deleting_a_gateway_destroys_no_record_of_another_class() {
    let engine = build_engine();
    let router = build_router(&engine);

    let gateway = create(&router, "gw-delete-scope").await;
    let hypervisor = import(&router, "hv-gateway-delete-scope", "198.51.100.200").await;
    let machines: Vec<String> = (0..3)
        .map(|machine| {
            record_machine(
                &engine,
                &hypervisor,
                &format!("vm-gateway-delete-{machine}"),
                SystemTime::now(),
            )
        })
        .collect();
    tag(&router, &machines[1], CLIENT_TAG).await;

    let deleted = call(&router, "DeleteGateway", &json!({ "GatewayArn": gateway })).await;
    assert_eq!(
        (deleted.status, &deleted.body),
        (200, &json!({ "GatewayArn": gateway })),
        "the gateway delete must succeed naming the gateway it removed, got {} {:?}",
        deleted.status,
        deleted.body
    );

    assert!(
        hypervisor_is_stored(&engine, &hypervisor),
        "case a gateway delete: a hypervisor is its own resource, so it must survive"
    );
    assert_eq!(
        listed_machines(&router, &hypervisor).await,
        machines,
        "case a gateway delete: no machine of any inventory may go with a gateway"
    );
    for (position, arn) in machines.iter().enumerate() {
        let reply = get_machine(&router, arn).await;
        assert_eq!(
            reply.status, 200,
            "case a gateway delete: the machine {arn} must still be reported, got {} {:?}",
            reply.status, reply.body
        );
        let expected: BTreeMap<String, String> = if position == 1 {
            [(CLIENT_TAG.0.to_string(), CLIENT_TAG.1.to_string())]
                .into_iter()
                .collect()
        } else {
            BTreeMap::new()
        };
        assert_eq!(
            persisted_client_tags(&engine, arn),
            expected,
            "case a gateway delete: the machine {arn} must keep exactly the tags a client wrote \
             on it"
        );
    }
}
