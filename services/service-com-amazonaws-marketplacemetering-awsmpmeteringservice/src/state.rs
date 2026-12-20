// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-marketplacemetering-awsmpmeteringservice service.
//!
//! One store backs the whole metering loop, so every operation observes what the
//! others wrote:
//!
//! * `registration_tokens` is what `ResolveCustomer` resolves — a token is minted by the
//!   PURCHASE, not by this API (`AgreementEntitlement$registrationToken`), so it is
//!   published into this store by the service that grants it ([`publish_license_grants`])
//!   and NEVER created by a lookup: a token that is not there is invalid. Resolving one
//!   REDEEMS it ([`TokenEntry::redeemed_at`]), which is the single use the registration
//!   token stands for.
//! * `products` is the seller's published catalog: the usage dimensions a product
//!   accepts, the customers entitled to it, and its public-key versions. It is what
//!   `InvalidProductCodeException`, `InvalidUsageDimensionException`,
//!   `CustomerNotEntitledException` / `CustomerNotSubscribed` and
//!   `InvalidPublicKeyVersionException` are decided from, and it is published through
//!   the same seam.
//! * `licenses` is the granted-license table a license-named metering record resolves
//!   its product and agreement through — granted by the purchase like a token, so it is
//!   published and never created by a lookup, and it is what `InvalidLicenseException` is
//!   decided from.
//! * `registrations` makes `RegisterUsage` stable: the signature is minted once per
//!   (product, public-key version, nonce) and read back on every later call.
//! * `metering_records` is the ledger `MeterUsage` and `BatchMeterUsage` both append
//!   to, with `dedup_index` and `idempotency` as the two indexes over it that decide
//!   a replay from a conflict.
//!
//! Every quantity in the ledger and its indexes is a [`Quantity`] — the value, not the
//! member or the text it arrived in — so the child `quantity` module is the one place
//! a request's quantity pair becomes something this store can compare.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ops::types::{Metadata, UsageAllocation};

/// One quantity, in either of the two members that spell it, and the allocations that
/// split it — the one place a quantity pair becomes a value.
mod quantity;

/// The granted licenses a license-named metering record resolves its product through.
mod licenses;

/// The pair of members a usage record identifies its buyer by — the one place a record's
/// two customer forms become one identity.
mod customer_identity;

/// Whether the tags one usage allocation carries name its share once each.
mod allocation_tags;

/// The window a reported usage instant must fall in, for either metering operation.
mod usage_window;

/// The grants the metering loop resolves against — the published product, the granted
/// licence and the registration token — as the service that GRANTS them publishes them.
mod published_grants;

/// Whether a published product entitles the buyer a call names, and what a buyer it does
/// not entitle is told.
mod entitlement;

/// Which published product a `ProductCode` names, and what a code nobody published here is
/// refused with.
mod catalog;

/// Whether the dimension a metering call reports is one the product was published with, and
/// what a call reporting any other dimension is told.
mod usage_dimension;

pub use allocation_tags::*;
pub use catalog::*;
pub use customer_identity::*;
pub use entitlement::*;
pub use licenses::*;
pub use published_grants::*;
pub use quantity::*;
pub use usage_dimension::*;
pub use usage_window::*;

/// The number of seconds in the bucket the once-per-hour rule de-duplicates within.
///
/// Cited: `MeterUsage` — "The Timestamp request parameter is rounded down to the
/// hour and used to enforce this once-per-hour rule for idempotency."
///
/// That sentence is `MeterUsage`'s alone, and within that operation it states the rule
/// for a request carrying no `ClientToken`: such a request may report usage once per
/// (dimension, hour), so the hour its instant falls in is what the ledger is searched
/// over for it ([`ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::dedup_entry_in_hour`]).
/// A `MeterUsage` request that carries a token is validated by that token instead (see
/// that operation's module docs), and nothing in this bucket reaches that regime: "The
/// Timestamp request parameter is not rounded down to the hour and is not used for
/// duplicate validation" is the model's statement about exactly that request, so the
/// instant a token's request reported is compared as the value the caller passed (see
/// [`meter_usage_fingerprint`]).
///
/// `BatchMeterUsage` states no rounding of its own, and nothing in this bucket belongs
/// to it: a usage record is "a quantity of usage for a given product, customer, dimension
/// and time" (`UsageRecord`), so its records are de-duplicated on the instant they report
/// (see [`DedupKey`]).
pub const USAGE_BUCKET_SECS: i64 = 3600;

/// `UsageRecordResultStatus` values, as `USAGE_RECORD_RESULT_STATUS_VALUES` in the
/// model lists them. Named here so the two metering handlers spell them once.
pub const STATUS_SUCCESS: &str = "Success";
/// The record's customer cannot use the product (see `UsageRecordResult$Status`).
pub const STATUS_CUSTOMER_NOT_SUBSCRIBED: &str = "CustomerNotSubscribed";
/// A previously metered record had the same customer, dimension and time but a
/// different quantity (see `UsageRecordResult$Status`).
pub const STATUS_DUPLICATE_RECORD: &str = "DuplicateRecord";

/// A registration token a buyer's browser handed to the seller's website, with the
/// registration it was minted for.
///
/// Published by the service that granted the registration ([`publish_license_grants`]);
/// `ResolveCustomer` resolves it once and records that single use in
/// [`Self::redeemed_at`].
#[derive(Debug, Clone, Default)]
pub struct TokenEntry {
    /// The legacy `CustomerIdentifier`. EMPTY for a new-style SaaS integration, for
    /// which `ResolveCustomer` leaves the member out of the response and the seller
    /// identifies the customer by `CustomerAWSAccountId` + `LicenseArn`
    /// (`ResolveCustomerResult$CustomerIdentifier`).
    pub customer_identifier: String,
    /// The buyer's AWS account id — digits only, as `CustomerAWSAccountId`'s
    /// `^[0-9]+$` pattern requires. EMPTY for a registration minted without one (a
    /// legacy integration that names its buyer by `CustomerIdentifier` alone), for
    /// which `ResolveCustomer` leaves the member out of the response.
    pub customer_aws_account_id: String,
    /// The product the registration was minted for. EMPTY for a registration that
    /// carries none, for which the member is left out of the response.
    pub product_code: String,
    pub license_arn: Option<String>,
    pub metadata: Option<Metadata>,
    /// When the token stops resolving. `None` is a token that does not expire.
    pub expires_at: Option<SystemTime>,
    /// When this token was redeemed, `None` for one still awaiting its single use.
    ///
    /// A registration token is redeemed by the call that resolves it, so this is written
    /// by `ResolveCustomer` and read by every later submission of the same token: once it
    /// is set the token no longer resolves, whatever [`Self::expires_at`] says.
    pub redeemed_at: Option<SystemTime>,
}

/// One version of a product's metering public key.
#[derive(Debug, Clone)]
pub struct PublicKeyEntry {
    /// When this key version was (or will be) rotated out. `RegisterUsage` reports it
    /// only once it has passed, because `RegisterUsageResult$PublicKeyRotationTimestamp`
    /// is "(Optional) Only included when public key version has expired".
    pub rotation_timestamp: SystemTime,
}

/// A product as its seller published it.
#[derive(Debug, Clone, Default)]
pub struct Product {
    /// The usage dimensions the product was published with; anything else is an
    /// `InvalidUsageDimensionException`.
    pub dimensions: BTreeSet<String>,
    /// The customers entitled to the product, held by `CustomerIdentifier` and/or
    /// `CustomerAWSAccountId` — both forms identify a customer on the wire, so a record
    /// is entitled when ANY form it names its buyer by is in here (see
    /// [`Product::entitles`], which is what every entitlement decision of this service
    /// reads this set through).
    pub entitled_customers: BTreeSet<String>,
    pub public_key_versions: BTreeMap<i32, PublicKeyEntry>,
}

/// The key a `RegisterUsage` registration is stored under: the product, the public
/// key version it registered with, and the caller's nonce (empty when it sent none).
pub type RegistrationKey = (String, i32, String);

/// A stored `RegisterUsage` registration. The signature is minted once and read back
/// on every later call with the same key, so it is stable per registration.
#[derive(Debug, Clone)]
pub struct Registration {
    pub signature: String,
    pub public_key_rotation_timestamp: SystemTime,
    pub registered_at: SystemTime,
}

/// One metering record in the ledger.
#[derive(Debug, Clone)]
pub struct MeteringRecord {
    pub metering_record_id: String,
    pub product_code: String,
    /// The `LicenseArn` the usage was metered under, `None` for a record that named
    /// its product rather than an agreement.
    pub license_arn: Option<String>,
    /// The legacy `CustomerIdentifier` form of the buyer the usage is billed to, as the
    /// call named it — EMPTY for a call that named its buyer by account id alone.
    pub customer_identifier: String,
    /// The `CustomerAWSAccountId` form of the same buyer, `None` for a call that named
    /// its buyer by legacy identifier alone.
    ///
    /// The two members are one buyer in two forms ([`CustomerIdentity`]), so the record is
    /// indexed for de-duplication under every form it carries (see [`Self::customer`] and
    /// [`ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::record_usage`]).
    pub customer_aws_account_id: Option<String>,
    pub dimension: String,
    /// The quantity metered, by value: a record reported in the whole-number member
    /// and one reported in the decimal member are the same record when they report
    /// the same quantity.
    pub quantity: Quantity,
    /// The usage instant the caller reported, in epoch seconds.
    pub timestamp_secs: i64,
    pub usage_allocations: Vec<UsageAllocation>,
    pub created_at: SystemTime,
}

impl MeteringRecord {
    /// The buyer this record meters for, as the PAIR of members that name it.
    #[must_use]
    pub fn customer(&self) -> CustomerIdentity<'_> {
        CustomerIdentity::new(
            Some(self.customer_identifier.as_str()),
            self.customer_aws_account_id.as_deref(),
        )
    }

    /// What a de-duplication hit on this record replays: its id and the quantity it was
    /// recorded with (a later report of the key with another quantity is a duplicate).
    #[must_use]
    pub fn as_dedup_entry(&self) -> DedupEntry {
        DedupEntry {
            metering_record_id: self.metering_record_id.clone(),
            quantity: self.quantity,
        }
    }

    /// Whether this record occupies `key` — the comparison [`Self::dedup_keys`] expresses,
    /// taken over the record's own members instead, so looking a key up in the ledger
    /// builds no key of its own.
    #[must_use]
    pub fn occupies(&self, key: &DedupKey) -> bool {
        let (product_code, license_arn, customer, dimension, timestamp_secs) = key;
        *timestamp_secs == self.timestamp_secs
            && self.dimension == *dimension
            && self.product_code == *product_code
            && self.license_arn.as_deref().unwrap_or_default() == *license_arn
            && self.customer().names(customer)
    }

    /// Every [`DedupKey`] this record occupies: one per form its buyer is named by, so the
    /// instant it metered is taken whichever form a later call spells that buyer in.
    ///
    /// No `#[must_use]`: an `impl Iterator` return already carries one, and this crate's
    /// clippy refuses the second (`clippy::double_must_use`).
    pub fn dedup_keys(&self) -> impl Iterator<Item = DedupKey> + '_ {
        self.customer().forms().map(move |form| {
            dedup_key(
                &self.product_code,
                self.license_arn.as_deref().unwrap_or_default(),
                form,
                &self.dimension,
                self.timestamp_secs,
            )
        })
    }
}

/// The de-duplication key: product, the license the usage was metered under (empty for
/// a record that named none), ONE form the buyer is named by, dimension and the INSTANT
/// the record reported, in epoch seconds.
///
/// The instant is the key's last component and is held as reported, not rounded: a usage
/// record is "a quantity of usage for a given product, customer, dimension and time"
/// (`UsageRecord`), so two reports a second apart are two records. An operation that
/// de-duplicates over a COARSER span searches the key range that span covers instead —
/// which is what `MeterUsage`'s once-per-hour rule is
/// ([`ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::dedup_entry_in_hour`]),
/// and the reason the instant sorts last.
///
/// The customer component is a form, not a chosen preferred spelling: a record is indexed
/// under every form its buyer is named by and a lookup is taken over the whole pair, so
/// one buyer's instant is one key however the call spelled that buyer.
///
/// The license is part of the key because Concurrent Agreements let one buyer hold
/// several licenses for one product (`BatchMeterUsage` — "enabling buyers to make
/// multiple purchases per Amazon Web Services account"), so usage reported under two
/// agreements is two records rather than one repeated record.
pub type DedupKey = (String, String, String, String, i64);

/// What a de-duplication hit replays: the record already stored for the key, and the
/// quantity it was stored with (a different quantity is a duplicate request).
#[derive(Debug, Clone)]
pub struct DedupEntry {
    pub metering_record_id: String,
    pub quantity: Quantity,
}

/// What a `ClientToken` replay is checked against.
#[derive(Debug, Clone)]
pub struct IdempotencyEntry {
    /// A hash over every other member of the request the token was first seen on.
    pub request_fingerprint: u64,
    pub metering_record_id: String,
}

/// The most metering records this emulator keeps in the ledger.
///
/// CHOSEN, not cited: the real service's retention is not stated in the model. Every
/// record is caller-driven growth, so the ledger keeps the most recent this many and
/// drops the oldest with its de-duplication entry. Eviction is observable only as a
/// re-mint: reporting an evicted instant again stores a new record under a new
/// `MeteringRecordId` instead of replaying the old one — and an instant that old is
/// outside the backdating window anyway.
pub const MAX_METERING_RECORDS: usize = 10_000;

/// The most `ClientToken` -> record entries this emulator remembers.
///
/// CHOSEN, not cited. Tokens are caller-supplied (`ClientToken`, len 1..64), so this
/// map is caller-driven growth holding no resource of its own; past this many live
/// entries the oldest is evicted. An evicted token is indistinguishable from one whose
/// idempotency window has passed: the next call carrying it reports usage of its own,
/// because a request carrying a token is validated by that token alone — "The Timestamp
/// request parameter is not rounded down to the hour and is not used for duplicate
/// validation" — so the hour it reports is no de-duplication key to fall back on. What the
/// hour index still answers, in the other regime, is the record FIRST recorded for that
/// hour: a later record never repoints it (see [`record_usage`]).
///
/// [`record_usage`]: ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::record_usage
pub const MAX_IDEMPOTENCY_TOKENS: usize = 1024;

/// The most `RegisterUsage` registrations this emulator remembers.
///
/// CHOSEN, not cited. The key carries the caller-supplied `Nonce`, so a fresh nonce
/// per call is caller-driven growth; past this many the oldest registration is
/// evicted. Eviction is observable only as a re-mint: the next call for an evicted
/// registration checks entitlement again and mints a new signature, exactly as the
/// first call for that nonce did.
pub const MAX_REGISTRATIONS: usize = 1024;

/// A bounded, insertion-ordered map: recording the (`CAP` + 1)-th key forgets the
/// oldest key rather than growing the map.
///
/// One type for every caller-keyed store in this service, so the eviction rule lives
/// in exactly one place — see [`IdempotencyLedger`] and [`Registrations`] for the two
/// it is used as, each carrying its own cap.
#[derive(Debug)]
pub struct BoundedMap<K: Ord + Clone, V, const CAP: usize> {
    by_key: BTreeMap<K, V>,
    oldest_first: VecDeque<K>,
}

/// Hand-written rather than derived: an empty map needs nothing of `K` and `V`, while
/// `#[derive(Default)]` would demand `K: Default, V: Default`.
impl<K: Ord + Clone, V, const CAP: usize> Default for BoundedMap<K, V, CAP> {
    fn default() -> Self {
        Self {
            by_key: BTreeMap::new(),
            oldest_first: VecDeque::new(),
        }
    }
}

impl<K: Ord + Clone, V, const CAP: usize> BoundedMap<K, V, CAP> {
    /// What a previous call recorded under `key`, if it is still remembered.
    pub fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: ::std::borrow::Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.by_key.get(key)
    }

    /// Remember `value` under `key`, evicting the oldest entries to stay within `CAP`.
    pub fn record(&mut self, key: K, value: V) {
        if self.by_key.insert(key.clone(), value).is_none() {
            self.oldest_first.push_back(key);
        }
        while self.oldest_first.len() > CAP {
            if let Some(evicted) = self.oldest_first.pop_front() {
                self.by_key.remove(&evicted);
            }
        }
    }

    /// How many entries are remembered right now.
    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    /// Whether nothing is remembered.
    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }
}

/// The bounded `ClientToken` -> metering-record store, capped at
/// [`MAX_IDEMPOTENCY_TOKENS`].
pub type IdempotencyLedger = BoundedMap<String, IdempotencyEntry, MAX_IDEMPOTENCY_TOKENS>;

/// The bounded `RegisterUsage` registration store, capped at [`MAX_REGISTRATIONS`].
pub type Registrations = BoundedMap<RegistrationKey, Registration, MAX_REGISTRATIONS>;

/// Per-service state for com-amazonaws-marketplacemetering-awsmpmeteringservice. A handler reaches it through [`service_state`].
///
/// Every store a caller can grow is bounded. The three published maps
/// (`registration_tokens`, `products`, `licenses`) are GROWN only by the publication
/// seam, which no request reaches and which bounds them at [`MAX_PUBLISHED_GRANTS`]; the
/// ledger is capped at [`MAX_METERING_RECORDS`] with its index held to one entry per form
/// each stored record names its buyer by (at most two); and the two caller-keyed stores
/// are capped and evicted on their own terms (see [`IdempotencyLedger`] and
/// [`Registrations`]).
#[derive(Debug, Default)]
pub struct ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState {
    /// Registration tokens, keyed by the token itself. Published by the service that
    /// grants the registration; resolving one redeems the entry in place and a lookup
    /// never creates one, so no request grows this map.
    pub registration_tokens: BTreeMap<String, TokenEntry>,
    /// The published products, keyed by `ProductCode`. Published through the same seam;
    /// no request grows it. Read through
    /// [`ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::published_product`],
    /// which is what every operation that resolves a product code looks a code up with.
    pub products: BTreeMap<String, Product>,
    /// The granted licenses, keyed by `LicenseArn`. Published through the same seam; a
    /// metering call only ever reads them, so no request grows this map.
    pub licenses: BTreeMap<String, License>,
    /// `RegisterUsage` registrations. At most [`MAX_REGISTRATIONS`] entries.
    pub registrations: Registrations,
    /// The metering ledger, oldest first. At most [`MAX_METERING_RECORDS`] entries:
    /// a `VecDeque` so the oldest record is dropped without moving the rest.
    pub metering_records: VecDeque<MeteringRecord>,
    /// Index over [`Self::metering_records`] by [`DedupKey`] — one entry per form each
    /// stored record names its buyer by ([`MeteringRecord::dedup_keys`]), written and
    /// evicted by [`Self::record_usage`], so it is bounded by the ledger's own cap times
    /// the two forms a record can carry.
    ///
    /// Each entry names the OLDEST record the ledger holds under its key — the record
    /// already recorded for that hour — so what the once-per-hour rule replays cannot be
    /// changed by a later report of the same hour.
    pub dedup_index: BTreeMap<DedupKey, DedupEntry>,
    /// Index over [`Self::metering_records`] by `ClientToken`. At most
    /// [`MAX_IDEMPOTENCY_TOKENS`] entries.
    pub idempotency: IdempotencyLedger,
    /// Monotonic counter behind every minted `MeteringRecordId`.
    pub next_metering_record_seq: u64,
}

impl ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState {
    /// Mint a fresh, unique `MeteringRecordId`.
    ///
    /// `MeteringRecordId` is an unconstrained `String` in the model, so the shape
    /// chosen here is the 8-4-4-4-12 hex form AWS record ids take; the value is a
    /// counter, so two records are never handed the same id.
    pub fn mint_metering_record_id(&mut self) -> String {
        self.next_metering_record_seq = self.next_metering_record_seq.wrapping_add(1);
        let hex = format!("{:032x}", self.next_metering_record_seq);
        format!(
            "{}-{}-{}-{}-{}",
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..]
        )
    }

    /// Append `record` to the ledger and index it for de-duplication.
    ///
    /// The one place a metering record is written, so `MeterUsage` and
    /// `BatchMeterUsage` cannot drift on what "already metered" means — and the one
    /// place the ledger is bounded: past [`MAX_METERING_RECORDS`] the oldest record is
    /// dropped, and a de-duplication entry that named it moves on to the oldest record the
    /// ledger still holds for its key or is dropped with it, so the index never outlives
    /// the record it points at.
    ///
    /// A key's index entry names the record ALREADY recorded under it and is never
    /// repointed by a later record of the same key: `MeterUsage` — "You can't modify
    /// values after they're recorded" — so the id and quantity the once-per-hour rule
    /// answers with stay the ones that hour was first metered with. A second record for
    /// one key is what the `ClientToken` regime appends, the hour being no de-duplication
    /// key there; it joins the ledger without touching the index.
    pub fn record_usage(&mut self, record: MeteringRecord) {
        let entry = record.as_dedup_entry();
        // Under EVERY form the record names its buyer by, so a later call naming the same
        // buyer by its other form finds this usage already metered.
        for key in record.dedup_keys() {
            self.dedup_index.entry(key).or_insert_with(|| entry.clone());
        }
        self.metering_records.push_back(record);
        while self.metering_records.len() > MAX_METERING_RECORDS {
            let Some(evicted) = self.metering_records.pop_front() else {
                break;
            };
            for key in evicted.dedup_keys() {
                if self
                    .dedup_index
                    .get(&key)
                    .is_some_and(|entry| entry.metering_record_id == evicted.metering_record_id)
                {
                    // The record the entry named is gone, so the entry moves on to the
                    // oldest record the ledger still holds under that key — and is dropped
                    // only where the key holds none, so the index neither outlives its
                    // record nor forgets an hour the ledger still has a record for.
                    match self.oldest_dedup_entry(&key) {
                        Some(remaining) => {
                            self.dedup_index.insert(key, remaining);
                        }
                        None => {
                            self.dedup_index.remove(&key);
                        }
                    }
                }
            }
        }
    }

    /// What the OLDEST record still in the ledger under `key` replays, if the key holds
    /// one at all. The ledger is oldest-first, so the first match is that record.
    ///
    /// Reached only where an eviction dropped the record an entry named, which a key holds
    /// more than one record under only in `MeterUsage`'s `ClientToken` regime; the walk
    /// compares the key against each record's members ([`MeteringRecord::occupies`]) rather
    /// than building one per record.
    fn oldest_dedup_entry(&self, key: &DedupKey) -> Option<DedupEntry> {
        self.metering_records
            .iter()
            .find(|record| record.occupies(key))
            .map(MeteringRecord::as_dedup_entry)
    }

    /// The record already stored for this product/license/customer/dimension at the
    /// INSTANT `timestamp_secs` reports, if any — the one recorded first under that key
    /// ([`Self::record_usage`]). Pass an empty `license_arn` for usage that named no
    /// agreement.
    ///
    /// This is what a `BatchMeterUsage` record is judged against: a record identifies
    /// usage "for a given product, customer, dimension and time" (`UsageRecord`), so a
    /// previously metered record is this record's only when it reported the same instant.
    ///
    /// The buyer is passed as the whole pair of members the call named it by, never one
    /// chosen form: the stored record belongs to that buyer when ANY form the call carries
    /// is a form the record is indexed under, exactly as every other decision about whose
    /// usage this is reads the pair (see [`CustomerIdentity`]).
    pub fn dedup_entry_at_instant(
        &self,
        product_code: &str,
        license_arn: &str,
        customer: CustomerIdentity<'_>,
        dimension: &str,
        timestamp_secs: i64,
    ) -> Option<&DedupEntry> {
        customer.forms().find_map(|form| {
            self.dedup_index.get(&dedup_key(
                product_code,
                license_arn,
                form,
                dimension,
                timestamp_secs,
            ))
        })
    }

    /// The earliest record already stored for this product/license/customer/dimension
    /// anywhere in the HOUR `timestamp_secs` falls in, if any.
    ///
    /// This is what `MeterUsage`'s once-per-hour rule is judged against — "The Timestamp
    /// request parameter is rounded down to the hour and used to enforce this once-per-hour
    /// rule for idempotency" — and it is a search over the keys that hour covers rather
    /// than a rounded key, so the ledger keeps every record at the instant it was reported
    /// (see [`DedupKey`]). The earliest instant in the hour is the record that hour was
    /// metered with, which is the id a repeat of it replays.
    ///
    /// The buyer is read as the whole pair of members, exactly as
    /// [`Self::dedup_entry_at_instant`] reads it.
    pub fn dedup_entry_in_hour(
        &self,
        product_code: &str,
        license_arn: &str,
        customer: CustomerIdentity<'_>,
        dimension: &str,
        timestamp_secs: i64,
    ) -> Option<&DedupEntry> {
        let (first_secs, last_secs) = hour_bounds(timestamp_secs);
        customer.forms().find_map(|form| {
            let from = dedup_key(product_code, license_arn, form, dimension, first_secs);
            let through = dedup_key(product_code, license_arn, form, dimension, last_secs);
            self.dedup_index
                .range(from..=through)
                .next()
                .map(|(_, entry)| entry)
        })
    }
}

/// The [`DedupKey`] for usage reported at `timestamp_secs`: the instant is the key's
/// own last component, held exactly as the caller reported it.
pub fn dedup_key(
    product_code: &str,
    license_arn: &str,
    customer: &str,
    dimension: &str,
    timestamp_secs: i64,
) -> DedupKey {
    (
        product_code.to_string(),
        license_arn.to_string(),
        customer.to_string(),
        dimension.to_string(),
        timestamp_secs,
    )
}

/// The hour `timestamp_secs` falls in, as a bucket index. Floors towards negative
/// infinity so a pre-1970 timestamp buckets the same way as any other.
pub fn hour_bucket(timestamp_secs: i64) -> i64 {
    timestamp_secs.div_euclid(USAGE_BUCKET_SECS)
}

/// The first and last whole second of the hour `timestamp_secs` falls in — the bucket is
/// `[start, start + USAGE_BUCKET_SECS)`, so the last second is one before its end.
///
/// Saturating, so an instant near the ends of the epoch names a range this type can hold rather
/// than wrapping into another hour: where the hour's own start is not representable the range
/// begins at the smallest instant there is, which widens it past that hour's end — reachable only
/// for an instant no reported usage can carry, every one of them being held to a window around now
/// ([`usage_instant_out_of_bounds`]).
pub fn hour_bounds(timestamp_secs: i64) -> (i64, i64) {
    let first_secs = hour_bucket(timestamp_secs).saturating_mul(USAGE_BUCKET_SECS);
    (
        first_secs,
        first_secs.saturating_add(USAGE_BUCKET_SECS - 1),
    )
}

/// A stored string as the optional response member it fills — `Some` only when the
/// stored record NAMES something.
///
/// Every identity this store holds as a plain `String` spells "carries none" as the
/// empty string (a registration without a legacy `CustomerIdentifier`, a license
/// granted without an account id — see [`License::names_customer`], which guards on
/// exactly that before comparing either form). A member the record does not carry is
/// therefore left OUT of the response rather than answered blank, which is also all its
/// own modelled constraints allow: `CustomerAWSAccountId` is `@length` 1..255 with
/// pattern `^[0-9]+$`, which the empty string satisfies neither of.
#[must_use]
pub fn stored_member(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_string())
}

/// `time` as whole epoch seconds.
pub fn epoch_secs(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_secs()).unwrap_or(i64::MAX),
        Err(before) => -i64::try_from(before.duration().as_secs()).unwrap_or(i64::MAX),
    }
}

/// Now, as whole epoch seconds.
pub fn now_epoch_secs() -> i64 {
    epoch_secs(SystemTime::now())
}

/// The signature `RegisterUsage` returns for a registration.
///
/// `RegisterUsageResult$Signature` is documented as "JWT Token", so the value is a
/// compact JWT over the stored registration's own claims: the product, the public key
/// version, the nonce, the customer and the instant the registration was made.
///
/// It is an UNSECURED JWT (RFC 7519 §6: `alg` `none`, empty third segment). The real
/// service signs with a private key whose public half it publishes for the seller to
/// verify against; this emulator publishes no such key, so a MAC here would be bytes no
/// client could ever verify — claiming a signature that does not exist. The header says
/// `none` instead, which is exactly what is true of it.
///
/// Pure in its arguments, so the same registration always has the same token — and the
/// value is persisted, so a later call reads it back rather than recomputing it.
///
/// Each segment is coded by [`::service_common::jwt::encode_base64url`], the workspace's
/// one coding of a JOSE value (base64url without padding, RFC 7515 §2), so this token's
/// segments cannot drift from the segments every other emulated service writes and reads.
pub fn registration_signature(
    product_code: &str,
    public_key_version: i32,
    nonce: &str,
    customer: &str,
    issued_at_secs: i64,
) -> String {
    let header = ::serde_json::json!({
        "typ": "JWT",
        "alg": "none",
        "kid": public_key_version.to_string(),
    });
    let claims = ::serde_json::json!({
        "iss": "aws-marketplace",
        "sub": customer,
        "productCode": product_code,
        "nonce": nonce,
        "publicKeyVersion": public_key_version,
        "iat": issued_at_secs,
    });
    format!(
        "{}.{}.",
        ::service_common::jwt::encode_base64url(header.to_string().as_bytes()),
        ::service_common::jwt::encode_base64url(claims.to_string().as_bytes())
    )
}

/// A hash over everything a `MeterUsage` request reports, apart from its
/// `ClientToken` and the mode the call runs in.
///
/// `MeterUsageRequest$ClientToken`: "Passing the same value to a later call to an
/// operation requires that you also pass the same value for all other parameters" —
/// so this is what a replay is compared against, and it compares the request in its
/// NORMALIZED form, which normalizes only what the model says carries no meaning of its
/// own:
///
/// * the reported instant is the VALUE the request passed for `Timestamp`, to the second,
///   because in the regime a `ClientToken` selects "The Timestamp request parameter is not
///   rounded down to the hour and is not used for duplicate validation" — the once-per-hour
///   rounding is the token-LESS regime's, where the hour index
///   ([`ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::dedup_entry_in_hour`])
///   is what de-duplicates, so it is no part of what a retried token is compared against;
/// * the allocations are the SET of buckets they split the quantity into
///   ([`allocation_buckets`]), tags and buckets alike unordered, because a set's wire
///   order carries no meaning;
/// * a quantity is its VALUE, never the member or the text it arrived in.
///
/// `DryRun` is no part of it: it selects whether the reported usage is carried out, so
/// two calls differing only there report the SAME usage, and the token stands for that
/// usage — which is why a dry-run retry replays the stored id rather than conflicting.
pub fn meter_usage_fingerprint(
    product_code: &str,
    dimension: &str,
    timestamp_secs: i64,
    quantity: Quantity,
    allocations: &[UsageAllocation],
) -> u64 {
    let mut hasher = DefaultHasher::new();
    product_code.hash(&mut hasher);
    dimension.hash(&mut hasher);
    timestamp_secs.hash(&mut hasher);
    quantity.hash(&mut hasher);
    // A `Vec`'s own hash carries its length, so how MANY buckets the request split its
    // quantity into is part of the fingerprint without counting them separately.
    allocation_buckets(allocations).hash(&mut hasher);
    hasher.finish()
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState>)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::Tag;

    /// 2026-03-15T12:10:00Z — 600 seconds into its hour, so the bucket has room on both
    /// sides of it.
    const MID_HOUR: i64 = 1_773_576_600;

    /// One allocation: the share it names in the whole-number member, and its tags in the
    /// order the wire carried them.
    fn allocation(share: i32, tags: &[(&str, &str)]) -> UsageAllocation {
        UsageAllocation {
            allocated_usage_quantity: Some(share),
            allocated_usage_quantity_as_decimal: None,
            tags: Some(
                tags.iter()
                    .map(|(key, value)| Tag {
                        key: (*key).to_string(),
                        value: (*value).to_string(),
                    })
                    .collect(),
            ),
        }
    }

    /// The fingerprint of one report of 4 units split into `allocations`, at
    /// `timestamp_secs`.
    fn fingerprint(timestamp_secs: i64, allocations: &[UsageAllocation]) -> u64 {
        meter_usage_fingerprint(
            "7xkh1qv0ab2cd3ef",
            "Users",
            timestamp_secs,
            Quantity::from_whole(4),
            allocations,
        )
    }

    /// One row of the hour-bounds table: an instant, and the hour it falls in.
    struct HourRow {
        case: &'static str,
        timestamp_secs: i64,
        first_secs: i64,
        last_secs: i64,
    }

    /// The hour a reported instant falls in is the span the once-per-hour rule searches,
    /// so its bounds are the first and last whole second of that hour.
    #[test]
    fn an_hour_is_bounded_by_its_first_and_its_last_whole_second() {
        let hour_start = MID_HOUR - 600;
        // The rows differ along where in its hour the instant falls, which side of the
        // epoch it lies on, and whether the hour reaches the ends of the type.
        let rows = [
            HourRow {
                case: "mid-hour",
                timestamp_secs: MID_HOUR,
                first_secs: hour_start,
                last_secs: hour_start + USAGE_BUCKET_SECS - 1,
            },
            HourRow {
                case: "the first second of the hour",
                timestamp_secs: hour_start,
                first_secs: hour_start,
                last_secs: hour_start + USAGE_BUCKET_SECS - 1,
            },
            HourRow {
                case: "the last second of the hour",
                timestamp_secs: hour_start + USAGE_BUCKET_SECS - 1,
                first_secs: hour_start,
                last_secs: hour_start + USAGE_BUCKET_SECS - 1,
            },
            HourRow {
                case: "one second past the hour",
                timestamp_secs: hour_start + USAGE_BUCKET_SECS,
                first_secs: hour_start + USAGE_BUCKET_SECS,
                last_secs: hour_start + 2 * USAGE_BUCKET_SECS - 1,
            },
            HourRow {
                case: "the epoch itself",
                timestamp_secs: 0,
                first_secs: 0,
                last_secs: USAGE_BUCKET_SECS - 1,
            },
            HourRow {
                case: "one second before the epoch",
                timestamp_secs: -1,
                first_secs: -USAGE_BUCKET_SECS,
                last_secs: -1,
            },
            // Saturating: the hour an extreme instant falls in is still a range this type
            // holds, and it still holds that instant.
            HourRow {
                case: "the largest instant",
                timestamp_secs: i64::MAX,
                first_secs: i64::MAX - i64::MAX.rem_euclid(USAGE_BUCKET_SECS),
                last_secs: i64::MAX,
            },
            HourRow {
                case: "the smallest instant",
                timestamp_secs: i64::MIN,
                first_secs: i64::MIN,
                last_secs: i64::MIN + USAGE_BUCKET_SECS - 1,
            },
        ];
        for row in rows {
            let case = row.case;
            let actual = hour_bounds(row.timestamp_secs);
            assert_eq!(
                actual,
                (row.first_secs, row.last_secs),
                "case {case:?}: expected the hour ({}, {}), got {actual:?}",
                row.first_secs,
                row.last_secs
            );
            assert!(
                actual.0 <= row.timestamp_secs && row.timestamp_secs <= actual.1,
                "case {case:?}: the hour {actual:?} must hold the instant {}",
                row.timestamp_secs
            );
        }
    }

    /// A token's request is compared on the instant it PASSED, to the second: the
    /// once-per-hour rounding belongs to the token-less regime, and the regime a
    /// `ClientToken` selects is the one the model says the `Timestamp` is not rounded in.
    #[test]
    fn a_reported_instant_is_compared_as_the_value_the_request_passed() {
        let hour_start = MID_HOUR - 600;
        let rows: &[(&str, i64, bool)] = &[
            ("the same second", MID_HOUR, true),
            ("one second later", MID_HOUR + 1, false),
            ("one second earlier", MID_HOUR - 1, false),
            ("a minute later in the hour", MID_HOUR + 60, false),
            ("the first second of the hour", hour_start, false),
            // The bucket is [start, start + 3600) — inside it changes nothing here.
            ("the last second of the hour", hour_start + USAGE_BUCKET_SECS - 1, false),
            ("one second before the hour", hour_start - 1, false),
            ("one second past the hour", hour_start + USAGE_BUCKET_SECS, false),
            ("a whole hour earlier", MID_HOUR - USAGE_BUCKET_SECS, false),
        ];
        let reported = fingerprint(MID_HOUR, &[]);
        for (case, timestamp_secs, same) in rows {
            let actual = fingerprint(*timestamp_secs, &[]);
            assert_eq!(
                actual == reported,
                *same,
                "case {case:?}: expected same request {same}, got fingerprint {actual} against \
                 {reported}"
            );
        }
    }

    #[test]
    fn allocations_are_compared_as_the_set_of_buckets_they_are() {
        let blue = allocation(1, &[("team", "blue")]);
        let red = allocation(3, &[("team", "red")]);
        let reported = fingerprint(MID_HOUR, &[blue.clone(), red.clone()]);
        let rows: &[(&str, Vec<UsageAllocation>, bool)] = &[
            ("the same order", vec![blue.clone(), red.clone()], true),
            ("the buckets reversed", vec![red.clone(), blue.clone()], true),
            (
                "one bucket's tags reversed",
                vec![
                    allocation(1, &[("team", "blue")]),
                    allocation(3, &[("team", "red")]),
                ],
                true,
            ),
            (
                "the buckets holding each other's share",
                vec![allocation(3, &[("team", "blue")]), allocation(1, &[("team", "red")])],
                false,
            ),
            (
                "the same total in one bucket",
                vec![allocation(4, &[("team", "blue")])],
                false,
            ),
            ("no allocations at all", vec![], false),
        ];
        for (case, allocations, same) in rows {
            let actual = fingerprint(MID_HOUR, allocations);
            assert_eq!(
                actual == reported,
                *same,
                "case {case:?}: expected same request {same}, got fingerprint {actual} against \
                 {reported}"
            );
        }
    }

    #[test]
    fn a_tag_set_is_compared_as_a_set_whatever_its_wire_order() {
        let tags = [("env", "prod"), ("team", "blue"), ("zone", "a")];
        let reported = fingerprint(MID_HOUR, &[allocation(4, &tags)]);
        // Every rotation of one allocation's tags is the same tag set.
        for shift in 1..tags.len() {
            let mut rotated = tags;
            rotated.rotate_left(shift);
            let actual = fingerprint(MID_HOUR, &[allocation(4, &rotated)]);
            assert_eq!(
                actual, reported,
                "case rotation by {shift}: a tag set carries no wire order, got {actual} against \
                 {reported}"
            );
        }
    }
}
