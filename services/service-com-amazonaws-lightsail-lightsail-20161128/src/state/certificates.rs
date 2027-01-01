// SPDX-License-Identifier: CC0-1.0

//! Stored SSL/TLS certificates: what the account requested for a set of domain
//! names, how its validation stands, and when it may be attached to a
//! distribution.

use super::*;

/// The `resourceType` a certificate and its operations report, from the modelled
/// `ResourceType` enum.
pub const RESOURCE_TYPE_CERTIFICATE: &str = "Certificate";

/// The `resourceType` a content delivery network distribution reports, from the
/// modelled `ResourceType` enum — the value the
/// `LightsailDistribution$resourceType` documentation names ("The Lightsail
/// resource type (`Distribution`)").
pub const RESOURCE_TYPE_DISTRIBUTION: &str = "Distribution";

/// The resource portion a certificate ARN carries before its id. Mirrors the
/// `Instance/<uuid>` form the modelled `Instance$arn` documentation shows, with
/// this resource's own `ResourceType` value.
pub const CERTIFICATE_ARN_RESOURCE_PREFIX: &str = "Certificate/";

/// The `CertificateStatus` a certificate this account just requested is in, from
/// the modelled enum: Lightsail has to validate the domain before the
/// certificate authority issues it.
pub const CERTIFICATE_STATUS_PENDING_VALIDATION: &str = "PENDING_VALIDATION";

/// The `CertificateStatus` of a validated certificate, from the modelled enum.
/// `AttachCertificateToDistribution`'s `certificateName` documentation says
/// "Only certificates with a status of ISSUED can be attached to a
/// distribution".
pub const CERTIFICATE_STATUS_ISSUED: &str = "ISSUED";

/// The `CertificateStatus` of a certificate request whose domain validation did
/// not succeed, from the modelled enum: a TERMINAL state — nothing validates the
/// request afterwards — whose reason `Certificate$requestFailureReason` carries.
pub const CERTIFICATE_STATUS_FAILED: &str = "FAILED";

/// The instant the validation of a certificate requested at `now_ms` settles:
/// the one transition span every clock-owed state of this service settles after
/// ([`STATE_TRANSITION_MILLIS`]).
///
/// The span is deliberately non-zero, so a caller that reads straight after
/// `CreateCertificate` still sees the certificate being validated and an attach
/// made straight after it is still refused.
pub fn certificate_validation_due_ms(now_ms: i64) -> i64 {
    now_ms.saturating_add(STATE_TRANSITION_MILLIS)
}

/// The `CertificateDomainValidationStatus` of a domain whose validation is still
/// outstanding, from the modelled enum.
pub const DOMAIN_VALIDATION_STATUS_PENDING: &str = "PENDING_VALIDATION";

/// The `CertificateDomainValidationStatus` of a validated domain, from the
/// modelled enum.
pub const DOMAIN_VALIDATION_STATUS_SUCCESS: &str = "SUCCESS";

/// The `CertificateDomainValidationStatus` of a domain whose validation did not
/// succeed, from the modelled enum.
pub const DOMAIN_VALIDATION_STATUS_FAILED: &str = "FAILED";

/// The algorithm a Lightsail certificate's key pair is generated with, as
/// `Certificate$keyAlgorithm` reports it.
///
/// Lightsail requests a 2048-bit RSA key pair for every certificate — its
/// `CreateCertificate` takes no key-algorithm parameter, so there is no other to
/// ask for — and reports the algorithm in the hyphenated form the certificates
/// of a load balancer report it in
/// ([`LOAD_BALANCER_TLS_CERTIFICATE_KEY_ALGORITHM`]), which is one answer for
/// both kinds of certificate this service holds.
pub const CERTIFICATE_KEY_ALGORITHM: &str = LOAD_BALANCER_TLS_CERTIFICATE_KEY_ALGORITHM;

/// The certificate authority that issued the certificate, as
/// `Certificate$issuerCA` reports it: Amazon's own, because Lightsail requests
/// the certificate from AWS Certificate Manager rather than from a CA the caller
/// names.
pub const CERTIFICATE_ISSUER_CA: &str = "Amazon";

/// The `EligibleToRenew` of a certificate Lightsail's managed renewal will not
/// renew yet, as `Certificate$eligibleToRenew` ("The renewal eligibility of the
/// certificate") reports it.
pub const CERTIFICATE_INELIGIBLE_TO_RENEW: &str = "INELIGIBLE";

/// The `EligibleToRenew` of a certificate whose managed renewal has come due.
pub const CERTIFICATE_ELIGIBLE_TO_RENEW: &str = "ELIGIBLE";

/// How long before an issued certificate expires its managed renewal makes it
/// eligible for renewal.
///
/// A DOCUMENTED duration, not a chosen one: AWS documents that the managed
/// renewal of an ACM certificate — which a Lightsail certificate is — begins 60
/// days before the certificate expires, so a certificate further from its
/// expiry than that is not eligible to be renewed.
pub const CERTIFICATE_RENEWAL_WINDOW_MILLIS: i64 = 60 * 24 * 60 * 60 * 1_000;

/// "Describes the creation state of the canonical name (CNAME) records that are
/// automatically added by Amazon Lightsail to the DNS of a domain to validate
/// domain ownership" (the modelled `DnsRecordCreationState` documentation), for
/// a validation record no such DNS record has been created for.
///
/// The object is REPORTED, with NO status code and NO message in it: the state
/// describes a run of automatic record creation, which Lightsail performs only
/// for a domain whose DNS zone it manages, and this emulator publishes no
/// validation record in a zone ([`StoredCertificate::detail`]). A code would
/// name a run that never started, and leaving the object out would read as
/// "this record has no creation state" to a client that walks into it to drive
/// validation.
///
/// The ONE owner of that answer, so the certificates of the account and the
/// certificates of a load balancer report the state of their validation records
/// alike.
pub fn dns_record_creation_state() -> DnsRecordCreationState {
    DnsRecordCreationState::default()
}

/// How long an issued certificate stays valid: `notAfter` is `notBefore` plus
/// this span.
///
/// A DOCUMENTED duration, not a chosen one: AWS documents that "ACM
/// certificates are valid for 13 months (395 days)", and a Lightsail
/// certificate is an ACM certificate.
pub const CERTIFICATE_VALIDITY_MILLIS: i64 = 395 * 24 * 60 * 60 * 1_000;

/// The `availabilityZone` the operation-log entries of a certificate call name:
/// every zone of the certificate's Region, as the recorded entries of those calls
/// spell the collective token.
///
/// `ResourceLocation$availabilityZone` is reported for every entry, zonal or not,
/// and a certificate is held by its Region as a whole. The other Region-wide
/// records of this service report that collective token in lower case
/// ([`AVAILABILITY_ZONE_ALL`]); the certificate calls are recorded reporting it in
/// upper case, and what each call is recorded answering is what it answers.
pub const CERTIFICATE_AVAILABILITY_ZONE_ALL: &str = "ALL";

/// Where a certificate requested through `region`'s endpoint lives: that Region
/// as a whole ([`CERTIFICATE_AVAILABILITY_ZONE_ALL`]).
///
/// The ONE owner of a certificate's location, so the record and every
/// operation-log entry about it name the same place.
pub fn certificate_location(region: &str) -> StoredLocation {
    StoredLocation {
        availability_zone: Some(CERTIFICATE_AVAILABILITY_ZONE_ALL.to_string()),
        region_name: region.to_string(),
    }
}

/// Refuse `name` unless it is a domain name a certificate of the account may
/// cover, answering the constraint it broke.
///
/// The rule is [`validate_domain_name`]'s — DNS's own syntax — WIDENED by the
/// leftmost `*` label (RFC 4592 §2.1.1) a certificate may be requested for: the
/// recorded service serves a request whose alternate domain is such an entry, and
/// a certificate covering `*.example.com` secures every name under it, so the
/// wildcard is part of what a certificate's domain names may be. The label is
/// only ever the leftmost one, and what follows it has to be a domain name in its
/// own right.
///
/// A certificate of a LOAD BALANCER is not covered: `CreateLoadBalancerTlsCertificate`
/// documents its own answer ("We do not support wildcards (*.example.com)"), so
/// that path keeps the narrower rule.
pub fn validate_certificate_domain_name(name: &str) -> Result<(), String> {
    match name.strip_prefix("*.") {
        None => validate_domain_name(name),
        Some(covered) => validate_domain_name(covered).map_err(|detail| {
            format!("the '*' wildcard covers '{covered}', which is no domain name: {detail}")
        }),
    }
}

/// The `RequestFailureReason` of a certificate request Lightsail could not
/// establish the ownership of the domains of, as
/// `Certificate$requestFailureReason` reports it: "Lightsail requires additional
/// information to process this certificate request. This can happen as a
/// fraud-protection measure".
///
/// `Certificate$requestFailureReason` is "the validation failure reason, IF ANY,
/// of the certificate", and the member targets the `RequestFailureReason` shape
/// whose documented values this is one of — so a certificate with no failure to
/// report leaves the member out rather than reporting a value that names no
/// reason ([`StoredCertificate::detail`]).
pub const CERTIFICATE_ADDITIONAL_VERIFICATION_REQUIRED: &str = "ADDITIONAL_VERIFICATION_REQUIRED";

/// The name of the Lightsail DNS zone whose recordset would hold the validation
/// records of the covered domain `domain_name`: the REGISTERED domain that name
/// sits under, which is the name a zone of this account is held by
/// ([`is_zone_domain_name`]). `None` for a name no domain is registered under.
///
/// A leftmost `*` label covers names inside the zone of what follows it (RFC
/// 4592 §2.1.1), so it is not part of the zone's own name; names are not case
/// sensitive (RFC 4343), so the answer is lower case, as is every zone name it
/// is compared against.
///
/// The registered domain is the one the Public Suffix List answers, read through
/// the tree's one home for that list ([`::service_common::public_suffix`]).
///
/// The ONE owner of that mapping, so the certificates of the account resolve a
/// covered domain to a zone of this store exactly as a zone's own recordset
/// addresses the names inside it.
pub fn certificate_validation_zone_name(domain_name: &str) -> Option<String> {
    let covered = domain_name.strip_prefix("*.").unwrap_or(domain_name);
    let lowercased = covered.to_ascii_lowercase();
    ::service_common::public_suffix::registered_domain_of(&lowercased)
}

/// Why the validation of a certificate request did not succeed, and the covered
/// domain it stopped at.
///
/// Both halves are decided at once, when the validation falls due
/// ([`StoredCertificate::settle_validation`]), so the reason the certificate
/// reports and the validation record that carries the failure cannot name
/// different domains.
#[derive(Debug, Clone)]
pub struct CertificateValidationFailure {
    /// The `RequestFailureReason` the certificate reports, which is what
    /// `Certificate$requestFailureReason` carries.
    pub reason: &'static str,
    /// The covered domain whose ownership Lightsail could not establish. Its
    /// own validation record reports the failure; the domains validation never
    /// reached are left outstanding.
    pub domain_name: String,
}

/// The `CertificateDomainValidationStatus` the validation record of the covered
/// domain at `covered_index` reports, for a certificate the authority has
/// `issued` or whose validation stopped at `failed_index`.
///
/// Validation walks the domains a certificate covers in order and stops at the
/// first one whose ownership it cannot establish: the domains before it are
/// validated, that one failed, and the ones after it were never reached, so
/// their validation is still outstanding.
fn domain_validation_status(
    covered_index: usize,
    issued: bool,
    failed_index: Option<usize>,
) -> &'static str {
    if issued {
        return DOMAIN_VALIDATION_STATUS_SUCCESS;
    }
    match failed_index {
        None => DOMAIN_VALIDATION_STATUS_PENDING,
        Some(failed) if covered_index < failed => DOMAIN_VALIDATION_STATUS_SUCCESS,
        Some(failed) if covered_index == failed => DOMAIN_VALIDATION_STATUS_FAILED,
        Some(_) => DOMAIN_VALIDATION_STATUS_PENDING,
    }
}

/// How Lightsail words the refusal of a certificate request under a name this
/// account already holds: "The resource &lt;certificateName&gt; already exist".
///
/// The fixed text is AWS's — "The resource " and " already exist", the singular
/// "exist" included — and the one variable part is the name the request carried,
/// copied verbatim and unquoted. The CERTIFICATE family words that condition this
/// way rather than with the sentence the other creates of this service share
/// ([`super::names_already_in_use_message`]), which is why the wording belongs to
/// the resource kind and not to the condition alone; it is the sentence the
/// recorded refusal of a second `CreateCertificate` of a held name carries,
/// beside the exception's own name as the refusal's class
/// ([`crate::scaffolded::invalid_input_rule`]).
pub fn certificate_already_exists_message(name: &str) -> String {
    format!("The resource {name} already exist")
}

/// The most alternate domains one certificate may carry.
///
/// A DOCUMENTED limit, not a guard: the modelled
/// `CreateCertificate$subjectAlternativeNames` documentation says "You can
/// specify a maximum of nine alternate domains (in addition to the primary
/// domain name)".
pub const MAX_SUBJECT_ALTERNATIVE_NAMES: usize = 9;

/// The most domain names one certificate may cover altogether: its primary
/// domain plus the [`MAX_SUBJECT_ALTERNATIVE_NAMES`] alternate domains it may
/// carry "in addition to the primary domain name".
pub const MAX_CERTIFICATE_DOMAIN_NAMES: usize = MAX_SUBJECT_ALTERNATIVE_NAMES + 1;

/// The sentence Lightsail refuses a certificate request covering more domain
/// names than one certificate may with: fixed text stating the service limit,
/// with the limit itself as its only variable part.
pub fn too_many_certificate_domain_names_message() -> String {
    format!("A maximum of {MAX_CERTIFICATE_DOMAIN_NAMES} domain names are allowed per certificate.")
}

/// Why the domain names a certificate request named are not ones one certificate
/// may cover.
///
/// Two refusals, because a client repairs them differently and Lightsail reports
/// them in different classes: the service LIMIT on how many domain names one
/// certificate covers, and anything else about the list the service does not
/// accept.
#[derive(Debug, Clone)]
pub enum CertificateNamesRefusal {
    /// The request named more domain names than one certificate may cover
    /// ([`MAX_CERTIFICATE_DOMAIN_NAMES`]), which Lightsail states in
    /// [`too_many_certificate_domain_names_message`].
    TooManyDomainNames,
    /// Something else about the requested list: an entry that is no domain name,
    /// or more entries than this service reads for one certificate. The message
    /// names the member and the constraint.
    Invalid(String),
}

impl CertificateNamesRefusal {
    /// The sentence this refusal is answered with.
    pub fn message(self) -> String {
        match self {
            Self::TooManyDomainNames => too_many_certificate_domain_names_message(),
            Self::Invalid(message) => message,
        }
    }
}

/// The alternate domains an account's SSL/TLS certificate covers for the
/// `domainName`/`subjectAlternativeNames` pair a request asked for, or the
/// refusal that list earned.
///
/// Two rules, and they are asked in the order Lightsail answers them. The LIMIT
/// is on the domain names the request NAMES — its primary domain and every entry
/// of the list as it was sent, [`MAX_CERTIFICATE_DOMAIN_NAMES`] of them — so a
/// request past it is refused with the sentence stating the service limit
/// whatever the de-duping below would have left. What is STORED is then
/// [`requested_alternative_domain_names`]' reduction, the one owner of that rule
/// for every certificate this store holds: a name the list repeats, and a name
/// that already IS the certificate's primary domain, add no domain to the
/// certificate.
///
/// The primary domain is validated by the caller, which has its own
/// `domainName` refusal to answer with.
pub fn certificate_subject_alternative_names(
    domain_name: &str,
    requested: Vec<String>,
) -> Result<Vec<String>, CertificateNamesRefusal> {
    // The limit counts the domain names the REQUEST names — its primary domain
    // and every entry of the list as it was sent — so it is applied before the
    // de-duping below, which decides what the certificate STORES rather than how
    // many names the caller asked for. A caller that asks for one domain twice
    // has asked for two of its ten.
    if requested.len() >= MAX_CERTIFICATE_DOMAIN_NAMES {
        return Err(CertificateNamesRefusal::TooManyDomainNames);
    }
    requested_alternative_domain_names(
        "subjectAlternativeNames",
        domain_name,
        requested,
        MAX_SUBJECT_ALTERNATIVE_NAMES,
        validate_certificate_domain_name,
    )
    .map_err(|refusal| match refusal {
        AlternativeNamesRefusal::TooMany { .. } => CertificateNamesRefusal::TooManyDomainNames,
        AlternativeNamesRefusal::Invalid(message) => CertificateNamesRefusal::Invalid(message),
    })
}
/// The most SSL/TLS certificates this emulator will hold.
///
/// Emulator resource guard, NOT an AWS quota: a create that would exceed it is
/// refused with the modelled `InvalidInputException`.
pub const MAX_CERTIFICATES: usize = 500;

/// How many certificates one `GetCertificates` page carries.
///
/// CHOSEN: Lightsail publishes no page size for this operation, only that the
/// response carries a `nextPageToken` when more certificates remain.
pub const CERTIFICATE_PAGE_SIZE: usize = 10;

/// The ARN of the certificate `id`, requested in `region`.
///
/// A certificate is requested wherever its caller is — the same call creates the
/// certificate a CONTAINER SERVICE is given its public domain names with, and that
/// API is served in every Region; only ATTACHING a certificate to a distribution
/// is restricted to [`DISTRIBUTION_REGION_NAME`] ("only certificates created in
/// the us-east-1 Amazon Web Services Region can be attached to Lightsail
/// distributions"). So the Region its ARN carries is the one the request that
/// asked for it was made in.
pub fn certificate_arn(region: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("{CERTIFICATE_ARN_RESOURCE_PREFIX}{id}"),
    )
}

/// Why the certificate `certificate` is not one a CDN distribution may serve
/// HTTPS traffic with, and `None` when it is: a distribution's certificate has
/// to be one created in the Region every distribution lives in, which the
/// modelled `CreateCertificate` documentation states — "Only certificates
/// created in the us-east-1 Amazon Web Services Region can be attached to
/// Lightsail distributions".
///
/// The ONE owner of that rule, asked by every operation that records a
/// certificate on a distribution, so a certificate requested through another
/// Region's endpoint is refused there rather than attached to a distribution
/// that could not serve it.
pub fn certificate_outside_distribution_region(certificate: &StoredCertificate) -> Option<String> {
    let region = certificate.location.region_name.clone();
    (region != DISTRIBUTION_REGION_NAME).then(|| {
        format!(
            "The certificate {} was created in {region}: only certificates created in the \
             {DISTRIBUTION_REGION_NAME} Amazon Web Services Region can be attached to Lightsail \
             distributions.",
            certificate.name
        )
    })
}

/// The serial number of the certificate minted as `id`, as
/// `Certificate$serialNumber` reports it.
///
/// An X.509 serial number is printed as colon-separated hex byte pairs, and this
/// one is built from the certificate's own minted id — so it identifies that one
/// certificate and is the same on every later read. An odd trailing digit is
/// dropped, so every group is a whole byte; a minted uuid carries 32 hex digits,
/// which the assertion below pins.
pub fn certificate_serial_number(id: &str) -> String {
    let mut digits: Vec<char> = id.chars().filter(char::is_ascii_hexdigit).collect();
    debug_assert!(
        digits.len() >= 2,
        "a certificate id carries at least one hex byte, got {id:?}"
    );
    digits.truncate(digits.len() - digits.len() % 2);
    digits
        .chunks(2)
        .map(|pair| pair.iter().collect::<String>())
        .collect::<Vec<String>>()
        .join(":")
}

/// Why the certificate a request named is not one the account may secure
/// traffic with.
///
/// The rule is the same whichever operation records the reference — the create
/// that names a certificate on a new distribution, the attach that sets one
/// later, the container service that keys its public domain names by one, or the
/// attach that puts one of a load balancer's certificates in front of its HTTPS
/// traffic — so it is owned here, and each handler only renders the refusal in
/// its own error channel. See
/// [`ComAmazonawsLightsailLightsail20161128State::issued_certificate`] for the
/// certificates of the account and [`StoredLoadBalancer::attach_certificate`]
/// for the ones a load balancer holds.
#[derive(Debug, Clone)]
pub enum CertificateNotUsable {
    /// This account holds no certificate of that name: Lightsail's
    /// `DoesNotExist` envelope, built through
    /// [`crate::scaffolded::Scaffolded::resource_does_not_exist`] with
    /// [`RESOURCE_TYPE_CERTIFICATE`].
    DoesNotExist,
    /// The certificate exists but the certificate authority has not issued it,
    /// so it secures nothing. The variant carries the status the record is in —
    /// a `CertificateStatus`, or the `LoadBalancerTlsCertificateStatus` of a
    /// certificate a load balancer holds — which is what the refusing
    /// operation's message names: see
    /// [`certificate_not_issued_for_distribution`],
    /// [`certificate_not_issued_for_load_balancer`] and
    /// [`certificate_not_issued_for_public_domain_names`].
    NotIssued { status: &'static str },
}

/// Lightsail's message for a request that would make a certificate the
/// certificate authority has not issued the one a distribution serves HTTPS
/// traffic with: "Only certificates with a status of ISSUED can be attached to a
/// distribution" (the modelled
/// `AttachCertificateToDistribution$certificateName` documentation).
pub fn certificate_not_issued_for_distribution(name: &str, status: &str) -> String {
    format!(
        "The certificate {name} is {status}: only certificates with a status of \
         {CERTIFICATE_STATUS_ISSUED} can be attached to a distribution."
    )
}

/// Lightsail's message for a request that would make a certificate the
/// certificate authority has not issued the one a load balancer terminates
/// HTTPS with: "Once you create and validate your certificate, you can attach
/// it to your load balancer" (the modelled
/// `AttachLoadBalancerTlsCertificate` documentation).
pub fn certificate_not_issued_for_load_balancer(name: &str, status: &str) -> String {
    format!(
        "The certificate {name} is {status}: once you create and validate your certificate, \
         you can attach it to your load balancer."
    )
}

/// Lightsail's message for a request that would key a container service's public
/// domain names by a certificate the certificate authority has not issued: "You
/// must create and validate an SSL/TLS certificate before you can use public
/// domain names with your container service" (the modelled
/// `CreateContainerServiceRequest$publicDomainNames` documentation).
pub fn certificate_not_issued_for_public_domain_names(name: &str, status: &str) -> String {
    format!(
        "The certificate {name} is {status}: you must create and validate an SSL/TLS \
         certificate before you can use public domain names with your container service."
    )
}

/// Lightsail's message for a request addressing a load balancer's SSL/TLS
/// certificate by a name that load balancer holds no certificate under.
///
/// What the service reports is the ASSOCIATION between the two names the request
/// carried, not the existence of the certificate: a certificate of this family is
/// addressed per load balancer — the same certificate name can be held by another
/// load balancer, in this Region or in any other — so what failed is the pairing
/// and not the name on its own. The fixed text is the service's and both variable
/// parts come from the request.
pub fn certificate_not_associated_with_load_balancer(
    certificate_name: &str,
    load_balancer_name: &str,
) -> String {
    format!(
        "Certificate {certificate_name} is not associated with the load balancer \
         {load_balancer_name}"
    )
}

/// One stored SSL/TLS certificate: the request the caller made, the members the
/// service assigned, and the validation state it is in.
#[derive(Debug, Clone)]
pub struct StoredCertificate {
    /// The certificate name the request named, kept verbatim — it is this
    /// record's store key and the name every certificate operation addresses it
    /// by.
    pub name: String,
    pub arn: String,
    pub support_code: String,
    pub created_at_ms: i64,
    /// Where the certificate lives: the Region the request that asked for it was
    /// made in ([`certificate_arn`]), which every Region's endpoint serves (only
    /// ATTACHING a certificate to a distribution is restricted to one Region —
    /// see [`certificate_outside_distribution_region`]).
    ///
    /// The record itself is held under its NAME alone, as every certificate
    /// operation addresses it, so one name names one certificate of the account
    /// whichever Region a later call is made in; the unfiltered `GetCertificates`
    /// listing reports the Region's own.
    ///
    /// Kept on the record rather than re-derived: the modelled `Certificate`
    /// carries no location member, but every operation that LOGS about this
    /// certificate has to locate its entry where the resource is, and this is
    /// where that location comes from, as is the Region its ARN carries.
    pub location: StoredLocation,
    pub tags: Vec<Tag>,
    /// The domain the certificate is for, kept as the request asked.
    pub domain_name: String,
    /// The alternate domains and subdomains the certificate also covers, as
    /// [`alternative_domain_names`] reduced them — every writer of this field
    /// goes through that one owner (see
    /// [`certificate_subject_alternative_names`]), so a repeat and the primary
    /// domain are never among them — in the order the request first named
    /// them.
    pub subject_alternative_names: Vec<String>,
    pub serial_number: String,
    /// The current `CertificateStatus`.
    pub status: &'static str,
    /// The instant the clock settles the validation of this certificate at,
    /// while that validation is still outstanding.
    ///
    /// What it settles INTO is not decided when the certificate is requested:
    /// Lightsail has to establish the ownership of every domain the certificate
    /// covers first, which [`Self::settle_validation`] asks of the DNS zones
    /// this account holds at the instant the validation falls due.
    pub validation_due_at_ms: Option<i64>,
    /// Why the validation of this certificate did not succeed, once it has
    /// failed, and `None` while it has not — a certificate still being
    /// validated, and one the authority issued, both have no failure to report.
    pub validation_failure: Option<CertificateValidationFailure>,
    /// The instant the certificate authority issues this certificate — the same
    /// instant the clock settles its validation — which is what `issuedAt`,
    /// `notBefore` and `notAfter` are reported from once it is issued.
    pub issued_at_ms: i64,
}

impl StoredCertificate {
    /// Whether the certificate authority has issued this certificate.
    pub fn is_issued(&self) -> bool {
        self.status == CERTIFICATE_STATUS_ISSUED
    }

    /// The first domain this certificate covers whose validation records
    /// Lightsail cannot add to the DNS of the domain itself, given the names of
    /// the DNS zones this account holds (lower-cased, as
    /// [`certificate_validation_zone_name`] answers them).
    ///
    /// Validating a certificate means adding a set of CNAME records to the DNS
    /// of each domain it covers, and "Lightsail can automatically add the CNAME
    /// records to the DNS of the domain if the DNS zone for the domain exists
    /// within your Lightsail account" (the modelled `DnsRecordCreationState`
    /// documentation) — so a covered domain whose zone this account does not
    /// hold is one whose ownership Lightsail cannot establish on its own, and
    /// the walk stops at the first of them.
    pub fn domain_without_managed_zone(&self, zone_names: &BTreeSet<String>) -> Option<String> {
        self.domain_names().into_iter().find(|domain_name| {
            certificate_validation_zone_name(domain_name)
                .is_none_or(|zone_name| !zone_names.contains(&zone_name))
        })
    }

    /// Settle the validation the clock owed this certificate, against the DNS
    /// zones this account holds.
    ///
    /// Every domain the certificate covers validated means the certificate
    /// authority issues it; a domain whose ownership Lightsail could not
    /// establish ([`Self::domain_without_managed_zone`]) means the request
    /// itself failed — a TERMINAL outcome, reported as
    /// [`CERTIFICATE_STATUS_FAILED`] with the reason that says Lightsail needs
    /// more to go on ([`CERTIFICATE_ADDITIONAL_VERIFICATION_REQUIRED`]) — so
    /// nothing is owed afterwards either way.
    pub fn settle_validation(&mut self, zone_names: &BTreeSet<String>) {
        match self.domain_without_managed_zone(zone_names) {
            None => {
                self.status = CERTIFICATE_STATUS_ISSUED;
                self.validation_failure = None;
            }
            Some(domain_name) => {
                self.status = CERTIFICATE_STATUS_FAILED;
                self.validation_failure = Some(CertificateValidationFailure {
                    reason: CERTIFICATE_ADDITIONAL_VERIFICATION_REQUIRED,
                    domain_name,
                });
            }
        }
        self.validation_due_at_ms = None;
    }

    /// The `EligibleToRenew` this certificate reports: whether Lightsail's
    /// managed renewal of it has come due.
    ///
    /// Nothing renews a certificate the authority has not issued, and an issued
    /// one becomes eligible once it is within
    /// [`CERTIFICATE_RENEWAL_WINDOW_MILLIS`] of the end of the validity window
    /// it was issued for \u2014 so the answer is read off this record and the clock
    /// rather than stored, and no read of it changes anything.
    pub fn eligible_to_renew(&self) -> &'static str {
        let renewal_due_at_ms = self
            .issued_at_ms
            .saturating_add(CERTIFICATE_VALIDITY_MILLIS)
            .saturating_sub(CERTIFICATE_RENEWAL_WINDOW_MILLIS);
        if self.is_issued() && now_ms() >= renewal_due_at_ms {
            CERTIFICATE_ELIGIBLE_TO_RENEW
        } else {
            CERTIFICATE_INELIGIBLE_TO_RENEW
        }
    }

    /// Every domain this certificate covers: the domain it is for, then each
    /// alternate domain it also covers.
    ///
    /// The alternate domains went through [`alternative_domain_names`] before
    /// they were stored, so none of them repeats and none of them is the
    /// primary domain — this list is the set of domains the certificate secures
    /// traffic for, with its primary domain first.
    ///
    /// This is what a distribution the certificate is attached to reports as its
    /// `alternativeDomainNames`: "After the certificate is attached, your
    /// distribution accepts HTTPS traffic for all of the domains that are
    /// associated with the certificate."
    pub fn domain_names(&self) -> Vec<String> {
        let mut names = vec![self.domain_name.clone()];
        names.extend(self.subject_alternative_names.iter().cloned());
        names
    }

    /// This certificate as the attachment a distribution serves HTTPS traffic
    /// through: the name the distribution reports as its `certificateName`,
    /// together with every domain this certificate covers.
    ///
    /// Read off ONE certificate at once, so the two halves of the attachment
    /// cannot come from different places, and applied by
    /// [`StoredDistribution::attach_certificate`].
    pub fn distribution_attachment(&self) -> DistributionCertificateAttachment {
        DistributionCertificateAttachment {
            certificate_name: self.name.clone(),
            alternative_domain_names: self.domain_names(),
        }
    }

    /// This record as the modelled `CertificateSummary`.
    ///
    /// `in_use_resource_count` is how many resources the certificate is attached
    /// to, which only the whole store knows — see
    /// [`ComAmazonawsLightsailLightsail20161128State::certificate_in_use_resource_count`].
    ///
    /// The summary of a certificate carries the certificate's full detail: that
    /// is what the recorded service answers for every certificate it reports,
    /// whether or not the request that asked for it set `GetCertificates`'s
    /// `includeCertificateDetails`.
    pub fn view(&self, in_use_resource_count: i32) -> CertificateSummary {
        CertificateSummary {
            certificate_arn: Some(self.arn.clone()),
            certificate_name: Some(self.name.clone()),
            domain_name: Some(self.domain_name.clone()),
            certificate_detail: Some(self.detail(in_use_resource_count)),
            tags: Some(self.tags.clone()),
        }
    }

    /// This record as the modelled `Certificate`, the full detail of the
    /// certificate.
    pub fn detail(&self, in_use_resource_count: i32) -> Certificate {
        let issued = self.is_issued();
        // Where the validation of this certificate stopped, among the domains it
        // covers: the record of that domain is the one that carries the failure,
        // and the ones after it were never reached.
        let covered = self.domain_names();
        let failed_index = self.validation_failure.as_ref().and_then(|failure| {
            covered
                .iter()
                .position(|domain_name| *domain_name == failure.domain_name)
        });
        Certificate {
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            domain_name: Some(self.domain_name.clone()),
            status: Some(self.status.to_string()),
            serial_number: Some(self.serial_number.clone()),
            // Every domain the certificate covers, its primary domain first: the
            // recorded detail of a certificate reports the whole covered set
            // here, not only what the request listed beside the primary domain,
            // so a reader of this member alone learns every name the certificate
            // secures traffic for.
            subject_alternative_names: Some(covered.clone()),
            // Why the validation of this certificate failed, while it has: the
            // member is "the validation failure reason, if any, of the
            // certificate", so it is reported only by a certificate that HAS a
            // failure to report — a value the modelled `RequestFailureReason`
            // names — and left out of one still being validated or already
            // issued, which have none.
            request_failure_reason: self
                .validation_failure
                .as_ref()
                .map(|failure| failure.reason.to_string()),
            // One record per domain the certificate covers, each reporting where
            // the validation of that domain stands. This emulator publishes no
            // validation CNAME in a zone, so a record carries the domain it is
            // about and that status rather than a `resourceRecord` nobody could
            // create.
            domain_validation_records: Some(
                covered
                    .into_iter()
                    .enumerate()
                    .map(|(index, domain_name)| DomainValidationRecord {
                        domain_name: Some(domain_name),
                        validation_status: Some(
                            domain_validation_status(index, issued, failed_index).to_string(),
                        ),
                        dns_record_creation_state: Some(dns_record_creation_state()),
                        ..Default::default()
                    })
                    .collect(),
            ),
            in_use_resource_count,
            key_algorithm: Some(CERTIFICATE_KEY_ALGORITHM.to_string()),
            created_at: Some(timestamp(self.created_at_ms)),
            // The authority the request went to is known as soon as the
            // certificate is requested — Lightsail asks Amazon's own, whichever
            // status the request is in — so it is reported from the start,
            // unlike the issuance members below.
            issuer_ca: Some(CERTIFICATE_ISSUER_CA.to_string()),
            // Whether the managed renewal of this certificate has come due:
            // there is nothing to renew before the certificate authority issues
            // one, and an issued certificate becomes eligible only inside its
            // renewal window ([`CERTIFICATE_RENEWAL_WINDOW_MILLIS`]).
            eligible_to_renew: Some(self.eligible_to_renew().to_string()),
            // Nothing was issued while the certificate was still being
            // validated, so none of the issuance members is reported until it
            // is: a certificate has no validity window and no issue date before
            // the certificate authority gives it one.
            issued_at: issued.then(|| timestamp(self.issued_at_ms)),
            not_before: issued.then(|| timestamp(self.issued_at_ms)),
            not_after: issued
                .then(|| timestamp(self.issued_at_ms.saturating_add(CERTIFICATE_VALIDITY_MILLIS))),
            tags: Some(self.tags.clone()),
            support_code: Some(self.support_code.clone()),
            ..Default::default()
        }
    }
}
