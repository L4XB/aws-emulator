// SPDX-License-Identifier: CC0-1.0

//! The NAMESPACED kernel parameters a container definition sets in its container, and the
//! namespaces that set is drawn from.
//!
//! # The rule this module implements
//!
//! `SystemControl` is "a list of namespaced kernel parameters to set in the container. This
//! parameter maps to `Sysctls` in the docker container create command", and
//! `SystemControl$namespace` is "the namespaced kernel parameter to set a `value` for" — a
//! parameter the container runtime can set INSIDE one container's namespaces rather than on
//! the kernel every container of the host shares. `SystemControl$value` publishes the whole
//! set those are drawn from:
//!
//! > Valid IPC namespace values: `"kernel.msgmax" | "kernel.msgmnb" | "kernel.msgmni" |
//! > "kernel.sem" | "kernel.shmall" | "kernel.shmmax" | "kernel.shmmni" |
//! > "kernel.shm_rmid_forced"`, and `Sysctls` that start with `"fs.mqueue.*"`
//! >
//! > Valid network namespace values: `Sysctls` that start with `"net.*"`. Only namespaced
//! > `Sysctls` that exist within the container starting with "net.* are accepted.
//!
//! So a namespace outside the IPC parameters that doc names and the two prefixes it publishes
//! ([`IPC_NAMESPACE_SYSTEM_CONTROLS`], [`SYSTEM_CONTROL_NAMESPACE_PREFIXES`]) names a kernel
//! parameter that is not the container's to set, and the registration carrying it is refused
//! rather than stored. Weighed before any revision is allocated, so a registration Amazon ECS
//! refuses advances the family's revision counter by nothing, and read off either container
//! shape this API declares — the plain `ContainerDefinition` and the daemon one, whose
//! `systemControls` member is the same.

use crate::ops::types::SystemControl;

/// The IPC-namespace kernel parameters `SystemControl$value` names one by one, in the order
/// that doc lists them — which is the order the REFUSAL enumerates them in
/// ([`system_control_namespace_message`]): each is a parameter of the IPC namespace a
/// container has of its own (or shares with its task), so setting it changes nothing outside
/// the task.
pub const IPC_NAMESPACE_SYSTEM_CONTROLS: &[&str] = &[
    "kernel.msgmax",
    "kernel.msgmnb",
    "kernel.msgmni",
    "kernel.sem",
    "kernel.shmall",
    "kernel.shmmax",
    "kernel.shmmni",
    "kernel.shm_rmid_forced",
];

/// The namespace PREFIX the same doc publishes for the POSIX message queues of the
/// container's own IPC namespace: "`Sysctls` that start with `fs.mqueue.*`".
pub const IPC_SYSTEM_CONTROL_PREFIX: &str = "fs.mqueue.";

/// The one it publishes for the parameters of the container's NETWORK namespace: "`Sysctls`
/// that start with `net.*`".
pub const NETWORK_SYSTEM_CONTROL_PREFIX: &str = "net.";

/// The two prefixes together, as the membership test reads them.
pub const SYSTEM_CONTROL_NAMESPACE_PREFIXES: &[&str] =
    &[IPC_SYSTEM_CONTROL_PREFIX, NETWORK_SYSTEM_CONTROL_PREFIX];

/// The remediation sentence Amazon ECS closes the refusal with, after a closing quote on the
/// namespace list: the caller is told WHICH value to put right and what to do with it.
///
/// RECORDED behaviour: the whole tail is fixed text.
const SYSTEM_CONTROL_NAMESPACE_REMEDIATION: &str = "'. Change the value and try again.";

/// `ClientException$message` for a `systemControls` entry naming a kernel parameter outside
/// the namespaces a container holds.
///
/// RECORDED behaviour: Amazon ECS states the member, the NAMESPACE the entry carried — the
/// value the caller has to put right — and the whole set it is weighed against, the two
/// published prefixes and then the IPC parameters
/// ([`IPC_NAMESPACE_SYSTEM_CONTROLS`]), and closes with the remediation sentence
/// ([`SYSTEM_CONTROL_NAMESPACE_REMEDIATION`]). The namespace is the only part the request
/// supplies; every other word of the sentence is fixed.
pub fn system_control_namespace_message(namespace: &str) -> String {
    format!(
        "The 'systemControls' namespace {namespace} must start with ipc prefix \
         '{IPC_SYSTEM_CONTROL_PREFIX}' or network prefix '{NETWORK_SYSTEM_CONTROL_PREFIX}' \
         or be one of: [{}]{SYSTEM_CONTROL_NAMESPACE_REMEDIATION}",
        IPC_NAMESPACE_SYSTEM_CONTROLS.join(", ")
    )
}

/// Whether `namespace` names a kernel parameter that belongs to a namespace the container
/// has of its own — one of the IPC parameters the doc names, or a parameter under one of the
/// prefixes it publishes.
///
/// The comparison is exact: a kernel parameter is addressed by its own name, so neither case
/// nor a prefix of one of the names stands for it.
pub fn is_namespaced_system_control(namespace: &str) -> bool {
    IPC_NAMESPACE_SYSTEM_CONTROLS.contains(&namespace)
        || SYSTEM_CONTROL_NAMESPACE_PREFIXES
            .iter()
            .any(|prefix| namespace.starts_with(prefix))
}

/// The refusal ONE container earns when its `systemControls` set a kernel parameter outside
/// the namespaces a container holds, or `None` when every entry names one of them.
///
/// The entries are walked in the order the request lists them. An entry that names NO
/// namespace at all sets nothing and is left alone: the member is optional on the shape, and
/// what the caller has to put right there is a missing value rather than a parameter the
/// container may not set.
pub fn system_controls_violation(controls: Option<&[SystemControl]>) -> Option<String> {
    let controls = controls?;
    controls
        .iter()
        .filter_map(|control| control.namespace.as_deref())
        .filter(|namespace| !namespace.is_empty())
        .find(|namespace| !is_namespaced_system_control(namespace))
        .map(system_control_namespace_message)
}

/// The `IpcMode` whose task SHARES the IPC namespace of the container instance under it, from
/// that enum (`crate::ops::types::IPC_MODE_VALUES`: `host`, `none`, `task`).
pub const IPC_MODE_HOST: &str = "host";

/// `ClientException$message` for a container that sets an IPC-namespace kernel parameter while
/// its task shares the instance's own IPC namespace.
///
/// RECORDED behaviour: the whole sentence is fixed text — it names the member and the mode,
/// the mode upper-cased as the sentence spells it, and carries neither the namespace the entry
/// set nor the container it was read off — and closes with the same remediation clause the
/// other `systemControls` refusal of this module does.
pub const HOST_IPC_SYSTEM_CONTROL_MESSAGE: &str =
    "Specifying 'systemControls' with an ipc namespace is not allowed when ipcMode is set to \
     'HOST'. Change the value and try again.";

/// Whether `namespace` names a kernel parameter of the container's IPC namespace — one of the
/// IPC parameters `SystemControl$value` names ([`IPC_NAMESPACE_SYSTEM_CONTROLS`]), or a
/// parameter under the prefix it publishes for that namespace ([`IPC_SYSTEM_CONTROL_PREFIX`]).
///
/// The network-namespace prefix is not among them: a parameter of the container's own network
/// namespace is set inside that container whatever IPC namespace its task shares.
pub fn is_ipc_namespace_system_control(namespace: &str) -> bool {
    IPC_NAMESPACE_SYSTEM_CONTROLS.contains(&namespace)
        || namespace.starts_with(IPC_SYSTEM_CONTROL_PREFIX)
}

/// The refusal ONE container earns for setting an IPC-namespace kernel parameter on a task
/// that shares the container instance's IPC namespace, or `None` when it sets none.
///
/// `RegisterTaskDefinition$ipcMode` is "the IPC resource namespace to use for the containers in
/// the task", and under [`IPC_MODE_HOST`] that namespace is the container INSTANCE's own, which
/// every task of that instance shares — so a parameter of it is no longer the container's to
/// set, and Amazon ECS refuses the registration rather than storing a revision that would write
/// into the instance's namespace. The parameters of the container's own NETWORK namespace are
/// untouched by the rule, whichever IPC mode the revision declares.
///
/// The entries are walked in the order the request lists them, and an entry that names no
/// namespace at all sets nothing — the reading every other rule of this module takes of it.
/// Weighed before any revision is allocated, so a registration Amazon ECS refuses advances the
/// family's revision counter by nothing.
pub fn host_ipc_system_controls_violation(
    ipc_mode: Option<&str>,
    controls: Option<&[SystemControl]>,
) -> Option<String> {
    if ipc_mode.map(str::trim) != Some(IPC_MODE_HOST) {
        return None;
    }
    controls?
        .iter()
        .filter_map(|control| control.namespace.as_deref())
        .any(is_ipc_namespace_system_control)
        .then(|| HOST_IPC_SYSTEM_CONTROL_MESSAGE.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `systemControls` entry.
    fn control(namespace: &str) -> SystemControl {
        SystemControl {
            namespace: Some(namespace.to_string()),
            value: Some("1".to_string()),
        }
    }

    /// RULE: the catalog is `SystemControl$value`'s own — every IPC parameter it names and
    /// anything under the two prefixes it publishes is accepted, including entries this
    /// suite's own defect did not cite, and everything else is refused.
    #[test]
    fn only_a_namespace_the_container_holds_is_accepted() {
        // (the namespace, whether a container may set it)
        let rows: &[(&str, bool)] = &[
            // Every IPC parameter the doc names, including ones no recording cited.
            ("kernel.msgmax", true),
            ("kernel.msgmnb", true),
            ("kernel.msgmni", true),
            ("kernel.sem", true),
            ("kernel.shmall", true),
            ("kernel.shmmax", true),
            ("kernel.shmmni", true),
            ("kernel.shm_rmid_forced", true),
            // The two published prefixes.
            ("fs.mqueue.msg_max", true),
            ("net.ipv4.tcp_keepalive_time", true),
            ("net.core.somaxconn", true),
            // Outside both: another kernel parameter, another file-system one, a
            // virtual-memory one, and a prefix spelled in the wrong case.
            ("kernel.shmmax_other", false),
            ("kernel.threads-max", false),
            ("fs.file-max", false),
            ("vm.max_map_count", false),
            ("NET.ipv4.ip_forward", false),
            ("abi.vsyscall32", false),
        ];
        for (namespace, allowed) in rows {
            let answer = system_controls_violation(Some(&[control(namespace)]));
            assert_eq!(
                answer.is_none(),
                *allowed,
                "case {namespace:?}: expected allowed == {allowed}, got {answer:?}"
            );
            if !*allowed {
                assert_eq!(
                    answer.as_deref(),
                    Some(system_control_namespace_message(namespace).as_str()),
                    "case {namespace:?}: expected the namespace's own sentence, got {answer:?}"
                );
            }
        }
    }

    /// RULE: the refusal is Amazon ECS's WHOLE sentence — the member, the namespace the
    /// request carried, the two published prefixes, the IPC parameters in the order
    /// `SystemControl$value` lists them, and the closing remediation clause. The namespace is
    /// the only part the request supplies; the expectation here is written out by hand, so a
    /// sentence that drifts from it (a clipped tail included) cannot pass.
    #[test]
    fn the_refusal_states_the_whole_sentence() {
        // Namespaces outside the catalog: a virtual-memory parameter, a file-system one, a
        // kernel one that is not among the IPC parameters, and a prefix in the wrong case.
        for namespace in [
            "vm.max_map_count",
            "fs.file-max",
            "kernel.threads-max",
            "NET.ipv4.ip_forward",
        ] {
            let expected = format!(
                "The 'systemControls' namespace {namespace} must start with ipc prefix \
                 'fs.mqueue.' or network prefix 'net.' or be one of: [kernel.msgmax, \
                 kernel.msgmnb, kernel.msgmni, kernel.sem, kernel.shmall, kernel.shmmax, \
                 kernel.shmmni, kernel.shm_rmid_forced]'. Change the value and try again."
            );
            let answer = system_controls_violation(Some(&[control(namespace)]));
            assert_eq!(
                answer.as_deref(),
                Some(expected.as_str()),
                "case {namespace:?}: expected {expected:?}, got {answer:?}"
            );
        }
    }

    /// RULE: the rule is about every entry of the list, and a container that declares no
    /// `systemControls` — or an entry naming no namespace — sets nothing.
    #[test]
    fn the_whole_list_is_weighed() {
        let mixed = [control("net.core.somaxconn"), control("vm.swappiness")];
        let answer = system_controls_violation(Some(&mixed));
        assert!(
            answer.is_some(),
            "case \"one entry past the catalog\": expected a refusal, got {answer:?}"
        );
        for (case, controls) in [
            ("no list at all", None),
            ("an empty list", Some(&[][..])),
            (
                "an entry naming no namespace",
                Some(
                    &[SystemControl {
                        namespace: None,
                        value: Some("1".to_string()),
                    }][..],
                ),
            ),
        ] {
            let answer = system_controls_violation(controls);
            assert!(
                answer.is_none(),
                "case {case:?}: expected no refusal, got {answer:?}"
            );
        }
    }

    /// RULE: a container may not set a kernel parameter of the IPC namespace when its task
    /// shares the container instance's own IPC namespace, and may set one of its network
    /// namespace under any mode.
    ///
    /// The rows differ along what the rule generalises over: the NAMESPACE the entry sets —
    /// every IPC parameter the doc names, the IPC prefix it publishes, and a network one — and
    /// the IPC mode the revision declares, including the modes that share no instance namespace
    /// and a revision that declares none.
    #[test]
    fn an_ipc_parameter_is_refused_while_the_task_shares_the_instance_namespace() {
        // The namespaces of the container's own IPC namespace, from `SystemControl$value`:
        // every parameter it names and one under the prefix it publishes.
        let ipc_namespaced: Vec<&str> = IPC_NAMESPACE_SYSTEM_CONTROLS
            .iter()
            .copied()
            .chain(["fs.mqueue.msg_max", "fs.mqueue.msgsize_max"])
            .collect();
        for namespace in &ipc_namespaced {
            let controls = [control(namespace)];
            let answer = host_ipc_system_controls_violation(Some(IPC_MODE_HOST), Some(&controls));
            assert_eq!(
                answer.as_deref(),
                Some(HOST_IPC_SYSTEM_CONTROL_MESSAGE),
                "case {namespace:?} under the host IPC namespace: expected the refusal, got \
                 {answer:?}"
            );
            // The other modes keep the namespace inside the task, so the parameter is the
            // container's to set.
            for mode in ["task", "none"] {
                let answer = host_ipc_system_controls_violation(Some(mode), Some(&controls));
                assert!(
                    answer.is_none(),
                    "case {namespace:?} under ipcMode {mode:?}: expected no refusal, got \
                     {answer:?}"
                );
            }
            let answer = host_ipc_system_controls_violation(None, Some(&controls));
            assert!(
                answer.is_none(),
                "case {namespace:?} with no ipcMode at all: expected no refusal, got {answer:?}"
            );
        }
        // A parameter of the container's own network namespace is not the rule's, whatever the
        // mode — and neither is a list that sets nothing.
        for (case, controls) in [
            (
                "a network-namespaced parameter",
                Some(vec![control("net.ipv4.tcp_keepalive_time")]),
            ),
            ("another network parameter", Some(vec![control("net.core.somaxconn")])),
            ("an empty list", Some(Vec::new())),
            ("no list at all", None),
        ] {
            let answer =
                host_ipc_system_controls_violation(Some(IPC_MODE_HOST), controls.as_deref());
            assert!(
                answer.is_none(),
                "case {case:?} under the host IPC namespace: expected no refusal, got {answer:?}"
            );
        }
        // And one IPC parameter beside a network one is still refused.
        let mixed = [
            control("net.core.somaxconn"),
            control("kernel.shmall"),
        ];
        let answer = host_ipc_system_controls_violation(Some(IPC_MODE_HOST), Some(&mixed));
        assert_eq!(
            answer.as_deref(),
            Some(HOST_IPC_SYSTEM_CONTROL_MESSAGE),
            "case \"one IPC parameter beside a network one\": expected the refusal, got \
             {answer:?}"
        );
    }
}
