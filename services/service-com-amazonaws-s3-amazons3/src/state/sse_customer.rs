// SPDX-License-Identifier: CC0-1.0

//! SERVER-SIDE ENCRYPTION WITH A CUSTOMER-PROVIDED KEY — what a write that supplies its own
//! key records about the object, and what a later read of that object has to present.
//!
//! "Server-side encryption with customer-provided keys (SSE-C) allows you to set your own
//! encryption keys. … Amazon S3 does not store the encryption key you provide. Instead, we
//! store a randomly salted HMAC value of the encryption key to validate future requests"
//! (Amazon S3 User Guide, *Using server-side encryption with customer-provided keys*). So the
//! object carries the ALGORITHM it was encrypted under and a DIGEST of the key, and nothing
//! that can reproduce the key itself; both are what `PutObject`, `GetObject` and `HeadObject`
//! report back in `x-amz-server-side-encryption-customer-algorithm` and
//! `x-amz-server-side-encryption-customer-key-MD5`.
//!
//! Three headers carry one key ([`SSECustomerAlgorithm`, `SSECustomerKey`,
//! `SSECustomerKeyMD5`] as the model names the members): the algorithm, the key itself and
//! the client's own MD5 of it, which "Amazon S3 uses … for a message integrity check to
//! ensure that the encryption key was transmitted without error"
//! (`PutObjectRequest$SSECustomerKeyMD5`). A request that supplies one of them supplies all
//! three, each is checked here, and the request is refused — nothing stored, nothing served —
//! when any of them does not hold. The ONE place the three are read, so every write and every
//! read of this service judges a customer key alike, and the one place the ORDER they are
//! judged in lives: the FORM of the members first ([`presented_customer_key`]), then what they
//! are against the object or upload they were presented for ([`checked_against`]).
//!
//! And three conditions decide a call presenting such a key FOR a stored object
//! ([`checked_against`]): a request presenting no key cannot be served at all, one presenting a
//! key whose digest is not the object's is refused the authorization status with the SSE-C
//! sentence that names the secret key as what was wrong, and one presenting a key for an object
//! stored under some OTHER form of encryption names parameters that do not apply to it. The
//! decision is the digest the object carries against the digest of the key the request carried,
//! which is the only comparison S3 itself can make either.
//!
//! What is NOT here: any cryptography. This emulator holds an object's bytes in this
//! process's memory and encrypts nothing (the same stance [`super::ObjectEncryption`] records
//! for every other form of server-side encryption), so what it can answer faithfully is which
//! configuration the object was stored under and whether the key a read presents is the one
//! the write supplied — which is what every response member and every refusal above is about.
//! The caller's key is read for its digest and dropped with the request: nothing here stores
//! it, logs it or answers it back.

use ::base64::Engine as _;

/// The one algorithm S3 serves a customer-provided key under: "`AES256` is the only supported
/// value" (`PutObjectRequest$SSECustomerAlgorithm`).
pub const SSE_CUSTOMER_ALGORITHM: &str = "AES256";

/// The length of such a key, in bytes: a 256-bit key, which is what that algorithm takes
/// ("Specifies the customer-provided encryption key for Amazon S3 to use in encrypting data",
/// `PutObjectRequest$SSECustomerKey`, under `AES256`).
const SSE_CUSTOMER_KEY_BYTES: usize = 32;

/// The number of base64 characters [`SSE_CUSTOMER_KEY_BYTES`] encodes to: four characters per
/// three bytes, padded. Longer text names no key of that length, so it is refused on its
/// LENGTH before anything decodes it — which is what keeps the work one header can ask for
/// bounded by the key the algorithm takes rather than by what the caller sent.
const SSE_CUSTOMER_KEY_BASE64_CHARS: usize = SSE_CUSTOMER_KEY_BYTES.div_ceil(3) * 4;

/// The sentence S3 answers a request whose SSE-C headers name NO algorithm at all, where
/// another one of the three is present: the set says nothing about which encryption the key it
/// carries is for. Fixed text, naming neither the header nor the value.
const MISSING_ALGORITHM_MESSAGE: &str =
    "Requests specifying Server Side Encryption with Customer provided keys must provide a \
     valid encryption algorithm.";

/// The sentence S3 answers a request that NAMES an algorithm it does not serve, which is a
/// different class from naming none: the request asked for an encryption this API has no form
/// of, so the answer states the one value it serves ([`SSE_CUSTOMER_ALGORITHM`]) and the value
/// the request named travels beside the sentence as the document's `<ArgumentValue>`
/// ([`CustomerKeyRejection::argument`]) rather than inside it.
const UNSUPPORTED_ALGORITHM_MESSAGE: &str =
    "The Encryption request you specified is not valid. Supported value: AES256.";

/// The code that one carries, a class of its own rather than the generic refusal of a value the
/// request carried: an encryption algorithm S3 does not serve
/// ("InvalidEncryptionAlgorithmError", Amazon S3 "Error responses"), HTTP 400.
const INVALID_ENCRYPTION_ALGORITHM_CODE: &str = "InvalidEncryptionAlgorithmError";

/// The sentence S3 answers a request whose SSE-C headers carry NO key at all beside the members
/// that qualify one: the secret the request asks S3 to encrypt with is not there.
const MISSING_KEY_MESSAGE: &str =
    "Requests specifying Server Side Encryption with Customer provided keys must provide an \
     appropriate secret key.";

/// The sentence S3 answers a request that DOES carry a key which is not one the algorithm it
/// stated takes — text that is not base64 at all, or base64 of any length other than
/// [`SSE_CUSTOMER_KEY_BYTES`].
///
/// A key that is THERE and unusable is a different fault from one that is missing, and the two
/// have different fixes: a client told to supply a key it already supplied re-sends the same
/// one, where this sentence says the key has to be a key for the algorithm the request named.
const UNUSABLE_KEY_MESSAGE: &str = "The secret key was invalid for the specified algorithm.";

/// The sentence S3 answers a request that supplies its own key beside a KMS KEY, which names
/// S3-managed encryption without naming the algorithm itself
/// ([`ManagedEncryptionAsk::names_a_kms_key`]): the two are encryption methods where a request
/// selects one, so the caller has to drop one of them. Fixed text, naming neither header and
/// neither method (recorded response).
const MULTIPLE_METHODS_MESSAGE: &str =
    "Multiple server side encryption methods are specified, only one method is allowed";

/// The sentence S3 answers a request that supplies a key and no digest of it: the integrity
/// check that header is for cannot be made at all.
const MISSING_KEY_DIGEST_MESSAGE: &str =
    "Requests specifying Server Side Encryption with Customer provided keys must provide the \
     client calculated MD5 of the secret key.";

/// The sentence S3 answers a request whose digest does not match the key beside it — the
/// integrity check `x-amz-server-side-encryption-customer-key-MD5` exists for, failing.
const KEY_DIGEST_MISMATCH_MESSAGE: &str =
    "The calculated MD5 hash of the key did not match the hash that was provided.";

/// The sentence S3 answers a request that supplies its own key AND asks for an S3-managed
/// algorithm: "the x-amz-server-side-encryption header is not supported with SSE-C"
/// (`PutObjectRequest$SSECustomerAlgorithm`), so the two are alternatives and a request
/// naming both names no one encryption the object could be stored under. Fixed text, naming
/// neither of the two headers it is about — what it states is that the key the request
/// brought and the encryption it asked for cannot both apply to the object; the algorithm it
/// asked for travels beside the sentence as the document's `<ArgumentValue>`
/// ([`CustomerKeyRejection::argument`]).
const COMBINED_WITH_MANAGED_MESSAGE: &str =
    "Server Side Encryption with Customer provided key is incompatible with the encryption \
     method specified";

/// The sentence S3 answers a read of an object stored under a customer-provided key that
/// presents none: the object's plaintext comes of the caller's own key, so a read that
/// supplies nothing cannot be served.
const KEY_REQUIRED_MESSAGE: &str =
    "The object was stored using a form of Server Side Encryption. The correct parameters \
     must be provided to retrieve the object.";

/// The sentence S3 answers a request that presents a well-formed customer-provided key that is
/// NOT the one the object (or the upload) was stored under: the parameters are usable, the key
/// is simply not the right one, which is a statement about the SECRET KEY and not about the
/// caller's permissions — the generic authorization sentence would say nothing about SSE-C and
/// would be indistinguishable from a caller lacking the grant for the object, which has a
/// completely different fix. Fixed text, naming neither the key nor any other value the
/// request carried.
const WRONG_KEY_MESSAGE: &str =
    "Requests specifying Server Side Encryption with Customer provided keys must provide the \
     correct secret key.";

/// The sentence S3 answers a read that presents a customer key for an object stored under
/// some OTHER form of encryption: the parameters are well formed and name a key the object
/// has nothing to do with.
const KEY_NOT_APPLICABLE_MESSAGE: &str = "The encryption parameters are not applicable to this \
                                          object.";

/// The sentence S3 answers a PART of a multipart upload that was initiated under a
/// customer-provided key when the part presents none: "this must be the same encryption key
/// specified in the initiate multipart upload request" (`UploadPartRequest$SSECustomerKey`),
/// so what the caller is told is about the UPLOAD's parameters — the initiation asked for
/// encryption and every part of it has to carry the same key — rather than about reading a
/// stored object's bytes.
const INITIATE_ENCRYPTED_MESSAGE: &str =
    "The multipart upload initiate requested encryption. Subsequent part requests must \
     include the appropriate encryption parameters.";

/// The sentence S3 answers a PART that presents a DIFFERENT customer-provided key from the
/// one its upload was initiated under: "this must be the same encryption key specified in the
/// initiate multipart upload request" (`UploadPartRequest$SSECustomerKey`), so what the caller
/// is told is that the parameters are not the upload's own — a statement about the REQUEST,
/// which is why it carries [`super::INVALID_REQUEST_CODE`] rather than the 403 a read of a
/// stored object under another key earns.
const PARAMETERS_MISMATCH_MESSAGE: &str =
    "The provided encryption parameters did not match the ones used originally.";

/// The customer-provided key one request carries, as this service keeps it: the algorithm it
/// names and the DIGEST of the key, which is all an object records of it and all a later read
/// is compared against. The key itself is read for its digest and dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomerKey {
    /// `SSECustomerAlgorithm` — [`SSE_CUSTOMER_ALGORITHM`], the one value S3 serves.
    pub algorithm: String,
    /// `SSECustomerKeyMD5` — the base64 MD5 of the key, as the request stated it and as this
    /// service recomputed it from the key (the two are equal or the request was refused).
    pub key_md5: String,
}

/// Why a request's SSE-C headers cannot be used, in the order they are judged.
///
/// Each variant is one FAULT rather than one header: what a client has to change differs
/// between a member that is absent and one that carries a value S3 cannot use, so the two are
/// never collapsed onto a single sentence ([`Self::message`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomerKeyRejection {
    /// No key at all, beside members that qualify one.
    MissingKey,
    /// A key that is there and is not one the stated algorithm takes: not base64, or base64 of
    /// another length.
    UnusableKey,
    /// No algorithm named, where another of the three members is present.
    MissingAlgorithm,
    /// An algorithm S3 does not serve, carrying the value the request named it with.
    UnsupportedAlgorithm(String),
    /// The request supplies its own key and also asks for an S3-managed algorithm, carrying
    /// the algorithm it asked for.
    CombinedWithManaged(String),
    /// The request supplies its own key beside a KMS KEY, which names S3-managed encryption
    /// without naming the algorithm itself: two methods where a request selects one. A statement
    /// about the COMBINATION, so no one value is at fault.
    MultipleMethods,
    /// No digest of the key was supplied.
    MissingDigest,
    /// The digest supplied is not the digest of the key supplied.
    DigestMismatch,
}

impl CustomerKeyRejection {
    /// The wire error code this refusal carries: the dedicated class for an algorithm S3 does
    /// not serve, and the generic refusal of a value the request carried for every other one —
    /// including the digest that is not the key's, which is a value of the REQUEST and not the
    /// `Content-MD5` of a payload (recorded response).
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedAlgorithm(_) => INVALID_ENCRYPTION_ALGORITHM_CODE,
            _ => super::INVALID_ARGUMENT_CODE,
        }
    }

    /// The HTTP status it is answered with: 400 for every one of them — each is a value the
    /// request itself carried that S3 cannot use.
    pub fn status(&self) -> u16 {
        super::INVALID_ARGUMENT_STATUS
    }

    /// The sentence S3 words it in.
    pub fn message(&self) -> &'static str {
        match self {
            Self::MissingKey => MISSING_KEY_MESSAGE,
            Self::UnusableKey => UNUSABLE_KEY_MESSAGE,
            Self::MissingAlgorithm => MISSING_ALGORITHM_MESSAGE,
            Self::UnsupportedAlgorithm(_) => UNSUPPORTED_ALGORITHM_MESSAGE,
            Self::CombinedWithManaged(_) => COMBINED_WITH_MANAGED_MESSAGE,
            Self::MultipleMethods => MULTIPLE_METHODS_MESSAGE,
            Self::MissingDigest => MISSING_KEY_DIGEST_MESSAGE,
            Self::DigestMismatch => KEY_DIGEST_MISMATCH_MESSAGE,
        }
    }

    /// The `<ArgumentName>` / `<ArgumentValue>` pair S3's error document names this refusal
    /// against: the request field, and the value that field carried where the refusal is about
    /// one.
    ///
    /// Each sentence above is the same for every request in its class and states the RULE
    /// rather than which header broke it, so the `<ArgumentName>` is the whole of what says
    /// what the caller has to change: the `x-amz-server-side-encryption` header the
    /// server-side-encryption parameters of a request belong to
    /// ([`super::SERVER_SIDE_ENCRYPTION_HEADER`]) — the family, not one of the three members,
    /// because what the class is about is the encryption the request asks for and not the
    /// spelling of one header.
    ///
    /// An `<ArgumentValue>` travels beside it only for the refusals whose fault IS a value the
    /// request named — the encryption algorithms, which the sentences do not state. Nothing of
    /// the key or of its digest is ever echoed: those members carry a secret. The refusal that
    /// states several methods are named carries the `<ArgumentValue>` element with no value at
    /// all (recorded response): it is about the combination, so no one value is at fault.
    pub fn argument(&self) -> (&'static str, Option<&str>) {
        let value = match self {
            Self::UnsupportedAlgorithm(value) | Self::CombinedWithManaged(value) => {
                Some(value.as_str())
            }
            Self::MultipleMethods => Some(""),
            _ => None,
        };
        (super::SERVER_SIDE_ENCRYPTION_HEADER, value)
    }
}

/// What a request asks of S3's OWN encryption, beside any key it supplies itself: the algorithm
/// a write names the server-side encryption of the object it stores with, and the KMS KEY it
/// names that encryption to be performed under
/// (`smithy_query(query="operation",operation="PutObject")` reports `ServerSideEncryption` and
/// `SSEKMSKeyId` as `@httpHeader` members of its input). A read binds neither and passes the ask
/// that names nothing ([`ManagedEncryptionAsk::default`]).
///
/// The two members that only QUALIFY such a write — the encryption context and the S3 Bucket
/// Key — are not here: neither names an encryption METHOD, so a request carrying one without
/// `x-amz-server-side-encryption: aws:kms` is answered about the header it is MISSING whatever
/// else it carried, which is the managed family's own rule and lives with it
/// ([`crate::service::object_write::kms_only_member_refusal`], taken before these members are
/// read).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ManagedEncryptionAsk<'a> {
    /// `ServerSideEncryption` — the algorithm the request asks S3 to encrypt under.
    pub algorithm: Option<&'a str>,
    /// `SSEKMSKeyId` — the KMS key an SSE-KMS write names.
    pub kms_key_id: Option<&'a str>,
}

impl ManagedEncryptionAsk<'_> {
    /// The managed algorithm the request NAMED, or `None` for one naming none: a header present
    /// with an empty value states no encryption, exactly as
    /// [`super::unsupported_read_encryption_header`] reads the same header.
    fn named_algorithm(&self) -> Option<&str> {
        self.algorithm
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    /// Whether the request names a KMS KEY without naming the algorithm that uses it.
    ///
    /// Such a key names S3-managed encryption on its own — it is the key an SSE-KMS write would
    /// be performed under, "allowed if and only if `SSEAlgorithm` is set to `aws:kms` or
    /// `aws:kms:dsse`" (`ApplyServerSideEncryptionByDefault$KMSMasterKeyID`) — so a request
    /// carrying it has asked for that encryption whether or not it spelled the algorithm out.
    fn names_a_kms_key(&self) -> bool {
        self.kms_key_id
            .is_some_and(|value| !value.trim().is_empty())
    }
}

/// The SSE-C parameters one request presents, with the FORM of each member judged and the
/// integrity check the digest member carries still to make
/// ([`PresentedCustomerKey::checked`]).
///
/// The two halves are separate because what they are about is separate: the members' own form
/// is a statement about the REQUEST, judged before anything is read, while the digest check
/// stands with the comparisons against the object or upload the parameters were presented for,
/// which can only be made once that has been read ([`checked_against`] holds their order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresentedCustomerKey {
    /// The digest this service computed from the key the request carried, which is the only
    /// thing about that key it keeps.
    computed_md5: String,
    /// The digest the request STATED, `None` for one that stated none.
    stated_md5: Option<String>,
}

impl PresentedCustomerKey {
    /// The key as these parameters name it: the algorithm S3 serves and the digest of the key
    /// the request carried — what a comparison against stored state is made with, since an
    /// object records exactly that.
    pub fn key(&self) -> CustomerKey {
        CustomerKey {
            algorithm: SSE_CUSTOMER_ALGORITHM.to_string(),
            key_md5: self.computed_md5.clone(),
        }
    }

    /// The key, once the integrity check `x-amz-server-side-encryption-customer-key-MD5`
    /// exists for has been made: the digest the request stated has to be there, and has to be
    /// the digest of the key beside it.
    pub fn checked(self) -> Result<CustomerKey, CustomerKeyRejection> {
        let Some(stated) = self.stated_md5.as_deref() else {
            return Err(CustomerKeyRejection::MissingDigest);
        };
        if stated != self.computed_md5 {
            return Err(CustomerKeyRejection::DigestMismatch);
        }
        Ok(self.key())
    }
}

/// The SSE-C parameters the three members carry, `None` for a request that carries none of
/// them, or why the ones it carries cannot be used — the FORM of those members, judged in the
/// order S3 answers for them.
///
/// The KEY comes first — recorded behaviour, where a request that gets both the key and the
/// algorithm wrong is told about the key: the member carries the secret the request is asking
/// S3 to encrypt with, so a request supplying none usable is told so whatever else it named. A
/// key that is ABSENT and one that is there and is not a key the algorithm takes are two faults
/// with two fixes, and are answered apart. Then the algorithm, which says the request is an
/// SSE-C one at all — absent, or naming an encryption S3 does not serve. And last what the
/// request asks of S3's OWN encryption, which a request supplying its own key may not also
/// name: judged BEFORE the digest of the key, because a request naming two encryption methods
/// is told to drop one rather than to add the third SSE-C header to a combination that would
/// still not be served.
///
/// What is left for [`PresentedCustomerKey::checked`] is the digest member, and for
/// [`checked_against`] the comparisons against stored state.
pub fn presented_customer_key(
    algorithm: Option<&str>,
    key: Option<&str>,
    key_md5: Option<&str>,
    managed: ManagedEncryptionAsk<'_>,
) -> Result<Option<PresentedCustomerKey>, CustomerKeyRejection> {
    fn present(member: Option<&str>) -> Option<&str> {
        member.filter(|value| !value.is_empty())
    }
    let (algorithm, key, key_md5) = (present(algorithm), present(key), present(key_md5));
    if algorithm.is_none() && key.is_none() && key_md5.is_none() {
        return Ok(None);
    }
    let Some(key) = key else {
        return Err(CustomerKeyRejection::MissingKey);
    };
    let Some(decoded) = decoded_key(key) else {
        return Err(CustomerKeyRejection::UnusableKey);
    };
    match algorithm {
        None => return Err(CustomerKeyRejection::MissingAlgorithm),
        Some(stated) if stated != SSE_CUSTOMER_ALGORITHM => {
            return Err(CustomerKeyRejection::UnsupportedAlgorithm(
                stated.to_string(),
            ))
        }
        Some(_) => {}
    }
    if let Some(named) = managed.named_algorithm() {
        return Err(CustomerKeyRejection::CombinedWithManaged(named.to_string()));
    }
    if managed.names_a_kms_key() {
        return Err(CustomerKeyRejection::MultipleMethods);
    }
    Ok(Some(PresentedCustomerKey {
        computed_md5: key_digest(&decoded),
        stated_md5: key_md5.map(str::to_string),
    }))
}

/// The key BYTES the member `key` carries, or `None` for text that is no key the algorithm
/// takes.
///
/// Text longer than [`SSE_CUSTOMER_KEY_BASE64_CHARS`] names no key of that length, so it is
/// refused on its LENGTH before anything decodes it — which is what keeps the work one header
/// can ask for bounded by the key the algorithm takes rather than by what the caller sent.
fn decoded_key(key: &str) -> Option<Vec<u8>> {
    if key.len() > SSE_CUSTOMER_KEY_BASE64_CHARS {
        return None;
    }
    let decoded = ::base64::engine::general_purpose::STANDARD.decode(key).ok()?;
    (decoded.len() == SSE_CUSTOMER_KEY_BYTES).then_some(decoded)
}

/// The customer key the three SSE-C members carry, read and checked whole: the form of each
/// member ([`presented_customer_key`]) and the integrity check of the digest
/// ([`PresentedCustomerKey::checked`]).
///
/// What a WRITE that supplies its own key takes, since the key it names is the one the object
/// is stored under and there is no stored state to judge it against. A call that presents a key
/// FOR an object or an upload takes the two halves apart, around the comparison against what
/// that object recorded ([`checked_against`]).
pub fn requested_customer_key(
    algorithm: Option<&str>,
    key: Option<&str>,
    key_md5: Option<&str>,
    managed: ManagedEncryptionAsk<'_>,
) -> Result<Option<CustomerKey>, CustomerKeyRejection> {
    presented_customer_key(algorithm, key, key_md5, managed)?
        .map(PresentedCustomerKey::checked)
        .transpose()
}

/// The base64 MD5 of the key bytes `key` — the form
/// `x-amz-server-side-encryption-customer-key-MD5` carries ("Specifies the 128-bit MD5 digest
/// of the encryption key according to RFC 1321", `PutObjectRequest$SSECustomerKeyMD5`).
///
/// The same computation the `Content-MD5` of a payload is checked by, so it is the same
/// helper ([`super::content_md5`]): one digest-and-encode in this crate, not two.
fn key_digest(key: &[u8]) -> String {
    super::content_md5(key)
}

/// One refusal of a READ, as the operation answering it renders it: the code, the status and
/// the sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadRefusal {
    /// The `<Code>` a client branches on.
    pub code: &'static str,
    /// The HTTP status it is answered with.
    pub status: u16,
    /// The `<Message>`. Fixed text for each condition: none of them states a value from the
    /// request, and none of them says anything about the key.
    pub message: &'static str,
}

/// What a customer-provided key is presented FOR, which decides what the caller is told when
/// the key is not the one the object or the upload was stored under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyUse {
    /// Reading a stored object's bytes: the key cannot open the object, which S3 answers with
    /// the authorization code and status ([`super::ACCESS_DENIED_CODE`], HTTP 403) and the
    /// SSE-C sentence that names the secret key as what was wrong ([`WRONG_KEY_MESSAGE`]), so a
    /// client can tell this apart from a caller that lacks the grant for the object.
    Read,
    /// Writing a PART of a multipart upload, judged against what the initiation settled: "this
    /// must be the same encryption key specified in the initiate multipart upload request"
    /// (`UploadPartRequest$SSECustomerKey`), so what the caller is told is about the UPLOAD's
    /// parameters rather than about reading a stored object's bytes.
    Part,
    /// Reading the SOURCE object of a copy: the `x-amz-copy-source-` members are parameters of
    /// the COPY rather than credentials for reading an object the caller addressed, so S3
    /// answers that those parameters are not the ones the source was stored under — the same
    /// sentence a part presenting another key than its upload's is told.
    CopySource,
}

/// Why a request's customer-provided key cannot be used: its own PARAMETERS, or what they are
/// against the object they were presented for.
///
/// The two carry different documents — one names the request field it is about
/// ([`CustomerKeyRejection::argument`]), the other is about the object — so they stay apart as
/// far as the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomerKeyUseRefusal {
    /// One of the three members carries something S3 cannot use.
    Parameters(CustomerKeyRejection),
    /// The parameters are well formed and are not the ones this object or upload takes.
    Object(ReadRefusal),
}

/// Why the key `presented` — already read and checked whole ([`requested_customer_key`]) —
/// cannot be used against the `stored` encryption of the object or upload it was presented for,
/// or `None` when it can.
///
/// The two comparisons against stored state, for the calls that read the three members whole
/// before the record is reached: whether the parameters apply to that record at all, and
/// whether the key is the one it was sealed with. What a PART of a multipart upload and a
/// completion of one take, where the digest the members carry is checked with the members
/// themselves (recorded response); a call presenting a key for an OBJECT takes the two halves
/// apart around this comparison ([`checked_against`]).
pub fn customer_key_use_refusal(
    stored: &super::ObjectEncryption,
    presented: Option<&CustomerKey>,
    key_use: KeyUse,
) -> Option<ReadRefusal> {
    applicability_refusal(stored, presented.is_some(), key_use)
        .or_else(|| presented.and_then(|key| mismatch_refusal(stored, key, key_use)))
}

/// The customer key `presented` names, checked against the `stored` encryption of the object it
/// was presented FOR, or why it cannot be used there.
///
/// What a call presenting a key for a stored OBJECT takes — a read of one, and the source of a
/// copy — where the parameters' own form is judged before the object is resolved
/// ([`presented_customer_key`]) and everything else once it has been, in the order S3 answers
/// for them:
///
/// 1. do these parameters APPLY to this object at all — the object was stored under a customer
///    key and the request presents NONE (its plaintext comes of that key, so there is nothing to
///    serve), or the request presents one for an object stored under some OTHER form of
///    encryption (well-formed parameters that do not apply to it). Asked FIRST, so a request
///    whose parameters do not belong to the object it addressed is told so rather than being
///    asked for the third SSE-C header it would still not be served with (recorded response);
/// 2. the integrity check `x-amz-server-side-encryption-customer-key-MD5` exists for
///    ([`PresentedCustomerKey::checked`]);
/// 3. whether the key IS the one the object records — the digest it carries against the digest
///    of the key the request carried, which is the only comparison S3 itself can make either.
///    What the caller is told for a key that is not it depends on what the key was presented
///    for ([`KeyUse`]).
///
/// A call that writes the object the key names, or presents one for an UPLOAD of its own, reads
/// the three members whole before the store is reached ([`requested_customer_key`]) and makes
/// the two comparisons above through [`customer_key_use_refusal`].
pub fn checked_against(
    stored: &super::ObjectEncryption,
    presented: Option<PresentedCustomerKey>,
    key_use: KeyUse,
) -> Result<Option<CustomerKey>, CustomerKeyUseRefusal> {
    if let Some(refusal) = applicability_refusal(stored, presented.is_some(), key_use) {
        return Err(CustomerKeyUseRefusal::Object(refusal));
    }
    let Some(presented) = presented else {
        return Ok(None);
    };
    let key = presented
        .checked()
        .map_err(CustomerKeyUseRefusal::Parameters)?;
    match mismatch_refusal(stored, &key, key_use) {
        Some(refusal) => Err(CustomerKeyUseRefusal::Object(refusal)),
        None => Ok(Some(key)),
    }
}

/// Why the parameters a request presents — `presented` is whether it presents any — do not apply
/// to the object whose `stored` encryption is given, or `None` when they do.
///
/// Both conditions are a request S3 cannot carry out at all ([`super::INVALID_REQUEST_CODE`],
/// HTTP 400), and each sentence is the whole of what the caller is told.
fn applicability_refusal(
    stored: &super::ObjectEncryption,
    presented: bool,
    key_use: KeyUse,
) -> Option<ReadRefusal> {
    let refused = |message: &'static str| {
        Some(ReadRefusal {
            code: super::INVALID_REQUEST_CODE,
            status: super::INVALID_REQUEST_STATUS,
            message,
        })
    };
    match (stored.sse_customer_key_md5.is_some(), presented) {
        (false, true) => refused(KEY_NOT_APPLICABLE_MESSAGE),
        (true, false) => refused(match key_use {
            KeyUse::Part => INITIATE_ENCRYPTED_MESSAGE,
            KeyUse::Read | KeyUse::CopySource => KEY_REQUIRED_MESSAGE,
        }),
        _ => None,
    }
}

/// Why the key `presented` is not the one the object whose `stored` encryption is given was
/// sealed with, or `None` when it is — the digest the object recorded against the digest of the
/// key the request carried.
fn mismatch_refusal(
    stored: &super::ObjectEncryption,
    presented: &CustomerKey,
    key_use: KeyUse,
) -> Option<ReadRefusal> {
    let recorded = stored.sse_customer_key_md5.as_deref()?;
    if recorded == presented.key_md5 {
        return None;
    }
    Some(match key_use {
        KeyUse::Read => ReadRefusal {
            code: super::ACCESS_DENIED_CODE,
            status: super::ACCESS_DENIED_STATUS,
            message: WRONG_KEY_MESSAGE,
        },
        KeyUse::Part | KeyUse::CopySource => ReadRefusal {
            code: super::INVALID_REQUEST_CODE,
            status: super::INVALID_REQUEST_STATUS,
            message: PARAMETERS_MISMATCH_MESSAGE,
        },
    })
}

/// The encryption an object stored under the customer key `key` carries: the algorithm and
/// the digest, and none of the members another form of encryption has — an SSE-C object
/// reports no `x-amz-server-side-encryption` at all, which is what tells a client which form
/// it was stored under.
pub fn customer_key_encryption(key: &CustomerKey) -> super::ObjectEncryption {
    super::ObjectEncryption {
        sse_customer_algorithm: Some(key.algorithm.clone()),
        sse_customer_key_md5: Some(key.key_md5.clone()),
        ..super::ObjectEncryption::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key of `SSE_CUSTOMER_KEY_BYTES` bytes, base64 encoded, with its digest — the pair a
    /// client's SDK computes for it.
    fn key_pair(seed: u8) -> (String, String) {
        let key: Vec<u8> = (0..SSE_CUSTOMER_KEY_BYTES)
            .map(|index| (index as u8).wrapping_mul(7).wrapping_add(seed))
            .collect();
        (
            ::base64::engine::general_purpose::STANDARD.encode(&key),
            key_digest(&key),
        )
    }

    /// One row of the member table: the case, the three members as the request carried them,
    /// and the whole wire answer expected (`None` for a request whose members name one usable
    /// key, or none at all).
    type MemberRow<'a> = (
        &'a str,
        Option<&'a str>,
        Option<&'a str>,
        Option<&'a str>,
        Option<Answered<'a>>,
    );

    /// The whole wire answer one rejection renders to: `<Code>`, `<Message>`, `<ArgumentName>`
    /// and `<ArgumentValue>` — spelled out by each row rather than read from the constants
    /// above, so the wording a client branches on is pinned by the test.
    type Answered<'a> = (&'a str, &'a str, &'a str, Option<&'a str>);

    /// That answer, read off a rejection.
    fn answered(rejection: &CustomerKeyRejection) -> Answered<'_> {
        let (name, value) = rejection.argument();
        (rejection.code(), rejection.message(), name, value)
    }

    /// The two codes these refusals carry (Amazon S3 API Reference, *Error responses*), the
    /// header every one of them names, and the status each is answered with.
    const INVALID_ARGUMENT: &str = "InvalidArgument";
    const INVALID_ENCRYPTION_ALGORITHM: &str = "InvalidEncryptionAlgorithmError";
    const ENCRYPTION_HEADER: &str = "x-amz-server-side-encryption";
    const BAD_REQUEST: u16 = 400;

    /// The fixed sentences S3 answers each unusable set of the three members with.
    const NEEDS_ALGORITHM: &str = "Requests specifying Server Side Encryption with Customer \
                                   provided keys must provide a valid encryption algorithm.";
    const UNSUPPORTED_ALGORITHM: &str =
        "The Encryption request you specified is not valid. Supported value: AES256.";
    const NEEDS_KEY: &str = "Requests specifying Server Side Encryption with Customer provided \
                             keys must provide an appropriate secret key.";
    const UNUSABLE_KEY: &str = "The secret key was invalid for the specified algorithm.";
    const NEEDS_DIGEST: &str = "Requests specifying Server Side Encryption with Customer \
                                provided keys must provide the client calculated MD5 of the \
                                secret key.";
    const DIGEST_MISMATCH: &str = "The calculated MD5 hash of the key did not match the hash \
                                   that was provided.";

    /// The fixed sentences S3 answers a request naming MORE THAN ONE encryption method with.
    const INCOMPATIBLE_WITH_MANAGED: &str = "Server Side Encryption with Customer provided key \
                                             is incompatible with the encryption method \
                                             specified";
    const MULTIPLE_METHODS: &str =
        "Multiple server side encryption methods are specified, only one method is allowed";

    /// `bytes` bytes of key material, base64 encoded — a key of any length, for the rows about
    /// a key that is not one the algorithm takes.
    fn key_of(bytes: usize) -> String {
        ::base64::engine::general_purpose::STANDARD.encode(vec![7_u8; bytes])
    }

    /// RULE: each of the three members is judged for ITS OWN fault, and every fault carries the
    /// sentence S3 publishes for that fault — a key that is absent and a key that is there and
    /// is not one the stated algorithm takes are two different answers, and an algorithm S3
    /// does not serve carries its own code and echoes the value the request named.
    #[test]
    fn every_unusable_member_set_carries_its_own_refusal() {
        let (key, digest) = key_pair(1);
        let (other_key, other_digest) = key_pair(2);
        // (case, algorithm, key, digest, the answer expected)
        let mut rows: Vec<MemberRow<'_>> = vec![
            ("no member at all", None, None, None, None),
            (
                "every member, consistent",
                Some(SSE_CUSTOMER_ALGORITHM),
                Some(&key),
                Some(&digest),
                None,
            ),
            (
                "a key with no algorithm",
                None,
                Some(&key),
                Some(&digest),
                Some((INVALID_ARGUMENT, NEEDS_ALGORITHM, ENCRYPTION_HEADER, None)),
            ),
            (
                "an algorithm and no key",
                Some(SSE_CUSTOMER_ALGORITHM),
                None,
                Some(&digest),
                Some((INVALID_ARGUMENT, NEEDS_KEY, ENCRYPTION_HEADER, None)),
            ),
            (
                "an algorithm and an empty key",
                Some(SSE_CUSTOMER_ALGORITHM),
                Some(""),
                Some(&digest),
                Some((INVALID_ARGUMENT, NEEDS_KEY, ENCRYPTION_HEADER, None)),
            ),
            (
                "a key with no digest of it",
                Some(SSE_CUSTOMER_ALGORITHM),
                Some(&key),
                None,
                Some((INVALID_ARGUMENT, NEEDS_DIGEST, ENCRYPTION_HEADER, None)),
            ),
            (
                "another key's digest",
                Some(SSE_CUSTOMER_ALGORITHM),
                Some(&other_key),
                Some(&digest),
                Some((INVALID_ARGUMENT, DIGEST_MISMATCH, ENCRYPTION_HEADER, None)),
            ),
        ];

        // Every length of key material but the one the algorithm takes, and text that is no
        // base64 at all: a key that is THERE and unusable, whichever way it is unusable.
        let unusable: Vec<String> = [16, 31, 33, 48]
            .into_iter()
            .map(key_of)
            .chain(["not base64 at all!".to_string()])
            .collect();
        for material in &unusable {
            rows.push((
                "a key that is not one the algorithm takes",
                Some(SSE_CUSTOMER_ALGORITHM),
                Some(material),
                Some(&digest),
                Some((INVALID_ARGUMENT, UNUSABLE_KEY, ENCRYPTION_HEADER, None)),
            ));
        }

        // And every algorithm that is not the one S3 serves, spelled as the request spelled it:
        // the refusal echoes that value, so what is pinned is that it comes from the request.
        for algorithm in ["AES128", "AES192", "aes256", "AES-256", "aws:kms"] {
            rows.push((
                "an algorithm S3 does not serve",
                Some(algorithm),
                Some(&key),
                Some(&digest),
                Some((
                    INVALID_ENCRYPTION_ALGORITHM,
                    UNSUPPORTED_ALGORITHM,
                    ENCRYPTION_HEADER,
                    Some(algorithm),
                )),
            ));
        }

        for (case, algorithm, provided, stated, expected) in rows {
            let case = format!("{case} ({algorithm:?}, {stated:?})");
            let outcome = requested_customer_key(
                algorithm,
                provided,
                stated,
                ManagedEncryptionAsk::default(),
            );
            match (&outcome, expected) {
                (Err(rejection), Some(expected)) => assert_eq!(
                    answered(rejection),
                    expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    answered(rejection)
                ),
                (Ok(_), None) => {}
                _ => panic!("case {case:?}: expected {expected:?}, got {outcome:?}"),
            }
            // Whatever the fault, the status is the 400 of a value the request carried.
            if let Err(rejection) = &outcome {
                assert_eq!(
                    rejection.status(),
                    BAD_REQUEST,
                    "case {case:?}: expected HTTP {BAD_REQUEST}, got {}",
                    rejection.status()
                );
            }
        }

        // The set that IS usable names the algorithm S3 serves and the digest of the key it was
        // given, which is what every later call presenting that key is matched against.
        let accepted = requested_customer_key(
            Some(SSE_CUSTOMER_ALGORITHM),
            Some(&key),
            Some(&digest),
            ManagedEncryptionAsk::default(),
        );
        assert_eq!(
            accepted.as_ref().ok(),
            Some(&Some(CustomerKey {
                algorithm: SSE_CUSTOMER_ALGORITHM.to_string(),
                key_md5: digest.clone(),
            })),
            "case \"every member, consistent\": expected the key to be kept as its algorithm \
             and its digest, got {accepted:?}"
        );
        assert_ne!(
            digest, other_digest,
            "case \"another key's digest\": two different keys must have different digests"
        );
    }

    /// RULE: one request selects ONE server-side encryption method, so a request supplying its
    /// own key may not also name S3-managed encryption — the refusal echoing the ALGORITHM
    /// where the request named one, and stating that only one method is allowed where the
    /// method is named by the KMS KEY rather than by the algorithm header itself.
    ///
    /// The rows span the published `ServerSideEncryption` values (the catalog
    /// `crate::ops::types::SERVER_SIDE_ENCRYPTION_VALUES`, read off the model's own enum) and
    /// both ways of naming one, rather than the one combination a recorded call used.
    #[test]
    fn a_customer_key_beside_any_other_method_is_refused_for_the_combination() {
        let (key, digest) = key_pair(3);
        let present = |managed: ManagedEncryptionAsk<'_>| {
            requested_customer_key(
                Some(SSE_CUSTOMER_ALGORITHM),
                Some(&key),
                Some(&digest),
                managed,
            )
        };

        // Every algorithm the managed header can name: the refusal states the incompatibility
        // and echoes the algorithm asked for.
        for algorithm in crate::ops::types::SERVER_SIDE_ENCRYPTION_VALUES {
            let outcome = present(ManagedEncryptionAsk {
                algorithm: Some(algorithm),
                ..ManagedEncryptionAsk::default()
            });
            let Err(rejection) = &outcome else {
                panic!("case {algorithm:?}: the combination must be refused, got {outcome:?}");
            };
            assert_eq!(
                answered(rejection),
                (
                    INVALID_ARGUMENT,
                    INCOMPATIBLE_WITH_MANAGED,
                    ENCRYPTION_HEADER,
                    Some(*algorithm)
                ),
                "case {algorithm:?}: expected the incompatible-encryption refusal echoing the \
                 algorithm, got {:?}",
                answered(rejection)
            );
        }

        // And every member that names S3-managed encryption WITHOUT naming the algorithm: the
        // request names two methods where one is allowed, and no one value is at fault.
        let kms_key = "arn:aws:kms:us-east-1:123456789012:key/abc";
        let qualifiers: [(&str, ManagedEncryptionAsk<'_>); 2] = [
            (
                "a KMS key id",
                ManagedEncryptionAsk {
                    kms_key_id: Some(kms_key),
                    ..ManagedEncryptionAsk::default()
                },
            ),
            (
                "a KMS key id with an empty algorithm header",
                ManagedEncryptionAsk {
                    algorithm: Some(""),
                    kms_key_id: Some(kms_key),
                },
            ),
        ];
        for (case, managed) in qualifiers {
            let outcome = present(managed);
            let Err(rejection) = &outcome else {
                panic!("case {case:?}: the combination must be refused, got {outcome:?}");
            };
            assert_eq!(
                answered(rejection),
                (
                    INVALID_ARGUMENT,
                    MULTIPLE_METHODS,
                    ENCRYPTION_HEADER,
                    Some("")
                ),
                "case {case:?}: expected the multiple-methods refusal, got {:?}",
                answered(rejection)
            );
        }

        // The boundary: a request that names no other method is served, and a header present
        // with no value names none.
        let served: [(&str, ManagedEncryptionAsk<'_>); 3] = [
            ("no managed member at all", ManagedEncryptionAsk::default()),
            (
                "an algorithm header with no value",
                ManagedEncryptionAsk {
                    algorithm: Some(""),
                    ..ManagedEncryptionAsk::default()
                },
            ),
            (
                "a KMS key id header with no value",
                ManagedEncryptionAsk {
                    kms_key_id: Some(""),
                    ..ManagedEncryptionAsk::default()
                },
            ),
        ];
        for (case, managed) in served {
            let outcome = present(managed);
            assert_eq!(
                outcome.as_ref().ok(),
                Some(&Some(CustomerKey {
                    algorithm: SSE_CUSTOMER_ALGORITHM.to_string(),
                    key_md5: digest.clone(),
                })),
                "case {case:?}: a request naming one method must be served, got {outcome:?}"
            );
        }
    }

    /// One row of the presented-key table: the case, the encryption the object (or upload) was
    /// stored under, the three members the request carried, what the key is presented FOR, and
    /// the code, status and sentence expected (`None` for a request that is served).
    type PresentedRow<'a> = (
        &'a str,
        &'a super::super::ObjectEncryption,
        (Option<&'a str>, Option<&'a str>, Option<&'a str>),
        KeyUse,
        Option<(&'a str, u16, &'a str)>,
    );

    /// The wire answer one refusal of a presented key renders to.
    fn answered_refusal(refusal: &CustomerKeyUseRefusal) -> (&'static str, u16, &'static str) {
        match refusal {
            CustomerKeyUseRefusal::Parameters(rejection) => {
                (rejection.code(), rejection.status(), rejection.message())
            }
            CustomerKeyUseRefusal::Object(ReadRefusal {
                code,
                status,
                message,
            }) => (code, *status, message),
        }
    }

    /// The encryption of an object sealed with the customer key whose digest is `digest`, of one
    /// sealed under an S3-managed algorithm, and of one held in the clear — the three states a
    /// presented key is judged against.
    fn sealed_with(digest: &str) -> super::super::ObjectEncryption {
        super::super::ObjectEncryption {
            sse_customer_algorithm: Some(SSE_CUSTOMER_ALGORITHM.to_string()),
            sse_customer_key_md5: Some(digest.to_string()),
            ..super::super::ObjectEncryption::default()
        }
    }

    /// RULE: a key presented for a stored OBJECT — a read of one, or the source of a copy — is
    /// judged against that object before the integrity check its digest member carries:
    /// parameters that do not apply to the object at all are refused as inapplicable whatever
    /// else the set carries, and only then is the digest the request stated checked and the key
    /// compared with the one the object was sealed with.
    #[test]
    fn a_key_presented_for_an_object_is_judged_against_it_before_its_digest() {
        let (key, digest) = key_pair(5);
        let (other_key, other_digest) = key_pair(6);
        let sealed = sealed_with(&digest);
        let managed = super::super::ObjectEncryption {
            sse_algorithm: Some("aws:kms".to_string()),
            ..super::super::ObjectEncryption::default()
        };
        let plain = super::super::ObjectEncryption::default();
        let whole = (
            Some(SSE_CUSTOMER_ALGORITHM),
            Some(key.as_str()),
            Some(digest.as_str()),
        );
        let without_digest = (Some(SSE_CUSTOMER_ALGORITHM), Some(key.as_str()), None);
        let another = (
            Some(SSE_CUSTOMER_ALGORITHM),
            Some(other_key.as_str()),
            Some(other_digest.as_str()),
        );
        let none = (None, None, None);
        let not_applicable = Some((
            super::super::INVALID_REQUEST_CODE,
            BAD_REQUEST,
            KEY_NOT_APPLICABLE_MESSAGE,
        ));
        // (case, the source's encryption, the members presented, what for, the answer expected)
        let rows: Vec<PresentedRow<'_>> = vec![
            // A key for an object sealed with no customer key of its own does not apply to it —
            // and that is the answer whether or not the request stated the digest, because what
            // is wrong is the parameters belonging to that object at all.
            (
                "a whole key for an object sealed with none",
                &plain,
                whole,
                KeyUse::Read,
                not_applicable,
            ),
            (
                "a key with no digest for an object sealed with none",
                &plain,
                without_digest,
                KeyUse::Read,
                not_applicable,
            ),
            (
                "a key with no digest for an object sealed with another form",
                &managed,
                without_digest,
                KeyUse::Read,
                not_applicable,
            ),
            (
                "a whole key for a source sealed with none",
                &plain,
                whole,
                KeyUse::CopySource,
                not_applicable,
            ),
            (
                "a key with no digest for a source sealed with none",
                &plain,
                without_digest,
                KeyUse::CopySource,
                not_applicable,
            ),
            (
                "a key with no digest for a source sealed with another form",
                &managed,
                without_digest,
                KeyUse::CopySource,
                not_applicable,
            ),
            // Where the parameters DO apply, the digest the request stated is checked next, and
            // then whether the key is the object's own.
            (
                "the object's own key with no digest of it",
                &sealed,
                without_digest,
                KeyUse::Read,
                Some((INVALID_ARGUMENT, BAD_REQUEST, NEEDS_DIGEST)),
            ),
            (
                "the source's own key with no digest of it",
                &sealed,
                without_digest,
                KeyUse::CopySource,
                Some((INVALID_ARGUMENT, BAD_REQUEST, NEEDS_DIGEST)),
            ),
            (
                "another key for a sealed object",
                &sealed,
                another,
                KeyUse::Read,
                Some((
                    super::super::ACCESS_DENIED_CODE,
                    super::super::ACCESS_DENIED_STATUS,
                    WRONG_KEY_MESSAGE,
                )),
            ),
            (
                "another key for a sealed source",
                &sealed,
                another,
                KeyUse::CopySource,
                Some((
                    super::super::INVALID_REQUEST_CODE,
                    BAD_REQUEST,
                    PARAMETERS_MISMATCH_MESSAGE,
                )),
            ),
            (
                "no key for a sealed object",
                &sealed,
                none,
                KeyUse::Read,
                Some((
                    super::super::INVALID_REQUEST_CODE,
                    BAD_REQUEST,
                    KEY_REQUIRED_MESSAGE,
                )),
            ),
            (
                "no key for a sealed source",
                &sealed,
                none,
                KeyUse::CopySource,
                Some((
                    super::super::INVALID_REQUEST_CODE,
                    BAD_REQUEST,
                    KEY_REQUIRED_MESSAGE,
                )),
            ),
            // And the ones that are no refusal at all.
            (
                "the key the object was sealed with",
                &sealed,
                whole,
                KeyUse::Read,
                None,
            ),
            (
                "the key the source was sealed with",
                &sealed,
                whole,
                KeyUse::CopySource,
                None,
            ),
            (
                "no key for an object sealed with none",
                &plain,
                none,
                KeyUse::Read,
                None,
            ),
        ];

        for (case, stored, (algorithm, provided, stated), key_use, expected) in rows {
            let case = format!("{case} for {key_use:?}");
            let presented = presented_customer_key(
                algorithm,
                provided,
                stated,
                ManagedEncryptionAsk::default(),
            )
            .unwrap_or_else(|rejection| {
                panic!("case {case:?}: the members must parse, got {rejection:?}")
            });
            let outcome = checked_against(stored, presented, key_use);
            match (&outcome, expected) {
                (Err(refusal), Some(expected)) => assert_eq!(
                    answered_refusal(refusal),
                    expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    answered_refusal(refusal)
                ),
                (Ok(_), None) => {}
                _ => panic!("case {case:?}: expected {expected:?}, got {outcome:?}"),
            }
        }
    }

    /// One row of the whole-key table: the case, the encryption the object or upload records,
    /// the key the request presents (`None` for one presenting none), what it is presented FOR,
    /// and the code, status and sentence expected (`None` for a request that is served).
    type WholeKeyRow<'a> = (
        &'a str,
        &'a super::super::ObjectEncryption,
        Option<CustomerKey>,
        KeyUse,
        Option<(&'a str, u16, &'a str)>,
    );

    /// RULE: a key read whole is judged against the object or upload it was presented for by the
    /// digest that object recorded — a request presenting none for an object sealed with one
    /// cannot be served, one presenting a key for an object sealed with none names parameters
    /// that do not apply, and one presenting another key is told so in the words of what it was
    /// presented for: the authorization status for reading an object's bytes, and the
    /// parameters of the upload or copy for a part and a copy source.
    #[test]
    fn a_whole_key_is_judged_by_the_digest_the_object_recorded() {
        let (_, digest) = key_pair(7);
        let (_, other_digest) = key_pair(8);
        let sealed = sealed_with(&digest);
        let plain = super::super::ObjectEncryption::default();
        let key = |md5: &str| {
            Some(CustomerKey {
                algorithm: SSE_CUSTOMER_ALGORITHM.to_string(),
                key_md5: md5.to_string(),
            })
        };
        let wrong_key = Some((
            super::super::ACCESS_DENIED_CODE,
            super::super::ACCESS_DENIED_STATUS,
            WRONG_KEY_MESSAGE,
        ));
        let parameters_mismatch = Some((
            super::super::INVALID_REQUEST_CODE,
            BAD_REQUEST,
            PARAMETERS_MISMATCH_MESSAGE,
        ));
        let key_required = Some((
            super::super::INVALID_REQUEST_CODE,
            BAD_REQUEST,
            KEY_REQUIRED_MESSAGE,
        ));
        let not_applicable = Some((
            super::super::INVALID_REQUEST_CODE,
            BAD_REQUEST,
            KEY_NOT_APPLICABLE_MESSAGE,
        ));
        // (case, the recorded encryption, the key presented, what for, the answer expected)
        let rows: Vec<WholeKeyRow<'_>> = vec![
            (
                "another key for a sealed object",
                &sealed,
                key(&other_digest),
                KeyUse::Read,
                wrong_key,
            ),
            (
                "another key for a part of an upload initiated with one",
                &sealed,
                key(&other_digest),
                KeyUse::Part,
                parameters_mismatch,
            ),
            (
                "another key for a sealed copy source",
                &sealed,
                key(&other_digest),
                KeyUse::CopySource,
                parameters_mismatch,
            ),
            ("no key for a sealed object", &sealed, None, KeyUse::Read, key_required),
            (
                "no key for a sealed copy source",
                &sealed,
                None,
                KeyUse::CopySource,
                key_required,
            ),
            (
                "no key for a part of an upload initiated with one",
                &sealed,
                None,
                KeyUse::Part,
                Some((
                    super::super::INVALID_REQUEST_CODE,
                    BAD_REQUEST,
                    INITIATE_ENCRYPTED_MESSAGE,
                )),
            ),
            (
                "a key for an object sealed with none",
                &plain,
                key(&digest),
                KeyUse::Read,
                not_applicable,
            ),
            (
                "a key for a part of an upload initiated with none",
                &plain,
                key(&digest),
                KeyUse::Part,
                not_applicable,
            ),
            (
                "the key the object was sealed with",
                &sealed,
                key(&digest),
                KeyUse::Read,
                None,
            ),
            (
                "the key the upload was initiated with",
                &sealed,
                key(&digest),
                KeyUse::Part,
                None,
            ),
            (
                "no key for an object sealed with none",
                &plain,
                None,
                KeyUse::Read,
                None,
            ),
        ];

        for (case, stored, presented, key_use, expected) in rows {
            let case = format!("{case} for {key_use:?}");
            let refusal = customer_key_use_refusal(stored, presented.as_ref(), key_use);
            assert_eq!(
                refusal.map(|refusal| (refusal.code, refusal.status, refusal.message)),
                expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }

        // The wrong-key refusal is NOT the generic authorization sentence: a client must be
        // able to tell a bad secret key from a missing grant for the object.
        assert_ne!(
            WRONG_KEY_MESSAGE,
            super::super::ACCESS_DENIED_MESSAGE,
            "case \"another key for a sealed object\": the wrong-key refusal must carry its own \
             sentence"
        );
    }
}

