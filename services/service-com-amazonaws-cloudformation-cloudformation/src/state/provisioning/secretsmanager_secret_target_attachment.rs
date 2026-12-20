// SPDX-License-Identifier: CC0-1.0

//! `AWS::SecretsManager::SecretTargetAttachment`: the CONNECTION DETAILS of a database a stack
//! writes into the secret that holds its credentials, written in AWS Secrets Manager itself.
//!
//! The type is no entity of Secrets Manager's own: it is the ATTACHMENT between the secret its
//! `SecretId` names and the database its `TargetId`/`TargetType` name, and what the attachment
//! IS is the connection details of that database carried in the secret's own value — "Secrets
//! Manager adds the connection details to the secret" — so the resource exists exactly when the
//! secret really holds them.
//!
//! ## Why the details are really written
//!
//! This resource exists so an application can read ONE secret and get both the credentials and
//! where to connect: the canonical database-plus-secret pattern hands the attachment's `Ref` to
//! a function, a task definition or an IAM policy, and the reader then connects to the `host`
//! and `port` the secret carries. A stack that reported this resource created while nothing
//! wrote them leaves a secret holding a user name and a password and no address at all, so
//! every reader of the documented pattern is unable to connect.
//!
//! ## What the create writes, and what the delete takes away
//!
//! The details are MERGED into the value the secret already holds, as a new `AWSCURRENT`
//! version: the keys the secret was created with (`username` and `password`) stay exactly as
//! they are, and the ones the attachment contributes are added beside them — `engine`, `host`,
//! `port` and the target's own identifier. They are read off the service that OWNS the target
//! rather than computed here, because they are the address a client really dials. Removing the
//! attachment takes exactly those keys away again, leaving the secret with the value it carried
//! before.
//!
//! A secret whose value does not carry both `username` and `password` is no secret a target can
//! be attached to, and the create is refused for it rather than writing an address into a value
//! nothing can authenticate with.
//!
//! It lives beside [`super::secretsmanager_secret`] and is reached through the same seam
//! ([`super::Owner`]), for the reason that module records.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{
    call_query, call_query_as, call_secretsmanager, xml_scalar_children, Created, Readiness,
    Refusal, Removal,
};
use crate::state::provisioner::docdb_resources::DOCDB_SDK_SERVICE;
use crate::state::provisioner::{RDS_API_VERSION, RDS_SIGNING_NAME};
use crate::state::StoredResource;

/// The resource type this module provisions, as [`crate::state::template`] names it: the
/// identifier of a resource of this type is the ARN of the secret it attaches a target to
/// (`identity_is_service_assigned`), which no naming rule here could compute.
pub(super) use crate::state::template::SECRETSMANAGER_SECRET_TARGET_ATTACHMENT;

/// The error code Secrets Manager answers for a secret it does not hold
/// (`ResourceNotFoundException`, the modelled refusal of its reads and writes), which is what
/// says a removal has nothing left to take away.
const SECRET_NOT_FOUND: &str = "ResourceNotFoundException";

/// The code a refusal of this module's own carries for a declaration naming a target whose
/// connection details this emulator cannot read: the same one the catalogue's arms use.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// The code a refusal carries for a declaration that leaves out a property the type requires,
/// and for a secret no target may be attached to.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The code a refusal carries where an owning service answered without a value this resource
/// cannot be made without.
const INTERNAL_FAILURE: &str = "InternalFailure";

/// The property naming the secret the details are written into, which is every Secrets Manager
/// call's own `SecretId` member and this resource's identity.
const SECRET_ID: &str = "SecretId";

/// The property naming the database the details are read off.
const TARGET_ID: &str = "TargetId";

/// The property naming WHICH KIND of database that is, which decides the read that reports it
/// and the identifier key the secret carries ([`Target`]).
const TARGET_TYPE: &str = "TargetType";

/// Every property `AWS::SecretsManager::SecretTargetAttachment` publishes. A declared property
/// this list does not carry is REFUSED rather than dropped, so an attachment is never reported
/// as made with less than its declaration asked for.
///
/// Source: the type's own property set, all three published "Required: Yes".
const ATTACHMENT_PROPERTIES: &[&str] = &[SECRET_ID, TARGET_ID, TARGET_TYPE];

/// The attribute the type publishes, which is the ARN of the secret the target was attached to
/// — the same value `Ref` returns for the resource.
pub(crate) const ID_ATTRIBUTE: &str = "Id";

/// The key the merged value carries the target's ENGINE under.
const ENGINE_KEY: &str = "engine";
/// The key it carries the address a client dials under.
const HOST_KEY: &str = "host";
/// The key it carries that address's port under, as a JSON NUMBER — the port is a number
/// wherever the owning service reports one.
const PORT_KEY: &str = "port";
/// The two keys a secret a target may be attached to has to carry already.
const USERNAME_KEY: &str = "username";
/// See [`USERNAME_KEY`].
const PASSWORD_KEY: &str = "password";

/// The read that reports a DB INSTANCE, and the element it reports one under.
const DESCRIBE_DB_INSTANCES: &str = "DescribeDBInstances";
/// See [`DESCRIBE_DB_INSTANCES`].
const DB_INSTANCE_ELEMENT: &str = "DBInstance";
/// The member an instance is addressed and reported by, which is also the key the merged value
/// carries it under, lower-camel-cased as every key of that value is.
const DB_INSTANCE_IDENTIFIER: &str = "DBInstanceIdentifier";
/// See [`DB_INSTANCE_IDENTIFIER`].
const DB_INSTANCE_IDENTIFIER_KEY: &str = "dbInstanceIdentifier";

/// The read that reports a DB CLUSTER, and the element it reports one under.
const DESCRIBE_DB_CLUSTERS: &str = "DescribeDBClusters";
/// See [`DESCRIBE_DB_CLUSTERS`].
const DB_CLUSTER_ELEMENT: &str = "DBCluster";
/// The member a cluster is addressed and reported by, and the key the merged value carries it
/// under.
const DB_CLUSTER_IDENTIFIER: &str = "DBClusterIdentifier";
/// See [`DB_CLUSTER_IDENTIFIER`].
const DB_CLUSTER_IDENTIFIER_KEY: &str = "dbClusterIdentifier";

/// The member every one of these reads reports the engine under.
const ENGINE_MEMBER: &str = "Engine";

/// The STRUCTURE a DB instance reports its address under, whose `Address` is "the DNS address
/// of the DB instance" and whose `Port` is "the port that the database engine is listening on"
/// (`smithy_query(query="shape",shape="Endpoint")`).
const ENDPOINT_ELEMENT: &str = "Endpoint";
/// See [`ENDPOINT_ELEMENT`].
const ADDRESS_MEMBER: &str = "Address";
/// The member a cluster reports its port under, a scalar member of the cluster itself where an
/// instance reports it inside the structure above (`smithy_query(query="shape",
/// shape="DBCluster")`).
const PORT_MEMBER: &str = "Port";

/// The member every write of a secret's new version is staked under, and how many characters
/// this provider mints one with: the modelled `ClientRequestTokenType`'s own shortest length
/// (32..64, `smithy_query(query="operation",operation="PutSecretValue")`).
const CLIENT_REQUEST_TOKEN: &str = "ClientRequestToken";
/// See [`CLIENT_REQUEST_TOKEN`].
const CLIENT_REQUEST_TOKEN_CHARACTERS: usize = 32;

/// The member a secret's value travels in.
const SECRET_STRING: &str = "SecretString";
/// The member a secret's own ARN is reported under.
const ARN_MEMBER: &str = "ARN";

/// WHICH KIND of database a declaration's `TargetType` names: the read that reports it, the
/// member it is addressed by, and where in that answer its address stands.
///
/// Source: the type's own `TargetType` property, whose published values name a DB instance or a
/// DB cluster of Amazon RDS or of Amazon DocumentDB. A value outside this catalogue names a
/// target whose connection details nothing here reads, so a declaration carrying one is REFUSED
/// rather than reported as an attachment that wrote nothing ([`of`](Target::of)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// `AWS::RDS::DBInstance`.
    RdsInstance,
    /// `AWS::RDS::DBCluster`.
    RdsCluster,
    /// `AWS::DocDB::DBInstance`.
    DocDbInstance,
    /// `AWS::DocDB::DBCluster`.
    DocDbCluster,
}

impl Target {
    /// The target one `TargetType` names, or `None` for a value this module reads no
    /// connection details for.
    fn of(target_type: &str) -> Option<Self> {
        match target_type {
            "AWS::RDS::DBInstance" => Some(Self::RdsInstance),
            "AWS::RDS::DBCluster" => Some(Self::RdsCluster),
            "AWS::DocDB::DBInstance" => Some(Self::DocDbInstance),
            "AWS::DocDB::DBCluster" => Some(Self::DocDbCluster),
            _ => None,
        }
    }

    /// Whether the target is a CLUSTER, which reports its address flat where an instance
    /// reports it inside its own `Endpoint` structure.
    fn is_cluster(self) -> bool {
        matches!(self, Self::RdsCluster | Self::DocDbCluster)
    }

    /// The read that reports this kind of target.
    fn describe(self) -> &'static str {
        if self.is_cluster() {
            DESCRIBE_DB_CLUSTERS
        } else {
            DESCRIBE_DB_INSTANCES
        }
    }

    /// The element that read reports the target under.
    fn element(self) -> &'static str {
        if self.is_cluster() {
            DB_CLUSTER_ELEMENT
        } else {
            DB_INSTANCE_ELEMENT
        }
    }

    /// The member the target is addressed and reported by.
    fn identifier_member(self) -> &'static str {
        if self.is_cluster() {
            DB_CLUSTER_IDENTIFIER
        } else {
            DB_INSTANCE_IDENTIFIER
        }
    }

    /// The key the merged value carries that identifier under.
    fn identifier_key(self) -> &'static str {
        if self.is_cluster() {
            DB_CLUSTER_IDENTIFIER_KEY
        } else {
            DB_INSTANCE_IDENTIFIER_KEY
        }
    }

    /// The name the provider of this type reports the called control plane under, for the two
    /// Amazon DocumentDB kinds, which share Amazon RDS's front door and whose calls nothing on
    /// the wire tells apart ([`call_query_as`]).
    fn sdk_service(self) -> Option<&'static str> {
        match self {
            Self::DocDbInstance | Self::DocDbCluster => Some(DOCDB_SDK_SERVICE),
            Self::RdsInstance | Self::RdsCluster => None,
        }
    }

    /// Every key of the merged value this kind of target CONTRIBUTES — the set a removal takes
    /// away again, and the set a re-pointed attachment replaces.
    fn written_keys(self) -> [&'static str; 4] {
        [ENGINE_KEY, HOST_KEY, PORT_KEY, self.identifier_key()]
    }
}

/// Write the connection details of the database an `AWS::SecretsManager::SecretTargetAttachment`
/// names into the secret it names — so a client that read the ARN the stack published gets the
/// credentials AND the address to use them at.
///
/// `Err` is the refusal the resource fails with: a target the owning service does not hold, a
/// secret Secrets Manager does not hold, or a secret whose value no target may be attached to.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let declaration = Declaration::read(&resource.properties)?;
    let connection = declaration.connection_details(ctx, region).await?;
    let (arn, held) = declaration.attached_value(ctx, region).await?;
    let merged = merge(&held, &connection, &[]);
    put_value(ctx, region, &arn, &merged, &resource.logical_id).await?;
    // The attachment's physical resource id IS the ARN of the secret it attached a target to:
    // "Ref returns the ARN of the secret", which is also the one attribute the type publishes
    // and the handle every consumer of the stack's output calls Secrets Manager with.
    let mut attributes = BTreeMap::new();
    attributes.insert(ID_ATTRIBUTE.to_string(), arn.clone());
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// An attachment is made the moment the write of the merged value answers: `GetSecretValue`
/// reads that version from then on, so nothing about it is still coming up.
pub(super) fn readiness() -> Readiness {
    Readiness::Ready
}

/// The write that takes the details away answers as it is made, so a removal has nothing left
/// to wait for.
pub(super) fn removal() -> Removal {
    Removal::Gone
}

/// Apply a CHANGED declaration to the attachment the stack has: the details of the target the
/// declaration NOW names replace the ones it wrote before, in the same secret.
///
/// `Ok(None)` is a change this cannot make: a declaration naming another SECRET asks for an
/// attachment to a different secret, which is a different resource — the secret IS this
/// resource's identity — so the deployment replaces it rather than reporting a success that
/// left the first secret carrying the details.
pub(super) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let declaration = Declaration::read(declared)?;
    let connection = declaration.connection_details(ctx, region).await?;
    let (arn, held) = declaration.attached_value(ctx, region).await?;
    if arn != resource.physical_resource_id {
        return Ok(None);
    }
    // The keys the declaration in force until now contributed are taken away as the new ones
    // are written, so an attachment re-pointed at a CLUSTER does not leave the instance
    // identifier of the target it no longer names behind.
    let superseded = Declaration::read(&resource.properties)
        .map(|before| before.target.written_keys())
        .unwrap_or_else(|_| declaration.target.written_keys());
    let merged = merge(&held, &connection, &superseded);
    put_value(ctx, region, &arn, &merged, &resource.logical_id).await?;
    Ok(Some(Created::default()))
}

/// Take the connection details this attachment wrote out of the secret again, leaving the value
/// the secret carried before it was made.
///
/// Only the keys this type CONTRIBUTES are taken away: the credentials the secret's own resource
/// put there are no part of the attachment, and a stack that drops the attachment keeps the
/// secret it declared. A secret Secrets Manager no longer holds is already in the state the
/// removal asks for, judged on that service's own not-found CODE and never on a message, and a
/// value the attachment never reached (one the create refused) has nothing of its in it.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    // Read off the RECORD of what was deployed rather than re-validated: a declaration this
    // module refused wrote nothing, so there is nothing of it to take away.
    let Ok(declaration) = Declaration::read(&resource.properties) else {
        return Ok(());
    };
    let read = match read_value(ctx, region, &declaration.secret_id).await {
        Ok(Some(read)) => read,
        Ok(None) => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    let (arn, held) = read;
    let Some(held) = held else {
        return Ok(());
    };
    let stripped = merge(&held, &Map::new(), &declaration.target.written_keys());
    put_value(ctx, region, &arn, &stripped, &resource.logical_id).await
}

/// One declaration of this type, read into the three things every call of this module takes.
#[derive(Debug, Clone)]
struct Declaration {
    /// The secret the details are written into.
    secret_id: String,
    /// The database they are read off.
    target_id: String,
    /// Which kind of database that is.
    target: Target,
}

impl Declaration {
    /// The declaration as this module's calls take it, or the refusal a declaration that names
    /// no secret, no target or a target kind this emulator reads no details for earns — the
    /// model validation a provider runs before it calls anybody, so nothing is asked of either
    /// service for one.
    fn read(properties: &Value) -> Result<Self, Refusal> {
        if let Value::Object(declared) = properties {
            if let Some(property) = declared
                .keys()
                .find(|property| !ATTACHMENT_PROPERTIES.contains(&property.as_str()))
            {
                return Err(Refusal {
                    code: NOT_IMPLEMENTED.to_string(),
                    message: format!(
                        "this emulator does not apply the {property} property of \
                         {SECRETSMANAGER_SECRET_TARGET_ATTACHMENT}"
                    ),
                });
            }
        }
        let secret_id = stated(properties, SECRET_ID).ok_or_else(|| required(SECRET_ID))?;
        let target_id = stated(properties, TARGET_ID).ok_or_else(|| required(TARGET_ID))?;
        let target_type = stated(properties, TARGET_TYPE).ok_or_else(|| required(TARGET_TYPE))?;
        let target = Target::of(&target_type).ok_or_else(|| Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not read the connection details of a {target_type} target of \
                 {SECRETSMANAGER_SECRET_TARGET_ATTACHMENT}"
            ),
        })?;
        Ok(Self {
            secret_id,
            target_id,
            target,
        })
    }

    /// The connection details of the target this declaration names, as the service that OWNS it
    /// reports them: the engine it runs, the address and port its clients dial, and the
    /// identifier it is held under.
    ///
    /// Read off that service rather than computed here, because they are the address a reader of
    /// the secret really connects to — a host or a port made up here would be one nothing
    /// answers on. A target that service does not hold is its own refusal, which fails the
    /// resource; one it reports without an address is answered as the incomplete answer it is,
    /// rather than writing a value with no address in it.
    async fn connection_details(
        &self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
    ) -> Result<Map<String, Value>, Refusal> {
        let parameters = vec![(
            self.target.identifier_member().to_string(),
            self.target_id.clone(),
        )];
        let answered = match self.target.sdk_service() {
            Some(sdk_service) => {
                call_query_as(
                    ctx,
                    RDS_SIGNING_NAME,
                    sdk_service,
                    region,
                    RDS_API_VERSION,
                    self.target.describe(),
                    &parameters,
                )
                .await?
            }
            None => {
                call_query(
                    ctx,
                    RDS_SIGNING_NAME,
                    region,
                    RDS_API_VERSION,
                    self.target.describe(),
                    &parameters,
                )
                .await?
            }
        };
        connection_fields(&answered, self.target).ok_or_else(|| Refusal {
            code: INTERNAL_FAILURE.to_string(),
            message: format!(
                "{} answered without the connection details of {}",
                self.target.describe(),
                self.target_id
            ),
        })
    }

    /// The ARN of the secret this declaration names and the value it HOLDS, or the refusal a
    /// secret no target may be attached to earns.
    ///
    /// "The keys `username` and `password` must exist in the secret to attach a target": the
    /// attachment contributes an address to a credential, so a value that carries no credential
    /// — one that is no JSON object, or one missing either key — is refused rather than written
    /// an address into.
    async fn attached_value(
        &self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
    ) -> Result<(String, Map<String, Value>), Refusal> {
        let (arn, held) = read_value(ctx, region, &self.secret_id)
            .await?
            .ok_or_else(|| Refusal {
                code: SECRET_NOT_FOUND.to_string(),
                message: "Secrets Manager can't find the specified secret.".to_string(),
            })?;
        let held = held.filter(|held| {
            [USERNAME_KEY, PASSWORD_KEY]
                .iter()
                .all(|key| held.contains_key(*key))
        });
        held.map(|held| (arn, held)).ok_or_else(|| Refusal {
            code: INVALID_REQUEST.to_string(),
            message: format!(
                "The keys \"{USERNAME_KEY}\" and \"{PASSWORD_KEY}\" must exist in the secret to \
                 attach a target."
            ),
        })
    }
}

/// The connection fields one read's answer reports for `target`, or `None` for an answer that
/// does not carry them all: the engine, the address and the port a client dials, and the
/// identifier the target is held under.
///
/// The port is carried as a JSON NUMBER, which is what the owning service reports and what a
/// reader of the secret parses it as; an answer whose port is no number is no connection detail
/// this writes.
fn connection_fields(answered: &str, target: Target) -> Option<Map<String, Value>> {
    let reported = xml_scalar_children(answered, target.element());
    // A cluster reports its address and its port as members of its own structure, where an
    // instance reports them inside the `Endpoint` structure of that structure.
    let (address, endpoint) = if target.is_cluster() {
        (ENDPOINT_ELEMENT, reported.clone())
    } else {
        (ADDRESS_MEMBER, xml_scalar_children(answered, ENDPOINT_ELEMENT))
    };
    let mut fields = Map::new();
    fields.insert(ENGINE_KEY.to_string(), text(&reported, ENGINE_MEMBER)?);
    fields.insert(HOST_KEY.to_string(), text(&endpoint, address)?);
    fields.insert(
        PORT_KEY.to_string(),
        Value::Number(
            text(&endpoint, PORT_MEMBER)?
                .as_str()?
                .trim()
                .parse::<u64>()
                .ok()?
                .into(),
        ),
    );
    fields.insert(
        target.identifier_key().to_string(),
        text(&reported, target.identifier_member())?,
    );
    Some(fields)
}

/// One non-empty scalar member of a read's answer, as the text it carries.
fn text(reported: &Map<String, Value>, member: &str) -> Option<Value> {
    let value = reported.get(member)?.as_str()?;
    (!value.is_empty()).then(|| Value::String(value.to_string()))
}

/// `held` with `written` merged into it and `removed` taken out of it: the value the next
/// version of the secret carries.
///
/// Merging rather than replacing is the whole of this resource's contract — "without disturbing
/// the keys already there" — so every key the secret holds that this attachment does not
/// contribute is carried through exactly as it stands.
fn merge(
    held: &Map<String, Value>,
    written: &Map<String, Value>,
    removed: &[&str],
) -> Map<String, Value> {
    let mut merged = held.clone();
    for key in removed {
        merged.remove(*key);
    }
    for (key, value) in written {
        merged.insert(key.clone(), value.clone());
    }
    merged
}

/// The ARN of the secret `secret_id` names and the JSON object its current value is, or `None`
/// for a secret Secrets Manager no longer holds.
///
/// The value is `None` within the answer for a secret whose value is no JSON object at all — a
/// value no connection detail can be merged into — which each caller answers its own way: the
/// create refuses it, and a removal has nothing of its own in it to take away.
async fn read_value(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    secret_id: &str,
) -> Result<Option<(String, Option<Map<String, Value>>)>, Refusal> {
    let request = serde_json::json!({ SECRET_ID: secret_id });
    let answered = match call_secretsmanager(ctx, region, "GetSecretValue", &request).await {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == SECRET_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let arn = answered
        .get(ARN_MEMBER)
        .and_then(Value::as_str)
        .filter(|arn| !arn.is_empty())
        .ok_or_else(|| Refusal {
            code: INTERNAL_FAILURE.to_string(),
            message: "AWS Secrets Manager answered GetSecretValue without an ARN".to_string(),
        })?
        .to_string();
    let held = answered
        .get(SECRET_STRING)
        .and_then(Value::as_str)
        .and_then(|value| ::serde_json::from_str::<Value>(value).ok())
        .and_then(|value| match value {
            Value::Object(held) => Some(held),
            _ => None,
        });
    Ok(Some((arn, held)))
}

/// Store `value` as the secret's new `AWSCURRENT` version, through `PutSecretValue` — the one
/// call that adds a version to a secret that exists, which is how Secrets Manager itself
/// records an attachment's details.
async fn put_value(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
    value: &Map<String, Value>,
    logical_id: &str,
) -> Result<(), Refusal> {
    let mut request = Map::new();
    request.insert(SECRET_ID.to_string(), Value::String(arn.to_string()));
    request.insert(
        SECRET_STRING.to_string(),
        Value::String(Value::Object(value.clone()).to_string()),
    );
    // A raw HTTP request to this service carries its own `ClientRequestToken` — "If you generate
    // a raw HTTP request to the Secrets Manager service endpoint, then you must generate a
    // ClientRequestToken and include it in the request", which the SDKs do for a caller — and it
    // names the version THIS write creates, so it is minted per call rather than derived from
    // the resource: a token already naming a stored version could not be the id of a new one.
    request.insert(
        CLIENT_REQUEST_TOKEN.to_string(),
        Value::String(crate::state::new_identifier_digits(
            &format!("{SECRETSMANAGER_SECRET_TARGET_ATTACHMENT}/{logical_id}"),
            CLIENT_REQUEST_TOKEN_CHARACTERS,
        )),
    );
    call_secretsmanager(ctx, region, "PutSecretValue", &Value::Object(request))
        .await
        .map(|_| ())
}

/// The value a declaration STATES for `property`, or `None` for one it leaves out, states as
/// null, or states empty.
fn stated(properties: &Value, property: &str) -> Option<String> {
    let value = properties
        .get(property)
        .filter(|value| !value.is_null())
        .map(::service_common::json_wire_values::value_text)?;
    (!value.is_empty()).then_some(value)
}

/// The refusal a declaration missing a property its type requires earns, naming the property.
fn required(property: &str) -> Refusal {
    Refusal {
        code: INVALID_REQUEST.to_string(),
        message: format!(
            "{SECRETSMANAGER_SECRET_TARGET_ATTACHMENT} requires the {property} property"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every published `TargetType` names the read that reports that kind of target, and
    /// a value outside the catalogue names none.
    #[test]
    fn each_target_type_names_its_own_read() {
        // (the declared `TargetType`, the read, the member it is addressed by, the key the
        // merged value carries the identifier under)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "AWS::RDS::DBInstance",
                DESCRIBE_DB_INSTANCES,
                DB_INSTANCE_IDENTIFIER,
                DB_INSTANCE_IDENTIFIER_KEY,
            ),
            (
                "AWS::RDS::DBCluster",
                DESCRIBE_DB_CLUSTERS,
                DB_CLUSTER_IDENTIFIER,
                DB_CLUSTER_IDENTIFIER_KEY,
            ),
            (
                "AWS::DocDB::DBInstance",
                DESCRIBE_DB_INSTANCES,
                DB_INSTANCE_IDENTIFIER,
                DB_INSTANCE_IDENTIFIER_KEY,
            ),
            (
                "AWS::DocDB::DBCluster",
                DESCRIBE_DB_CLUSTERS,
                DB_CLUSTER_IDENTIFIER,
                DB_CLUSTER_IDENTIFIER_KEY,
            ),
        ];
        for (target_type, describe, member, key) in rows {
            let target = Target::of(target_type);
            let read = target.map(|target| {
                (
                    target.describe(),
                    target.identifier_member(),
                    target.identifier_key(),
                )
            });
            assert_eq!(
                read,
                Some((*describe, *member, *key)),
                "case {target_type:?}: expected the read and the identifier of that kind of \
                 target, got {read:?}"
            );
        }
        for unknown in ["AWS::RDS::DBProxy", "AWS::Lambda::Function", ""] {
            let read = Target::of(unknown);
            assert!(
                read.is_none(),
                "case {unknown:?}: expected no target, got {read:?}"
            );
        }
    }

    /// RULE: the connection details are the engine, the address and the port the owning service
    /// published for the target and the identifier it holds it under — with the port as a
    /// number — whether that service reports the address flat (a cluster) or inside the
    /// target's own endpoint structure (an instance).
    #[test]
    fn the_connection_details_are_what_the_owning_service_published() {
        let instance = "<DescribeDBInstancesResult><DBInstances><DBInstance>\
             <DBInstanceIdentifier>estate-db</DBInstanceIdentifier>\
             <Engine>mysql</Engine>\
             <Endpoint><Address>127.0.0.1</Address><Port>43181</Port></Endpoint>\
             </DBInstance></DBInstances></DescribeDBInstancesResult>";
        let cluster = "<DescribeDBClustersResult><DBClusters><DBCluster>\
             <DBClusterIdentifier>estate-docs</DBClusterIdentifier>\
             <Engine>docdb</Engine><Endpoint>127.0.0.1</Endpoint><Port>29017</Port>\
             </DBCluster></DBClusters></DescribeDBClustersResult>";
        // (case, the answer, the target kind, the fields it reports)
        let rows: &[(&str, &str, Target, Value)] = &[
            (
                "a DB instance's endpoint structure",
                instance,
                Target::RdsInstance,
                serde_json::json!({
                    "engine": "mysql",
                    "host": "127.0.0.1",
                    "port": 43181,
                    "dbInstanceIdentifier": "estate-db",
                }),
            ),
            (
                "a cluster's flat endpoint",
                cluster,
                Target::DocDbCluster,
                serde_json::json!({
                    "engine": "docdb",
                    "host": "127.0.0.1",
                    "port": 29017,
                    "dbClusterIdentifier": "estate-docs",
                }),
            ),
        ];
        for (case, answered, target, expected) in rows {
            let read = connection_fields(answered, *target).map(Value::Object);
            assert_eq!(
                read.as_ref(),
                Some(expected),
                "case {case:?}: expected the published connection details, got {read:?}"
            );
        }
        // An answer that reports the target without an address carries no connection details:
        // nothing is written rather than a value with no address in it.
        for (case, answered, target) in [
            (
                "an instance reported with no endpoint yet",
                "<DescribeDBInstancesResult><DBInstances><DBInstance>\
                 <DBInstanceIdentifier>estate-db</DBInstanceIdentifier><Engine>mysql</Engine>\
                 </DBInstance></DBInstances></DescribeDBInstancesResult>",
                Target::RdsInstance,
            ),
            (
                "a cluster reported with no port",
                "<DescribeDBClustersResult><DBClusters><DBCluster>\
                 <DBClusterIdentifier>estate-docs</DBClusterIdentifier><Engine>docdb</Engine>\
                 <Endpoint>127.0.0.1</Endpoint></DBCluster></DBClusters>\
                 </DescribeDBClustersResult>",
                Target::DocDbCluster,
            ),
            (
                "a port that is no number",
                "<DescribeDBClustersResult><DBClusters><DBCluster>\
                 <DBClusterIdentifier>estate-docs</DBClusterIdentifier><Engine>docdb</Engine>\
                 <Endpoint>127.0.0.1</Endpoint><Port>n/a</Port></DBCluster></DBClusters>\
                 </DescribeDBClustersResult>",
                Target::DocDbCluster,
            ),
            ("nothing reported at all", "<DescribeDBInstancesResult/>", Target::RdsInstance),
        ] {
            let read = connection_fields(answered, target).map(Value::Object);
            assert!(
                read.is_none(),
                "case {case:?}: expected no connection details, got {read:?}"
            );
        }
    }

    /// RULE: the details are merged into the value the secret already holds — every key it
    /// carries stays as it stands — and a removal takes away exactly the keys the attachment
    /// contributed.
    #[test]
    fn the_merge_disturbs_no_key_the_secret_already_held() {
        let held: Map<String, Value> = serde_json::json!({
            "username": "admin",
            "password": "kept",
            "dbname": "estate",
        })
        .as_object()
        .cloned()
        .expect("the held value is an object");
        let written: Map<String, Value> = serde_json::json!({
            "engine": "mysql",
            "host": "127.0.0.1",
            "port": 43181,
            "dbInstanceIdentifier": "estate-db",
        })
        .as_object()
        .cloned()
        .expect("the written value is an object");
        let merged = merge(&held, &written, &[]);
        let expected = serde_json::json!({
            "username": "admin",
            "password": "kept",
            "dbname": "estate",
            "engine": "mysql",
            "host": "127.0.0.1",
            "port": 43181,
            "dbInstanceIdentifier": "estate-db",
        });
        assert_eq!(
            Value::Object(merged.clone()),
            expected,
            "case \"a created attachment\": expected the credentials beside the connection \
             details, got {merged:?}"
        );
        let stripped = merge(&merged, &Map::new(), &Target::RdsInstance.written_keys());
        assert_eq!(
            Value::Object(stripped.clone()),
            Value::Object(held),
            "case \"a removed attachment\": expected the value the secret held before it, got \
             {stripped:?}"
        );
    }

    /// RULE: a declaration that names no secret, no target or a target kind this emulator reads
    /// no details for is refused before anything is asked of either service, and so is one
    /// stating a property the type does not publish.
    #[test]
    fn an_incomplete_declaration_is_refused() {
        let complete = serde_json::json!({
            "SecretId": "arn:aws:secretsmanager:us-west-2:000000000000:secret:estate-AbCdEf",
            "TargetId": "estate-db",
            "TargetType": "AWS::RDS::DBInstance",
        });
        let read = Declaration::read(&complete).map(|declaration| {
            (
                declaration.secret_id,
                declaration.target_id,
                declaration.target,
            )
        });
        assert_eq!(
            read.as_ref().ok(),
            Some(&(
                "arn:aws:secretsmanager:us-west-2:000000000000:secret:estate-AbCdEf".to_string(),
                "estate-db".to_string(),
                Target::RdsInstance,
            )),
            "case \"a complete declaration\": expected the secret, the target and its kind, got \
             {read:?}"
        );
        for (case, properties) in [
            ("no properties at all", Value::Null),
            (
                "no secret",
                serde_json::json!({
                    "TargetId": "estate-db", "TargetType": "AWS::RDS::DBInstance"
                }),
            ),
            (
                "an empty secret id",
                serde_json::json!({
                    "SecretId": "", "TargetId": "estate-db",
                    "TargetType": "AWS::RDS::DBInstance"
                }),
            ),
            (
                "no target",
                serde_json::json!({
                    "SecretId": "estate-AbCdEf", "TargetType": "AWS::RDS::DBInstance"
                }),
            ),
            (
                "no target type",
                serde_json::json!({ "SecretId": "estate-AbCdEf", "TargetId": "estate-db" }),
            ),
            (
                "a target kind no read here reports",
                serde_json::json!({
                    "SecretId": "estate-AbCdEf", "TargetId": "proxy",
                    "TargetType": "AWS::RDS::DBProxy"
                }),
            ),
            (
                "a property the type does not publish",
                serde_json::json!({
                    "SecretId": "estate-AbCdEf", "TargetId": "estate-db",
                    "TargetType": "AWS::RDS::DBInstance", "Tags": []
                }),
            ),
        ] {
            let read = Declaration::read(&properties);
            assert!(
                read.is_err(),
                "case {case:?}: expected a refusal naming what is missing, got {read:?}"
            );
        }
    }
}
