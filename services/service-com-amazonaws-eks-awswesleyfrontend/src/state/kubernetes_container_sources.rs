// SPDX-License-Identifier: CC0-1.0

//! What a node MATERIALISES into one container of a pod out of the pod's own declarations:
//! the variables whose value comes from somewhere else, and the files a volume of an object
//! this cluster holds is readable as.
//!
//! # The rule this module implements
//!
//! A container does not read its configuration out of its image: the pod DECLARES where each
//! piece of it comes from, and the node puts that piece in the container before it starts the
//! program. Two declarations say so, and both are materialised here:
//!
//! * an environment entry whose value comes from elsewhere — `EnvVar.valueFrom` is "source for
//!   the environment variable's value", `EnvFromSource` "the source to populate environment
//!   variables in the container" — holds the value that source holds: a field of the pod
//!   itself (`fieldRef`, "selects a field of the pod"), or a key of a ConfigMap this cluster
//!   holds (`configMapKeyRef`, "selects a key of a ConfigMap"). An entry stating a literal
//!   `value` keeps it, and the entries a `envFrom` source carries are overridden by the
//!   container's own `env`, which is the order the node applies them in;
//! * a volume whose contents are an object of the cluster is READABLE in the container at the
//!   path it is mounted at: a ConfigMap volume "populate[s] a volume with the data of [a]
//!   ConfigMap", by default "using the keys … as file names", and `items` chooses the keys and
//!   names them ("if specified, only the specified keys will be projected into the specified
//!   paths"); the downward API volume holds each item's own `fieldRef` at the item's `path`.
//!   A mount that names a `subPath` ("path within the volume from which the container's volume
//!   should be mounted") makes exactly that one path readable AT the mount path, as a file.
//!
//! So a program inside the container reads the ConfigMap's value at its mount path, and a
//! variable the manifest sourced from the pod's own name carries the pod's name — both out of
//! objects this cluster already holds, and neither invented here.
//!
//! # What is materialised, and what is not
//!
//! The ONE reading of these declarations, taken while the store is held and then carried to
//! where a container's program is performed ([`super::kubernetes_container_run`]) and to a
//! command a client runs inside that container ([`super::kubernetes_pod_exec`]) — so the two
//! read the same files and the same environment, because they are the same container.
//!
//! A source this cluster holds no object for is materialised as nothing: a key no ConfigMap of
//! the namespace holds leaves the variable with the empty value a variable with no value has
//! and the file unwritten, which is what a container mounting a volume nothing was projected
//! into finds. The projected service account TOKENS of a volume are minted elsewhere, by the
//! plane that answers for them ([`super::kubernetes_container_aws_cli`]), and a `secret` source
//! names an object this cluster's API server holds no resource for, so nothing is materialised
//! for one rather than a value being invented for it.
//!
//! # Bounds
//!
//! How many ConfigMaps one pod's declarations pull into a run
//! ([`MAX_SOURCED_CONFIG_MAPS_PER_POD`]) and how many files one container's mounts materialise
//! ([`MAX_MOUNTED_FILES_PER_CONTAINER`]) are this emulator's own figures: the objects are a
//! caller's and are carried to the thread that performs the program, so what one pod can make
//! this process copy is bounded here rather than by what its manifest declared.

use ::std::collections::{BTreeMap, BTreeSet};

use super::kubernetes_objects::{NamespaceObject, PodObject};

/// How many of the namespace's ConfigMaps one pod's declarations pull into its run.
///
/// EMULATOR ceiling (see this module's header): the values are a caller's and each one is held
/// to the size a ConfigMap is stored at
/// ([`super::kubernetes_config_maps::MAX_CONFIG_MAP_BYTES`]), so how many of them one pod
/// carries is stated here.
pub const MAX_SOURCED_CONFIG_MAPS_PER_POD: usize = 16;

/// How many files one container's mounts materialise, and how many bytes they hold together.
///
/// EMULATOR ceilings, for the same reason: a ConfigMap holds as many keys as a caller put in
/// it, every one of them becomes a file of the container's tree, and a volume may name the
/// same object as many times as a manifest states it. Both are spent as the files are
/// COLLECTED ([`Budget`]), so nothing of a caller's object is copied past them.
pub const MAX_MOUNTED_FILES_PER_CONTAINER: usize = 128;
/// See [`MAX_MOUNTED_FILES_PER_CONTAINER`].
pub const MAX_MOUNTED_BYTES_PER_CONTAINER: usize = 1024 * 1024;

/// How many MOUNTS of one container are materialised, how many SOURCES of one volume are read,
/// and how many `env` entries of one container are resolved.
///
/// EMULATOR ceilings, for the same reason: each of those lists is as long as a caller wrote it
/// and each entry of it reaches a stored object, so how many of them one container's
/// declarations walk is stated here. They are far above what any pod declares.
pub const MAX_MATERIALIZED_MOUNTS_PER_CONTAINER: usize = 64;
/// See [`MAX_MATERIALIZED_MOUNTS_PER_CONTAINER`].
pub const MAX_SOURCES_PER_VOLUME: usize = 16;
/// See [`MAX_MATERIALIZED_MOUNTS_PER_CONTAINER`].
pub const MAX_ENV_ENTRIES_PER_CONTAINER: usize = 512;

/// How many VARIABLES one container's environment is materialised with, and how many bytes
/// they hold together.
///
/// EMULATOR ceilings, for the same reason: a container's `envFrom` names as many sources as a
/// caller wrote and each one carries every key of the object it names — under a prefix of its
/// own, so two sources naming one object do not overwrite each other — and the environment is
/// carried to the thread that performs the container's program. What one pod can make this
/// process copy is therefore stated here rather than by what its manifest declared, and it is
/// spent as the variables are COLLECTED ([`Budget`]).
pub const MAX_VARIABLES_PER_CONTAINER: usize = 512;
/// See [`MAX_VARIABLES_PER_CONTAINER`].
pub const MAX_VARIABLE_BYTES_PER_CONTAINER: usize = 256 * 1024;

/// What is LEFT of what one container may be materialised with: how many values and how many
/// bytes.
///
/// Carried THROUGH the walk rather than applied to its result, so a declaration naming one
/// stored object many times cannot make this process copy that object once per reference before
/// a ceiling is consulted: every value is weighed as it is taken, and the walk stops where the
/// budget does.
#[derive(Debug, Clone, Copy)]
struct Budget {
    values: usize,
    bytes: usize,
}

impl Budget {
    /// The budget one container's FILES are materialised under.
    #[must_use]
    fn for_files() -> Self {
        Self {
            values: MAX_MOUNTED_FILES_PER_CONTAINER,
            bytes: MAX_MOUNTED_BYTES_PER_CONTAINER,
        }
    }

    /// The budget one container's VARIABLES are materialised under.
    #[must_use]
    fn for_variables() -> Self {
        Self {
            values: MAX_VARIABLES_PER_CONTAINER,
            bytes: MAX_VARIABLE_BYTES_PER_CONTAINER,
        }
    }

    /// Whether nothing is left of it, which is where a walk stops.
    #[must_use]
    fn spent(&self) -> bool {
        self.values == 0
    }

    /// Take the pair `(name, value)` out of the budget, answering whether it fits: a pair past
    /// what is left is not taken, and the budget is then spent.
    fn take(&mut self, name: &str, value: &str) -> bool {
        let weight = name.len().saturating_add(value.len());
        if self.values == 0 || weight > self.bytes {
            self.values = 0;
            return false;
        }
        self.values -= 1;
        self.bytes -= weight;
        true
    }
}

/// ONE file a node materialised into a container: where it is readable inside the container and
/// what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountedFile {
    /// The absolute path inside the container, which is the mount path of the volume joined
    /// with the path the projection gives the value.
    pub path: String,
    /// The value itself, as the object the volume names holds it.
    pub contents: String,
}

/// What ONE pod's declarations are materialised OUT OF: the ConfigMaps of its own namespace it
/// names, and the fields of the pod itself the downward API answers.
///
/// A SNAPSHOT, read off the cluster while the store is held and then carried to where the
/// container's program is performed, exactly as the rest of a pod's run is
/// ([`super::kubernetes_container_run`]).
#[derive(Debug, Clone, Default)]
pub struct ContainerSources {
    /// The ConfigMaps the pod's declarations NAME, by name and then by key — the UTF-8 values
    /// of `data` beside the decoded bytes of `binaryData` that are themselves text.
    config_maps: BTreeMap<String, BTreeMap<String, String>>,
    /// The fields of the pod itself, by the `fieldPath` that selects each.
    fields: BTreeMap<String, String>,
    /// Its labels and annotations, which the bracketed selectors
    /// (`metadata.labels['key']`) choose one of.
    labels: BTreeMap<String, String>,
    annotations: BTreeMap<String, String>,
}

impl ContainerSources {
    /// What the pod `pod_name` of `namespace` materialises out of, read off the namespace it
    /// runs in.
    ///
    /// Only the ConfigMaps the pod's own declarations NAME are taken — the volumes it mounts
    /// and the variables it sources — so a namespace holding many of them copies none a pod
    /// does not read.
    #[must_use]
    pub fn of(
        held: &NamespaceObject,
        namespace: &str,
        pod_name: &str,
        pod: &PodObject,
    ) -> Self {
        let mut config_maps: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        for name in referenced_config_maps(&pod.spec) {
            if config_maps.len() >= MAX_SOURCED_CONFIG_MAPS_PER_POD {
                break;
            }
            let Some(object) = held.config_maps.get(&name) else {
                continue;
            };
            let mut values = object.data.clone();
            // "binaryData … contains the binary data", carried in the base64 the member
            // states and stored as that text: the bytes it decodes to are the file's, and
            // only the ones that are text at all can be a file of this session's tree.
            for (key, encoded) in &object.binary_data {
                let Ok(bytes) = ::aws_smithy_types::base64::decode(encoded) else {
                    continue;
                };
                if let Ok(text) = String::from_utf8(bytes) {
                    values.insert(key.clone(), text);
                }
            }
            config_maps.insert(name, values);
        }
        let mut fields: BTreeMap<String, String> = BTreeMap::new();
        fields.insert("metadata.name".to_string(), pod_name.to_string());
        fields.insert("metadata.namespace".to_string(), namespace.to_string());
        fields.insert("metadata.uid".to_string(), pod.uid.clone());
        fields.insert(
            "spec.serviceAccountName".to_string(),
            pod.service_account_name.clone(),
        );
        if let Some(node) = pod.node_name.as_deref() {
            fields.insert("spec.nodeName".to_string(), node.to_string());
        }
        // "status.podIP: the pod's IP address", which the cluster's networking plugin gave it:
        // a pod it has not addressed yet has none, so nothing is materialised for one.
        if let Some(address) = pod.address.as_ref() {
            fields.insert("status.podIP".to_string(), address.address.clone());
            fields.insert("status.podIPs".to_string(), address.address.clone());
        }
        Self {
            config_maps,
            fields,
            labels: pod.metadata.labels.clone(),
            annotations: pod.metadata.annotations.clone(),
        }
    }

    /// The environment ONE container runs with: the variables its `envFrom` sources carry,
    /// then its own `env` entries over them — each entry's literal value, or the value the
    /// source it names holds.
    ///
    /// The order is the node's: "when a key exists in multiple sources, the value associated
    /// with the last source will take precedence [and] values defined by an `env` with a
    /// duplicate key will take precedence", so an entry of `env` wins over the same name from
    /// a source.
    ///
    /// Held to [`MAX_VARIABLES_PER_CONTAINER`] and [`MAX_VARIABLE_BYTES_PER_CONTAINER`] as the
    /// variables are COLLECTED ([`Budget`]): the container's own entries are materialised FIRST
    /// of the two, so what a bound cuts off is what a source carried in bulk rather than what
    /// the container declared itself.
    #[must_use]
    pub fn variables(&self, container: &::serde_json::Value) -> BTreeMap<String, String> {
        let mut budget = Budget::for_variables();
        let mut variables: BTreeMap<String, String> = BTreeMap::new();
        // The container's OWN entries, resolved one at a time: a value is weighed before it is
        // held, so nothing of a stored object is copied past the budget.
        for entry in array(container.get("env"))
            .into_iter()
            .take(MAX_ENV_ENTRIES_PER_CONTAINER)
        {
            if budget.spent() {
                return variables;
            }
            let Some(name) = text(entry.get("name")).filter(|name| !name.is_empty()) else {
                continue;
            };
            let value = match text(entry.get("value")) {
                Some(value) => value,
                None => entry
                    .get("valueFrom")
                    .and_then(|source| self.sourced_value(source))
                    .unwrap_or_default(),
            };
            if budget.take(&name, &value) {
                variables.insert(name, value);
            }
        }
        // Then what its `envFrom` sources carry, under the prefix each states — a name the
        // container declared itself keeps the value it declared, which is the precedence the
        // node applies.
        for source in array(container.get("envFrom"))
            .into_iter()
            .take(MAX_SOURCES_PER_VOLUME)
        {
            if budget.spent() {
                return variables;
            }
            let prefix = text(source.get("prefix")).unwrap_or_default();
            let Some(values) = source
                .get("configMapRef")
                .and_then(|reference| text(reference.get("name")))
                .and_then(|named| self.config_maps.get(&named))
            else {
                continue;
            };
            for (key, value) in values {
                if budget.spent() {
                    return variables;
                }
                let name = format!("{prefix}{key}");
                if variables.contains_key(&name) {
                    continue;
                }
                if budget.take(&name, value) {
                    variables.insert(name, value.clone());
                }
            }
        }
        variables
    }

    /// The value ONE `valueFrom` source holds, and `None` for a source this cluster resolves
    /// nothing for: a field of the pod it holds no value for, a ConfigMap of another kind of
    /// object, and a key no ConfigMap of the namespace holds.
    #[must_use]
    fn sourced_value(&self, source: &::serde_json::Value) -> Option<String> {
        if let Some(reference) = source.get("fieldRef") {
            return self.field(&text(reference.get("fieldPath"))?);
        }
        let reference = source.get("configMapKeyRef")?;
        let named = text(reference.get("name"))?;
        let key = text(reference.get("key"))?;
        self.config_maps.get(&named)?.get(&key).cloned()
    }

    /// The field of the pod `path` selects: one of the pod's own fields, or the label or the
    /// annotation a bracketed selector names (`metadata.labels['app']`).
    #[must_use]
    fn field(&self, path: &str) -> Option<String> {
        if let Some(key) = bracketed(path, "metadata.labels") {
            return self.labels.get(&key).cloned();
        }
        if let Some(key) = bracketed(path, "metadata.annotations") {
            return self.annotations.get(&key).cloned();
        }
        self.fields.get(path).cloned()
    }

    /// The files ONE container of the pod `spec` mounts out of the objects this cluster holds:
    /// every ConfigMap and downward API volume the container carries a mount for, at the path
    /// that mount makes it readable at.
    ///
    /// Held to the files' own budget as they are COLLECTED
    /// ([`MAX_MOUNTED_FILES_PER_CONTAINER`], [`MAX_MOUNTED_BYTES_PER_CONTAINER`] and
    /// [`MAX_MATERIALIZED_MOUNTS_PER_CONTAINER`]): a value is weighed before it is held and the
    /// walk stops where the budget does, so a pod naming one stored object many times cannot
    /// make this process copy it once per reference.
    ///
    /// A container that mounts none reads none, which is what a pod declaring a volume no
    /// container of it mounts leaves.
    #[must_use]
    pub fn mounted_files(
        &self,
        spec: &::serde_json::Value,
        container: &::serde_json::Value,
    ) -> Vec<MountedFile> {
        // The pod's volumes BY NAME, resolved once: a mount names the volume it carries, so
        // the walk is one pass over each list rather than one pass over the volumes per mount.
        let volumes: BTreeMap<String, &::serde_json::Value> = array(spec.get("volumes"))
            .iter()
            .filter_map(|volume| Some((text(volume.get("name"))?, *volume)))
            .collect();
        let mut budget = Budget::for_files();
        let mut files: Vec<MountedFile> = Vec::new();
        for mount in array(container.get("volumeMounts"))
            .into_iter()
            .take(MAX_MATERIALIZED_MOUNTS_PER_CONTAINER)
        {
            if budget.spent() {
                return files;
            }
            let Some(name) = text(mount.get("name")) else {
                continue;
            };
            let Some(directory) = text(mount.get("mountPath")).filter(|path| !path.is_empty())
            else {
                continue;
            };
            let Some(volume) = volumes.get(&name) else {
                continue;
            };
            // "subPath: path within the volume from which the container's volume should be
            // mounted": exactly that one path of the volume is readable, AT the mount path
            // itself, so the mount point is a file rather than a directory.
            let under = text(mount.get("subPath")).filter(|under| !under.is_empty());
            let directory = directory.trim_end_matches('/').to_string();
            // The projection of this volume, produced WITHIN what is left of the budget: the
            // path each value is readable at is the one the mount makes it readable at, so the
            // pairs are weighed as the files they will be.
            let projected = self.projected_values(volume, &mut budget, |path| match &under {
                Some(under) => (path == *under).then(|| directory.clone()),
                None => Some(format!("{directory}/{}", path.trim_start_matches('/'))),
            });
            files.extend(
                projected
                    .into_iter()
                    .map(|(path, contents)| MountedFile { path, contents }),
            );
        }
        files
    }

    /// What ONE volume of the pod holds, as the `(path inside the container, value)` pairs a
    /// container reading it finds: the volume's own ConfigMap or downward API source, and every
    /// such source of a `projected` volume ("a projected volume maps several existing volume
    /// sources into the same directory").
    ///
    /// `at` says where a value projected at one path under the volume is READABLE, and answers
    /// `None` for a path this mount does not make readable at all — which is how a mount of one
    /// `subPath` takes exactly that path. Every pair is taken out of `budget` as it is
    /// produced, so nothing is copied past what is left of it.
    ///
    /// Empty for a volume of a kind nothing is materialised for — the service account tokens a
    /// projected volume asks for are minted by the plane that answers for them
    /// ([`super::kubernetes_container_aws_cli`]), and a `secret` source names an object this
    /// cluster's API server holds no resource for.
    #[must_use]
    fn projected_values(
        &self,
        volume: &::serde_json::Value,
        budget: &mut Budget,
        at: impl Fn(&str) -> Option<String>,
    ) -> Vec<(String, String)> {
        let mut sources: Vec<&::serde_json::Value> = Vec::new();
        sources.extend(volume.get("configMap"));
        sources.extend(volume.get("downwardAPI"));
        let projected = volume.get("projected");
        for source in array(projected.and_then(|held| held.get("sources")))
            .into_iter()
            .take(MAX_SOURCES_PER_VOLUME)
        {
            sources.extend(source.get("configMap"));
            sources.extend(source.get("downwardAPI"));
        }
        let mut values: Vec<(String, String)> = Vec::new();
        for source in sources {
            if budget.spent() {
                return values;
            }
            match text(source.get("name")) {
                // A ConfigMap source names the object it populates the volume with.
                Some(named) => {
                    self.put_config_map_values(&named, source, budget, &at, &mut values);
                }
                // A downward API source names no object: every item of it selects a field of
                // the pod itself.
                None => self.put_downward_values(source, budget, &at, &mut values),
            }
        }
        values
    }

    /// Put the pairs a ConfigMap `source` populates a volume with into `values`: every key of
    /// the object "using the keys … as file names", or exactly the keys `items` chooses, each at
    /// the `path` it states ("if specified, only the specified keys will be projected into the
    /// specified paths").
    ///
    /// Each pair is weighed against `budget` before it is held, and the walk stops where the
    /// budget does.
    fn put_config_map_values(
        &self,
        named: &str,
        source: &::serde_json::Value,
        budget: &mut Budget,
        at: &impl Fn(&str) -> Option<String>,
        values: &mut Vec<(String, String)>,
    ) {
        let Some(held) = self.config_maps.get(named) else {
            return;
        };
        let items = array(source.get("items"));
        if items.is_empty() {
            for (key, value) in held {
                if budget.spent() {
                    return;
                }
                put(at(key), value, budget, values);
            }
            return;
        }
        for item in items.into_iter().take(MAX_MOUNTED_FILES_PER_CONTAINER) {
            if budget.spent() {
                return;
            }
            let Some(key) = text(item.get("key")) else {
                continue;
            };
            let Some(value) = held.get(&key) else {
                continue;
            };
            // "path: the relative path of the file to map the key to", and the key's own name
            // for an item that states none.
            let path = text(item.get("path")).unwrap_or(key);
            put(at(&path), value, budget, values);
        }
    }

    /// Put the pairs a DOWNWARD API source populates a volume with into `values`: each item's
    /// own `fieldRef` at the `path` it names, which is how a pod makes a field of itself
    /// readable as a file.
    fn put_downward_values(
        &self,
        source: &::serde_json::Value,
        budget: &mut Budget,
        at: &impl Fn(&str) -> Option<String>,
        values: &mut Vec<(String, String)>,
    ) {
        for item in array(source.get("items"))
            .into_iter()
            .take(MAX_MOUNTED_FILES_PER_CONTAINER)
        {
            if budget.spent() {
                return;
            }
            let Some(path) = text(item.get("path")).filter(|path| !path.is_empty()) else {
                continue;
            };
            let Some(selected) = item
                .get("fieldRef")
                .and_then(|reference| text(reference.get("fieldPath")))
            else {
                continue;
            };
            let Some(held) = self.field(&selected) else {
                continue;
            };
            put(at(&path), &held, budget, values);
        }
    }
}

/// Hold `value` at `path` inside the container, where this mount makes it readable at one and
/// what is left of `budget` takes it.
fn put(
    path: Option<String>,
    value: &str,
    budget: &mut Budget,
    values: &mut Vec<(String, String)>,
) {
    let Some(path) = path else {
        return;
    };
    if budget.take(&path, value) {
        values.push((path, value.to_string()));
    }
}

/// The names of the ConfigMaps the pod `spec` DECLARES a source of: the volumes it populates
/// out of one and the variables its containers source from one.
///
/// In the order they are first named, so what a bound cuts off is the end of the pod's own
/// list rather than an arbitrary part of it.
#[must_use]
fn referenced_config_maps(spec: &::serde_json::Value) -> Vec<String> {
    let mut named: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut remember = |name: Option<String>| {
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            if seen.insert(name.clone()) {
                named.push(name);
            }
        }
    };
    for volume in array(spec.get("volumes")) {
        remember(
            volume
                .get("configMap")
                .and_then(|source| text(source.get("name"))),
        );
        for source in array(volume.get("projected").and_then(|held| held.get("sources"))) {
            remember(
                source
                    .get("configMap")
                    .and_then(|held| text(held.get("name"))),
            );
        }
    }
    for member in ["containers", "initContainers"] {
        for container in array(spec.get(member)) {
            for entry in array(container.get("env")) {
                remember(
                    entry
                        .get("valueFrom")
                        .and_then(|source| source.get("configMapKeyRef"))
                        .and_then(|reference| text(reference.get("name"))),
                );
            }
            for source in array(container.get("envFrom")) {
                remember(
                    source
                        .get("configMapRef")
                        .and_then(|reference| text(reference.get("name"))),
                );
            }
        }
    }
    named
}

/// The entries of the array `member` holds, and none for a member holding anything else.
#[must_use]
fn array(member: Option<&::serde_json::Value>) -> Vec<&::serde_json::Value> {
    member
        .and_then(::serde_json::Value::as_array)
        .map(|held| held.iter().collect())
        .unwrap_or_default()
}

/// The text `member` holds, and `None` for a member holding anything else.
#[must_use]
fn text(member: Option<&::serde_json::Value>) -> Option<String> {
    member
        .and_then(::serde_json::Value::as_str)
        .map(str::to_string)
}

/// The key a BRACKETED field selector names under `member` (`metadata.labels['app']`), and
/// `None` for a path that is not one of them — the quotes are either of the two a selector is
/// written with.
#[must_use]
fn bracketed(path: &str, member: &str) -> Option<String> {
    let inside = path
        .strip_prefix(member)?
        .strip_prefix('[')?
        .strip_suffix(']')?;
    Some(
        inside
            .trim_matches(|quote| quote == '\'' || quote == '"')
            .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the environment table: the case, the container as the manifest declares it,
    /// and the `(name, value)` pairs its environment must hold.
    type EnvironmentRow<'row> = (&'row str, ::serde_json::Value, &'row [(&'row str, &'row str)]);

    /// One row of the volume table: the case, the pod's spec, the container, and the
    /// `(path, contents)` pairs the container must read.
    type VolumeRow<'row> = (
        &'row str,
        ::serde_json::Value,
        ::serde_json::Value,
        &'row [(&'row str, &'row str)],
    );

    /// The sources of a pod that declares nothing, which is what every row below starts from.
    fn sources() -> ContainerSources {
        ContainerSources {
            config_maps: BTreeMap::from([(
                "site".to_string(),
                BTreeMap::from([
                    ("index.html".to_string(), "served".to_string()),
                    ("greeting".to_string(), "hello".to_string()),
                ]),
            )]),
            fields: BTreeMap::from([
                ("metadata.name".to_string(), "reader-7f9".to_string()),
                ("metadata.namespace".to_string(), "team".to_string()),
                ("status.podIP".to_string(), "10.0.1.7".to_string()),
            ]),
            labels: BTreeMap::from([("app".to_string(), "web".to_string())]),
            annotations: BTreeMap::default(),
        }
    }

    /// RULE: a variable whose value comes from elsewhere holds the value that source holds —
    /// a field of the pod, a key of a ConfigMap — and the empty value for a source this
    /// cluster resolves nothing for; a literal value is kept as declared.
    #[test]
    fn a_sourced_variable_holds_the_value_its_source_holds() {
        let rows: &[EnvironmentRow<'_>] = &[
            (
                "a literal value",
                ::serde_json::json!({ "env": [{ "name": "MODE", "value": "live" }] }),
                &[("MODE", "live")],
            ),
            (
                "the pod's own name",
                ::serde_json::json!({
                    "env": [{
                        "name": "POD_NAME",
                        "valueFrom": { "fieldRef": { "fieldPath": "metadata.name" } },
                    }],
                }),
                &[("POD_NAME", "reader-7f9")],
            ),
            (
                "the pod's address",
                ::serde_json::json!({
                    "env": [{
                        "name": "POD_IP",
                        "valueFrom": { "fieldRef": { "fieldPath": "status.podIP" } },
                    }],
                }),
                &[("POD_IP", "10.0.1.7")],
            ),
            (
                "a label of the pod, by its bracketed selector",
                ::serde_json::json!({
                    "env": [{
                        "name": "APP",
                        "valueFrom": {
                            "fieldRef": { "fieldPath": "metadata.labels['app']" },
                        },
                    }],
                }),
                &[("APP", "web")],
            ),
            (
                "a key of a ConfigMap",
                ::serde_json::json!({
                    "env": [{
                        "name": "GREETING",
                        "valueFrom": {
                            "configMapKeyRef": { "name": "site", "key": "greeting" },
                        },
                    }],
                }),
                &[("GREETING", "hello")],
            ),
            (
                "a key no ConfigMap of the namespace holds",
                ::serde_json::json!({
                    "env": [{
                        "name": "MISSING",
                        "valueFrom": {
                            "configMapKeyRef": { "name": "site", "key": "absent" },
                        },
                    }],
                }),
                &[("MISSING", "")],
            ),
            (
                "every key of a ConfigMap, under the prefix the source states",
                ::serde_json::json!({
                    "envFrom": [{ "prefix": "SITE_", "configMapRef": { "name": "site" } }],
                }),
                &[("SITE_greeting", "hello"), ("SITE_index.html", "served")],
            ),
            (
                "a declared entry over the same name from a source",
                ::serde_json::json!({
                    "envFrom": [{ "configMapRef": { "name": "site" } }],
                    "env": [{ "name": "greeting", "value": "mine" }],
                }),
                &[("greeting", "mine"), ("index.html", "served")],
            ),
        ];
        let sources = sources();
        for (case, container, expected) in rows {
            let variables = sources.variables(container);
            for (name, value) in *expected {
                let held = variables.get(*name).map(String::as_str);
                assert_eq!(
                    held,
                    Some(*value),
                    "case {case:?}: expected {name}={value:?}, got {held:?}"
                );
            }
        }
    }

    /// RULE: a volume populated out of an object this cluster holds is readable in every
    /// container that mounts it, at the mount path, under the names the projection gives its
    /// values.
    #[test]
    fn a_mounted_volume_is_readable_at_its_mount_path() {
        let rows: &[VolumeRow<'_>] = &[
            (
                "every key of the ConfigMap, by its own name",
                ::serde_json::json!({
                    "volumes": [{ "name": "site", "configMap": { "name": "site" } }],
                }),
                ::serde_json::json!({
                    "volumeMounts": [{ "name": "site", "mountPath": "/etc/site" }],
                }),
                &[
                    ("/etc/site/index.html", "served"),
                    ("/etc/site/greeting", "hello"),
                ],
            ),
            (
                "only the keys the items choose, at the paths they name",
                ::serde_json::json!({
                    "volumes": [{
                        "name": "site",
                        "configMap": {
                            "name": "site",
                            "items": [{ "key": "index.html", "path": "pages/index.html" }],
                        },
                    }],
                }),
                ::serde_json::json!({
                    "volumeMounts": [{ "name": "site", "mountPath": "/www/" }],
                }),
                &[("/www/pages/index.html", "served")],
            ),
            (
                "one path of the volume, at the mount path itself",
                ::serde_json::json!({
                    "volumes": [{ "name": "site", "configMap": { "name": "site" } }],
                }),
                ::serde_json::json!({
                    "volumeMounts": [{
                        "name": "site",
                        "mountPath": "/www/index.html",
                        "subPath": "index.html",
                    }],
                }),
                &[("/www/index.html", "served")],
            ),
            (
                "a ConfigMap source of a projected volume",
                ::serde_json::json!({
                    "volumes": [{
                        "name": "mixed",
                        "projected": {
                            "sources": [
                                { "configMap": { "name": "site" } },
                                { "serviceAccountToken": { "path": "token" } },
                            ],
                        },
                    }],
                }),
                ::serde_json::json!({
                    "volumeMounts": [{ "name": "mixed", "mountPath": "/var/run/site" }],
                }),
                &[("/var/run/site/greeting", "hello")],
            ),
            (
                "a field of the pod, as the file a downward API item names",
                ::serde_json::json!({
                    "volumes": [{
                        "name": "podinfo",
                        "downwardAPI": {
                            "items": [{
                                "path": "name",
                                "fieldRef": { "fieldPath": "metadata.name" },
                            }],
                        },
                    }],
                }),
                ::serde_json::json!({
                    "volumeMounts": [{ "name": "podinfo", "mountPath": "/etc/podinfo" }],
                }),
                &[("/etc/podinfo/name", "reader-7f9")],
            ),
        ];
        let sources = sources();
        for (case, spec, container, expected) in rows {
            let files = sources.mounted_files(spec, container);
            for (path, contents) in *expected {
                let held = files
                    .iter()
                    .find(|file| file.path == *path)
                    .map(|file| file.contents.as_str());
                assert_eq!(
                    held,
                    Some(*contents),
                    "case {case:?}: expected {path} to hold {contents:?}, got {held:?}"
                );
            }
        }
        // A volume of a kind nothing is materialised for, and a container that mounts no
        // volume at all, read nothing: no file is invented for either.
        let token_only = sources.mounted_files(
            &::serde_json::json!({
                "volumes": [{
                    "name": "token",
                    "projected": {
                        "sources": [{ "serviceAccountToken": { "path": "token" } }],
                    },
                }],
            }),
            &::serde_json::json!({
                "volumeMounts": [{ "name": "token", "mountPath": "/var/run/token" }],
            }),
        );
        assert!(
            token_only.is_empty(),
            "case \"a volume this module materialises nothing for\": expected no file, got \
             {token_only:?}"
        );
        let unmounted = sources.mounted_files(
            &::serde_json::json!({
                "volumes": [{ "name": "site", "configMap": { "name": "site" } }],
            }),
            &::serde_json::json!({}),
        );
        assert!(
            unmounted.is_empty(),
            "case \"a volume no container mounts\": expected no file, got {unmounted:?}"
        );
    }

    /// RULE: what one container is materialised with is held to this service's own figures as
    /// it is COLLECTED — so a pod that names one stored object many times, or asks for more
    /// values than the budget holds, cannot make this process copy more than the budget.
    #[test]
    fn what_one_container_is_materialised_with_is_held_to_its_budget() {
        // A ConfigMap of many keys, each holding a value of its own.
        let keys: BTreeMap<String, String> = (0..MAX_MOUNTED_FILES_PER_CONTAINER * 4)
            .map(|at| (format!("key-{at:04}"), "x".repeat(64)))
            .collect();
        let sources = ContainerSources {
            config_maps: BTreeMap::from([("bulk".to_string(), keys)]),
            fields: BTreeMap::from([("metadata.name".to_string(), "reader".to_string())]),
            labels: BTreeMap::default(),
            annotations: BTreeMap::default(),
        };
        // One volume naming the same object through many projected sources, mounted many
        // times: every file is weighed as it is taken, so the budget bounds the whole of it.
        let repeated: Vec<::serde_json::Value> = (0..MAX_SOURCES_PER_VOLUME * 4)
            .map(|_| ::serde_json::json!({ "configMap": { "name": "bulk" } }))
            .collect();
        let spec = ::serde_json::json!({
            "volumes": [{ "name": "bulk", "projected": { "sources": repeated } }],
        });
        let mounts: Vec<::serde_json::Value> = (0..MAX_MATERIALIZED_MOUNTS_PER_CONTAINER * 4)
            .map(|at| ::serde_json::json!({ "name": "bulk", "mountPath": format!("/etc/at{at}") }))
            .collect();
        let files = sources.mounted_files(&spec, &::serde_json::json!({ "volumeMounts": mounts }));
        assert!(
            files.len() <= MAX_MOUNTED_FILES_PER_CONTAINER,
            "case \"a volume naming one object many times\": expected at most \
             {MAX_MOUNTED_FILES_PER_CONTAINER} files, got {}",
            files.len()
        );
        let held: usize = files
            .iter()
            .map(|file| file.path.len().saturating_add(file.contents.len()))
            .sum();
        assert!(
            held <= MAX_MOUNTED_BYTES_PER_CONTAINER,
            "case \"a volume naming one object many times\": expected at most \
             {MAX_MOUNTED_BYTES_PER_CONTAINER} bytes, got {held}"
        );
        // The same for the ENVIRONMENT: many sources of one object, and many entries of the
        // container's own.
        let from: Vec<::serde_json::Value> = (0..MAX_SOURCES_PER_VOLUME * 4)
            .map(|at| {
                ::serde_json::json!({
                    "prefix": format!("P{at}_"),
                    "configMapRef": { "name": "bulk" },
                })
            })
            .collect();
        let env: Vec<::serde_json::Value> = (0..MAX_ENV_ENTRIES_PER_CONTAINER * 4)
            .map(|at| {
                ::serde_json::json!({
                    "name": format!("V{at}"),
                    "valueFrom": { "configMapKeyRef": { "name": "bulk", "key": "key-0000" } },
                })
            })
            .collect();
        let variables = sources.variables(&::serde_json::json!({ "env": env, "envFrom": from }));
        assert!(
            variables.len() <= MAX_VARIABLES_PER_CONTAINER,
            "case \"an environment sourced many times over\": expected at most \
             {MAX_VARIABLES_PER_CONTAINER} variables, got {}",
            variables.len()
        );
        let held: usize = variables
            .iter()
            .map(|(name, value)| name.len().saturating_add(value.len()))
            .sum();
        assert!(
            held <= MAX_VARIABLE_BYTES_PER_CONTAINER,
            "case \"an environment sourced many times over\": expected at most \
             {MAX_VARIABLE_BYTES_PER_CONTAINER} bytes, got {held}"
        );
    }
}
