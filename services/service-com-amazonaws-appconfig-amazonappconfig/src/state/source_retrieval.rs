// SPDX-License-Identifier: CC0-1.0

//! Whether AppConfig can REACH the configuration a `LocationUri` names, through the
//! configuration profile's own `RetrievalRoleArn` — the `s3://` reading here, and the
//! `secretsmanager://` one in [`secret`].
//!
//! # The rule
//!
//! `RetrievalRoleArn` is "the ARN of an IAM role with permission to access the configuration at
//! the specified LocationUri"
//! (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="RetrievalRoleArn")`),
//! and a configuration profile is not a note of an intention: AppConfig takes that role on and
//! READS the configuration through it — when the profile is created, which is what settles that
//! the profile is wired up at all, and again when a deployment names a version of the source. So
//! a profile whose role does not carry the reads that reach the object, and an object no
//! deployment could name a version of, are refused by that read rather than recorded and found
//! broken later.
//!
//! Three readings follow, and this module holds them:
//!
//! * whether the permissions in force on the retrieval role carry the S3 call the read makes —
//!   [`GET_BUCKET_LOCATION_ACTION`] and [`GET_OBJECT_ACTION`] for the read that reaches the
//!   object, [`GET_OBJECT_VERSION_ACTION`] for the read of the version a deployment names. That
//!   is this tree's ONE reading of an S3 call made UNDER a caller-supplied role
//!   ([`::service_common::s3_object_authorization`]), which weighs what IAM answers about the
//!   role's own documents together with what the bucket's own policy says;
//! * whether the object carries a VERSION ID at all, because the configuration version a
//!   deployment of such a profile names IS that object's `VersionId` — "for all other
//!   configurations, you must specify the version number"
//!   (`smithy_query(query="doc",shape="StartDeploymentRequest",member="ConfigurationVersion")`)
//!   — and an object in a bucket whose versioning state was never set has none at all
//!   ("if the versioning state has never been set on a bucket, it has no versioning state",
//!   `PutBucketVersioning`, read through Amazon S3's own
//!   [`::service_com_amazonaws_s3_amazons3::state::Bucket::reported_version_id`]), so no
//!   deployment of it could ever name one;
//! * whether the object version a deployment names is sealed by a CUSTOMER MANAGED key, which is
//!   the key service's own answer about the key the object records (its `KeyManager`), because
//!   configuration data such a key seals is deployed only by a call that NAMES a key
//!   ([`super::configuration_key::DEPLOYMENT_KEY_REQUIRED_MESSAGE`]) — the same gate a hosted
//!   configuration version sealed by one passes, applied to the store the configuration
//!   actually lives in, whichever store that is
//!   ([`unnamed_deployment_key_refusal`], which reads a Parameter Store `SecureString`'s own key
//!   the same way).
//!
//! # What grounds a refusal
//!
//! Only what was ANSWERED. A role this account's IAM holds nothing under, an answer this
//! emulator could not read and an emulator with no IAM mounted establish nothing about the
//! grants, so nothing is refused for them — a retrieval role is routinely provisioned out of
//! band, and that is the deliberate non-refusal
//! [`::service_common::iam_role::role_withholds_action`] takes of an unanswerable question. A
//! location whose bucket or object the object store does not hold is left alone as well: the
//! read AppConfig would make there is answered something this module cannot word, and the
//! reader of the configuration reports what it could not retrieve
//! ([`super::configuration_sources`]).
//!
//! # Locking
//!
//! Each reading takes ONE store's lock — the object store's, then the key store's — and holds
//! no other while it does; the grant readings await and hold none at all. Every one of them is
//! called with no guard of AppConfig's own store held.

use ::service_com_amazonaws_s3_amazons3::state as object_store;
use ::service_common::iam_authorization::Decision;
use ::service_common::s3_object_authorization;

use super::configuration_sources::{source_of, ConfigurationSource, S3ObjectLocation};

/// The same reading for a `secretsmanager://` location: AppConfig takes the retrieval role on and
/// reads the secret's value through it, and the service that HOLDS the secret answers whether
/// that read would be served.
pub mod secret;


/// The IAM action the read that resolves WHERE the bucket is performs, which the AppConfig User
/// Guide's own retrieval-role policy for an S3-sourced configuration grants on the bucket
/// beside the object reads below.
pub const GET_BUCKET_LOCATION_ACTION: &str = "s3:GetBucketLocation";

/// The IAM action the METADATA read of the object itself performs: a `HEAD` of an object is
/// authorized as `s3:GetObject`, which is why a role that withholds it cannot reach the object at
/// all.
pub const GET_OBJECT_ACTION: &str = "s3:GetObject";

/// The IAM action a read of ONE VERSION of the object performs, which is what a deployment of an
/// S3-backed profile reads: "for all other configurations, you must specify the version number",
/// and for an object that version is its `VersionId`.
pub const GET_OBJECT_VERSION_ACTION: &str = "s3:GetObjectVersion";

/// The Amazon S3 operation the bucket read is performed by, as the AWS SDK names the call in the
/// sentence a service relays about it ([`s3_call_access_denied`]).
///
/// The object reads have an operation of their own — the metadata read whose answer carries no
/// document ([`super::configuration_sources::s3_metadata_read_forbidden`]) — so only this one is
/// named here.
const GET_BUCKET_LOCATION_OPERATION: &str = "GetBucketLocation";

/// The name of the SESSION AppConfig opens when it takes the retrieval role on to read a
/// configuration source.
///
/// Every call AppConfig makes under that role is made as a session of it, and the permissions in
/// force on that session are the role's — so the principal the object store names in a refusal of
/// one of those calls is the session, not the role
/// ([`::service_common::iam_role::assumed_role_session_arn`], which each service of this tree
/// states its own session name for).
///
/// Fixed text: the name is the service's own, not the caller's and not a per-call value, so every
/// call AppConfig makes under any retrieval role is made as a session of that one name and every
/// refusal relayed about such a call names it.
const RETRIEVAL_SESSION_NAME: &str = "AwsAppConfig-ConfigurationRetriever";

/// What a configuration profile on an Amazon S3 object AppConfig can name no version of is
/// refused with.
///
/// Fixed text: it states what the object must carry and what to do about it, and substitutes
/// nothing from the request or from state.
pub const OBJECT_VERSION_ID_REQUIRED_MESSAGE: &str = "S3 Object must have a version ID.  Please \
                                                      enable Bucket versioning, then upload the \
                                                      object again";

/// What a deployment of an Amazon S3 OBJECT VERSION sealed under a customer managed key is
/// refused with when the call itself names no key.
///
/// The same error class the hosted store's own versions are refused under
/// ([`super::configuration_key::DEPLOYMENT_KEY_REQUIRED_MESSAGE`]) — AppConfig has to draw a data
/// key for the deployment from a customer managed key, and the request's own `KmsKeyIdentifier`
/// is the only thing that names one — worded for the configuration data the deployment actually
/// names, which for a profile pointing elsewhere is not a hosted configuration version.
///
/// Fixed text: it states the member the request must carry and the condition that makes it
/// required, and substitutes nothing from the request or from state.
pub const S3_OBJECT_DEPLOYMENT_KEY_REQUIRED_MESSAGE: &str = "KmsKeyIdentifier required when \
                                                             deploying an S3 Object that is \
                                                             encrypted with a customer managed \
                                                             key (CMK)";

/// What a deployment of a Parameter Store `SecureString` VERSION sealed under a customer managed
/// key is refused with when the call itself names no key.
///
/// The same error class, worded for the configuration data a deployment of a parameter-backed
/// profile names: a `SecureString` is the one `ParameterType` whose value Parameter Store holds
/// encrypted, and the key it is sealed under is the one that version's own `KeyId` resolves to.
///
/// Fixed text: it states the member the request must carry and the condition that makes it
/// required, and substitutes nothing from the request or from state.
pub const SECURE_STRING_DEPLOYMENT_KEY_REQUIRED_MESSAGE: &str = "KmsKeyIdentifier required when \
                                                                 deploying a SecureString with a \
                                                                 customer managed key (CMK)";

/// Why the read AppConfig makes at an `s3://` configuration source, through the retrieval role
/// `retrieval_role_arn`, refuses a profile that points there — and `None` when nothing about
/// that read refuses it, which is every profile that is accepted.
///
/// The whole pre-flight the create (and an update that would leave a different role behind)
/// performs: the two grants the read needs, and then the version id the object has to carry.
/// Ordered as the reads are made — the bucket is located, the object is read, and only an object
/// that was read can be found to carry no version id.
///
/// A location naming no S3 object is nothing this read is made for, and a profile naming no
/// retrieval role at all is refused for that ([`super::retrieval_role_required_message`]) rather
/// than for what a role it does not have does not carry.
///
/// Call it with NO state guard held: it awaits.
pub async fn profile_source_refusal<Eng: Send + Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    engine: &Eng,
    region: &str,
    location_uri: &str,
    retrieval_role_arn: Option<&str>,
) -> Option<String> {
    let ConfigurationSource::S3Object(object) = source_of(location_uri) else {
        return None;
    };
    let role_arn = retrieval_role_arn?;
    // The bucket's own policy takes part in each of the two decisions below, so it is read once
    // for both.
    let document = s3_object_authorization::bucket_policy_document(
        ctx.callback(),
        region,
        &object.bucket,
    )
    .await;
    // WHERE the bucket is, which the read of the object is addressed through. A read whose answer
    // carries a document reports S3's own sentence for the refusal, which names the principal, the
    // action and the bucket it was withheld for.
    let bucket = bucket_arn(&object.bucket);
    let decided = call_decision(
        ctx,
        region,
        role_arn,
        document.as_deref(),
        GET_BUCKET_LOCATION_ACTION,
        &bucket,
    )
    .await;
    if s3_object_authorization::withholds(decided, Decision::NotStated) {
        return Some(s3_call_access_denied(
            GET_BUCKET_LOCATION_OPERATION,
            &s3_object_authorization::withheld_call_denial(
                &retrieval_session_arn(role_arn),
                GET_BUCKET_LOCATION_ACTION,
                &bucket,
                decided,
                Decision::NotStated,
            ),
        ));
    }
    // THE OBJECT, read for its metadata — which is what settles the version id below, and what a
    // `HEAD` answers with no document at all, so the refusal is the status S3 answered
    // ([`super::configuration_sources::s3_metadata_read_forbidden`]).
    if call_is_withheld(
        ctx,
        region,
        role_arn,
        document.as_deref(),
        GET_OBJECT_ACTION,
        &object_arn(&object),
    )
    .await
    {
        return Some(super::configuration_sources::s3_metadata_read_forbidden());
    }
    object_carries_no_version_id(engine, &object)
        .then(|| OBJECT_VERSION_ID_REQUIRED_MESSAGE.to_string())
}

/// Why the read of the object VERSION a deployment names is refused by the permissions in force
/// on the retrieval role `retrieval_role_arn` — and `None` when nothing about those permissions
/// refuses it.
///
/// A deployment of an S3-backed profile reads the named version of the object through that role,
/// and Amazon S3 answers a read of a version the caller may not read `403 Forbidden`, which
/// AppConfig surfaces as the failure of that call — the same answer the store gives for a
/// version of a held bucket the object does not have among them
/// ([`super::configuration_sources::source_version_refusal`]), because a caller that may not read
/// the version cannot be told the two apart.
///
/// Call it with NO state guard held: it awaits.
pub async fn version_read_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    location_uri: &str,
    retrieval_role_arn: Option<&str>,
) -> Option<String> {
    let ConfigurationSource::S3Object(object) = source_of(location_uri) else {
        return None;
    };
    let role_arn = retrieval_role_arn?;
    let document = s3_object_authorization::bucket_policy_document(
        ctx.callback(),
        region,
        &object.bucket,
    )
    .await;
    call_is_withheld(
        ctx,
        region,
        role_arn,
        document.as_deref(),
        GET_OBJECT_VERSION_ACTION,
        &object_arn(&object),
    )
    .await
    .then(super::configuration_sources::s3_metadata_read_forbidden)
}

/// What a deployment naming NO key is refused with where the configuration data the version
/// `configuration_version` of the source `location_uri` holds is sealed by a CUSTOMER MANAGED
/// key — and `None` where nothing about that data makes a key required, which is every
/// deployment that is admitted.
///
/// Each store records the key the configuration data's own write drew a data key from — "for an
/// object stored under SSE-KMS, the ARN of the key it is encrypted under"
/// ([`::service_com_amazonaws_s3_amazons3::state::ObjectEncryption::kms_key_id`]) for an object,
/// and a `SecureString` version's own `KeyId` for a parameter
/// ([`::service_com_amazonaws_ssm_amazonssm::state::ParameterVersionRecord::key_id`]) — and WHO
/// manages that key is the key service's own answer about it, so configuration data sealed by an
/// Amazon Web Services managed key (the one a `SecureString` that named no key of its own is
/// held under) is not data a deployment has to name a key for.
///
/// WHICH sentence the refusal carries is the kind of configuration data the deployment names, as
/// each store's own wording of the same error class states it
/// ([`S3_OBJECT_DEPLOYMENT_KEY_REQUIRED_MESSAGE`],
/// [`SECURE_STRING_DEPLOYMENT_KEY_REQUIRED_MESSAGE`]).
///
/// `None` — establish nothing — for a location naming neither of those, a version the source does
/// not hold, configuration data no key sealed, an emulator with no such source or no key service
/// mounted, and a key that service resolves nothing for.
///
/// `region` is the Region the request was signed for, which is the endpoint the key is resolved
/// at: a KMS key is a regional resource, and configuration data and the key it is encrypted under
/// live at the same endpoint.
pub fn unnamed_deployment_key_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    location_uri: &str,
    configuration_version: &str,
) -> Option<&'static str> {
    let (key_reference, refusal) = match source_of(location_uri) {
        ConfigurationSource::S3Object(object) => (
            sealing_key_of(engine, &object, configuration_version)?,
            S3_OBJECT_DEPLOYMENT_KEY_REQUIRED_MESSAGE,
        ),
        ConfigurationSource::SsmParameter(identifier) => (
            sealing_key_of_parameter(engine, region, identifier, configuration_version)?,
            SECURE_STRING_DEPLOYMENT_KEY_REQUIRED_MESSAGE,
        ),
        _ => return None,
    };
    key_is_customer_managed(engine, region, &key_reference).then_some(refusal)
}

/// Whether the permissions in force WITHHOLD the S3 call `action` on `resource` made under the
/// role `role_arn`, with `document` the policy the bucket carries.
///
/// Reading [`call_decision`]'s answer as a refusal is the shared module's own reading of it
/// ([`s3_object_authorization::withholds`]): a call the two sides together do not ALLOW is
/// withheld, and one nothing was established about is not.
async fn call_is_withheld(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    document: Option<&str>,
    action: &str,
    resource: &str,
) -> bool {
    let decision = call_decision(ctx, region, role_arn, document, action, resource).await;
    s3_object_authorization::withholds(decision, Decision::NotStated)
}

/// What the permissions in force SAY about the S3 call `action` on `resource` made under the role
/// `role_arn`, with `document` the policy the bucket carries — `None` when nothing about the call
/// was established.
///
/// The shared decision: what IAM answers about the role's own documents weighed with what the
/// bucket's policy says ([`s3_object_authorization::call_decision`]). The bucket side has already
/// been weighed into that answer, so every reader of it contributes nothing further
/// ([`Decision::NotStated`]).
async fn call_decision(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    document: Option<&str>,
    action: &str,
    resource: &str,
) -> Option<Decision> {
    s3_object_authorization::call_decision(
        ctx.callback(),
        region,
        role_arn,
        // The call carries no principal spelling beside the role's own: AppConfig reads the
        // source AS that role, and no session of it is named in a policy this emulator holds.
        &[],
        document,
        action,
        resource,
    )
    .await
}

/// How AppConfig reports an Amazon S3 call it made under the retrieval role that the object
/// store answered `403 Forbidden` with its own `AccessDenied` code and the sentence `message`.
///
/// The envelope is the AWS SDK's own rendering of a service error — the operation that was
/// called, the message and error code S3 answered with, and the pair of correlation ids one call
/// is named by, which are minted by S3's own mint — so it is the sibling of the metadata read's
/// refusal ([`super::configuration_sources::s3_metadata_read_forbidden`]), differing only where
/// the answers themselves differ: a read whose response carries a document reports the code and
/// the sentence in that document, while a `HEAD` carries neither and reports the status.
fn s3_call_access_denied(operation: &str, message: &str) -> String {
    let correlation =
        ::service_com_amazonaws_s3_amazons3::state::request_ids::RequestCorrelation::mint();
    format!(
        "An error occurred when calling the S3 {operation} operation: {message} \
         (Service: Amazon S3; Status Code: 403; Error Code: AccessDenied; Request ID: {}; \
         S3 Extended Request ID: {}; Proxy: null)",
        correlation.request_id, correlation.extended_request_id
    )
}

/// The principal a call AppConfig makes under the retrieval role `role_arn` is made by: the
/// session it opens on that role ([`RETRIEVAL_SESSION_NAME`]), shaped by this tree's one shaping
/// of such an ARN.
fn retrieval_session_arn(role_arn: &str) -> String {
    ::service_common::iam_role::assumed_role_session_arn(role_arn, RETRIEVAL_SESSION_NAME)
}

/// The ARN the BUCKET of an S3 location is authorized on: "for bucket operations,
/// `arn:aws:s3:::bucket_name`" (Amazon S3 User Guide, *Policy resources for Amazon S3*), which
/// carries neither a Region nor an account.
fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// The ARN the OBJECT of an S3 location is authorized on: "for object operations,
/// `arn:aws:s3:::bucket_name/key`" (same guide).
fn object_arn(object: &S3ObjectLocation) -> String {
    format!("arn:aws:s3:::{}/{}", object.bucket, object.key)
}

/// Whether the object store HOLDS the object `object` addresses and reports NO version id for
/// it.
///
/// Which id a version carries is Amazon S3's own reading of it
/// ([`object_store::Bucket::reported_version_id`]), so an object of a bucket that carries any
/// versioning status has one — the `null` version of a write made while the status was not
/// `Enabled` included, which a deployment can and does name — and only an object of a bucket
/// whose versioning state has never been set has none.
///
/// `false` for a bucket or a key the store holds nothing at, and for an emulator with no object
/// store mounted: no read was answered, so there is nothing to refuse.
fn object_carries_no_version_id<Eng: Send + Sync + 'static>(
    engine: &Eng,
    object: &S3ObjectLocation,
) -> bool {
    let Some(state) = object_store::service_state(engine) else {
        return false;
    };
    let store = state.lock();
    let Some(bucket) = store.bucket(&object.bucket) else {
        return false;
    };
    let Some(held) = bucket.object(&object.key) else {
        return false;
    };
    bucket
        .reported_version_id(held.version_id.as_deref())
        .is_none()
}

/// The KMS key the version `configuration_version` of the object `object` addresses records as
/// the one it is sealed under, or `None` when that version is not sealed by a KMS key at all
/// (or the store holds no such version).
fn sealing_key_of<Eng: Send + Sync + 'static>(
    engine: &Eng,
    object: &S3ObjectLocation,
    configuration_version: &str,
) -> Option<String> {
    let state = object_store::service_state(engine)?;
    let store = state.lock();
    let held = store
        .bucket(&object.bucket)?
        .object_version(&object.key, configuration_version)?;
    held.encryption
        .uses_kms()
        .then(|| held.encryption.kms_key_id.clone())
        .flatten()
}

/// The KMS key the version `configuration_version` names of the parameter `identifier` names
/// records as the one it is sealed under, or `None` when that version holds no sealed value at
/// all (and when the store holds no such version).
///
/// A `SecureString` is the one `ParameterType` Parameter Store holds encrypted — "the value AT
/// REST … for a `SecureString` version that is the base64 of the KMS ciphertext the put sealed
/// the value into" — and the key that value was sealed under is the version's own `KeyId`,
/// which for a version that named none is the Amazon Web Services managed key Parameter Store
/// reaches through its own alias
/// ([`::service_com_amazonaws_ssm_amazonssm::state::DEFAULT_SECURE_STRING_KEY_ID`]), the way
/// that service itself reads the key of a value it has to open.
///
/// The identifier and the version are read exactly as Parameter Store reads them, through that
/// service's own parse and its own selector, so one spelling cannot resolve two ways between the
/// two services — the same resolution the reader of such a configuration makes
/// ([`super::configuration_sources::source_configuration`]).
fn sealing_key_of_parameter<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    identifier: &str,
    configuration_version: &str,
) -> Option<String> {
    use ::service_com_amazonaws_ssm_amazonssm::state as parameter_store;

    let query = parameter_store::parse_parameter_query(identifier)?;
    // A parameter is reached through the endpoint it is asked for, so an identifier naming
    // another account or another Region than this request was signed for names nothing reachable
    // here.
    if !query.names_this_endpoint(region) {
        return None;
    }
    let state = parameter_store::service_state(engine)?;
    let store = state.lock();
    let version = store
        .parameter(region, query.name)?
        .select(Some(configuration_version))?;
    if version.type_ != parameter_store::TYPE_SECURE_STRING {
        return None;
    }
    Some(
        version
            .key_id
            .clone()
            .unwrap_or_else(|| parameter_store::DEFAULT_SECURE_STRING_KEY_ID.to_string()),
    )
}

/// Whether the key service ANSWERS that `key_reference` names a key a CUSTOMER manages, as
/// opposed to one Amazon Web Services manages for a service
/// ([`::service_com_amazonaws_kms_trentservice::state::KEY_MANAGER_CUSTOMER`]).
///
/// `false` for every answer that is not that one: a reference the key service resolves to no key
/// of this endpoint, and an emulator with no key service mounted.
fn key_is_customer_managed<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    key_reference: &str,
) -> bool {
    use ::service_com_amazonaws_kms_trentservice::state as kms_store;

    let Some(state) = kms_store::service_state(engine) else {
        return false;
    };
    let store = state.lock();
    match store.resolve(region, key_reference) {
        kms_store::KeyRef::Found(key) => key.key_manager == kms_store::KEY_MANAGER_CUSTOMER,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the ARNs the two halves of an S3 location are authorized on are the forms Amazon S3
    /// publishes — the bucket alone for a bucket operation, the bucket and the key for an object
    /// operation — and neither carries a Region or an account.
    ///
    /// The rows differ along the shape of the key the location names: a top-level key, one
    /// carrying separators, and one carrying the characters a key may hold.
    #[test]
    fn an_s3_location_is_authorized_on_the_arns_amazon_s3_publishes() {
        let rows: &[(&str, &str, &str)] = &[
            ("a top-level key", "fleet-config", "config.json"),
            (
                "a key carrying separators",
                "fleet-config",
                "my-app/us-east-1/my-config.json",
            ),
            ("a key carrying spaces", "fleet-config", "Odd Key_1/a.json"),
        ];
        for (case, bucket, key) in rows {
            let object = S3ObjectLocation {
                bucket: (*bucket).to_string(),
                key: (*key).to_string(),
            };
            let expected_bucket = format!("arn:aws:s3:::{bucket}");
            let actual_bucket = bucket_arn(bucket);
            assert_eq!(
                actual_bucket, expected_bucket,
                "case {case:?}: expected {expected_bucket:?}, got {actual_bucket:?}"
            );
            let expected_object = format!("arn:aws:s3:::{bucket}/{key}");
            let actual_object = object_arn(&object);
            assert_eq!(
                actual_object, expected_object,
                "case {case:?}: expected {expected_object:?}, got {actual_object:?}"
            );
        }
    }

    /// RULE: every call AppConfig makes under a retrieval role is made as a session AppConfig
    /// itself names, so the principal a relayed refusal of such a call names is
    /// `arn:<partition>:sts::<account>:assumed-role/<role name>/AwsAppConfig-ConfigurationRetriever`
    /// — partition, account and role name taken from the request's own `RetrievalRoleArn`, and the
    /// session segment the service's own fixed name, the same for every role and every source.
    ///
    /// The rows differ along the shape of the role the request names: a plain role of this
    /// account, one held under a path (only the last segment names the role), one of another
    /// partition, and one of another account.
    #[test]
    fn a_call_under_a_retrieval_role_is_made_as_appconfigs_own_session_of_it() {
        /// The session name AppConfig opens on a retrieval role, spelled out here rather than read
        /// off the constant so this states the name instead of agreeing with it.
        const EXPECTED_SESSION: &str = "AwsAppConfig-ConfigurationRetriever";

        let rows: &[(&str, &str, &str)] = &[
            (
                "a plain role of this account",
                "arn:aws:iam::000000000000:role/retrieval",
                "arn:aws:sts::000000000000:assumed-role/retrieval/AwsAppConfig-ConfigurationRetriever",
            ),
            (
                "a role held under a path",
                "arn:aws:iam::000000000000:role/service-role/appconfig/retrieval",
                "arn:aws:sts::000000000000:assumed-role/retrieval/AwsAppConfig-ConfigurationRetriever",
            ),
            (
                "a role of another partition",
                "arn:aws-cn:iam::123456789012:role/fleet-retrieval",
                "arn:aws-cn:sts::123456789012:assumed-role/fleet-retrieval/AwsAppConfig-ConfigurationRetriever",
            ),
            (
                "a role of another account",
                "arn:aws:iam::210987654321:role/cross-account-retrieval",
                "arn:aws:sts::210987654321:assumed-role/cross-account-retrieval/AwsAppConfig-ConfigurationRetriever",
            ),
        ];
        for (case, role_arn, expected) in rows {
            let actual = retrieval_session_arn(role_arn);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                actual.ends_with(&format!("/{EXPECTED_SESSION}")),
                "case {case:?}: expected the session segment {EXPECTED_SESSION:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the sentence AppConfig relays for a withheld bucket read names that session as the
    /// principal the object store denied, whichever role the request named.
    ///
    /// The rows differ along the role the request named and the bucket the location pointed at.
    #[test]
    fn a_relayed_bucket_read_denial_names_the_session_as_the_denied_principal() {
        let rows: &[(&str, &str, &str)] = &[
            (
                "a plain role of this account",
                "arn:aws:iam::000000000000:role/retrieval",
                "fleet-config",
            ),
            (
                "a role held under a path",
                "arn:aws:iam::000000000000:role/service-role/retrieval",
                "my-app-config",
            ),
        ];
        for (case, role_arn, bucket) in rows {
            let bucket_arn = bucket_arn(bucket);
            let relayed = s3_call_access_denied(
                GET_BUCKET_LOCATION_OPERATION,
                &s3_object_authorization::withheld_call_denial(
                    &retrieval_session_arn(role_arn),
                    GET_BUCKET_LOCATION_ACTION,
                    &bucket_arn,
                    Some(Decision::NotStated),
                    Decision::NotStated,
                ),
            );
            let session_arn = retrieval_session_arn(role_arn);
            assert!(
                relayed.contains(&format!("User: {session_arn} is not authorized to perform: ")),
                "case {case:?}: expected the denied principal {session_arn:?}, got {relayed:?}"
            );
            assert!(
                relayed.contains(&format!("{GET_BUCKET_LOCATION_ACTION} on resource: \"{bucket_arn}\"")),
                "case {case:?}: expected the withheld call on {bucket_arn:?}, got {relayed:?}"
            );
        }
    }

    /// RULE: a call the permissions in force do not ALLOW is withheld, and one nothing was
    /// established about is not — the reading this module takes of the shared decision.
    #[test]
    fn only_a_call_nothing_allows_is_withheld() {
        let rows: &[(&str, Option<Decision>, bool)] = &[
            ("the permissions allow the call", Some(Decision::Allowed), false),
            (
                "a statement denies the call",
                Some(Decision::Denied),
                true,
            ),
            (
                "no statement says anything about the call",
                Some(Decision::NotStated),
                true,
            ),
            ("nothing was established at all", None, false),
        ];
        for (case, decision, expected) in rows {
            let withheld = s3_object_authorization::withholds(*decision, Decision::NotStated);
            assert_eq!(
                withheld, *expected,
                "case {case:?}: expected withheld {expected}, got {withheld}"
            );
        }
    }

    /// The sentence a withheld call is relayed in is the AWS SDK's own rendering of the object
    /// store's answer: the operation, S3's message and code, and the correlation ids that one
    /// call is named by — which differ between two calls and nothing else does.
    ///
    /// The rows differ along the sentence the answer carried: S3's own short refusal, and the
    /// detailed one naming the principal, the action and the resource the grant was withheld for.
    #[test]
    fn a_withheld_s3_call_is_relayed_in_the_sdks_own_rendering_of_the_answer() {
        let detailed = s3_object_authorization::withheld_call_denial(
            &retrieval_session_arn("arn:aws:iam::000000000000:role/retrieval"),
            GET_BUCKET_LOCATION_ACTION,
            "arn:aws:s3:::fleet-config",
            Some(Decision::NotStated),
            Decision::NotStated,
        );
        let rows: &[(&str, &str)] = &[
            ("the store's own short refusal", "Access Denied"),
            ("the detailed refusal of one call", detailed.as_str()),
        ];
        for (case, message) in rows {
            let operation = GET_BUCKET_LOCATION_OPERATION;
            let relayed = s3_call_access_denied(operation, message);
            let opening = format!(
                "An error occurred when calling the S3 {operation} operation: {message} \
                 (Service: Amazon S3; Status Code: 403; Error Code: AccessDenied; Request ID: "
            );
            assert!(
                relayed.starts_with(&opening) && relayed.ends_with("; Proxy: null)"),
                "case {case:?}: expected the SDK's rendering of a 403 AccessDenied, got \
                 {relayed:?}"
            );
            let again = s3_call_access_denied(operation, message);
            assert_ne!(
                relayed, again,
                "case {case:?}: two calls carry correlation ids of their own, got \
                 {relayed:?} twice"
            );
        }
    }
}
