// SPDX-License-Identifier: CC0-1.0

//! The PARTNER AVAILABILITY SEARCH half of this service's state: the searches a
//! caller starts, and the Last Mile partner catalog they are answered from.
//!
//! A search is a caller-created record, like a connection: `StartPartnerAvailabilitySearch`
//! allocates one and the two reporting operations (`GetPartnerAvailabilitySearch`,
//! `ListPartnerAvailabilitySearches`) compute their answers from it. Nothing else
//! writes one — the record's own members are written once, where it is minted, and
//! never again, so the two readers can never disagree about what a search holds.
//!
//! WHAT THE CLOCK OWES ONE. The search "runs in the background" and "partners add
//! results as they respond", so a search is returned in a non-terminal status and the
//! CLOCK carries it along: the queried partners are asked together and share one
//! [`SEARCH_SETTLE_SPAN`] between them, so each one's answer is due one
//! [`PARTNER_RESPONSE_SPAN`] after the one before it, the last of them as that settle
//! span elapses, and a read reports the answers that were due by the instant it was
//! made. The dues are DERIVED from the instant the search started, so nothing is
//! written on a read and two reads made at the same instant report the same search
//! however many calls came in between.
//!
//! WHERE THE ANSWERS COME FROM. Which Last Mile partners the service queries, and what
//! each of them offers, is the SERVICE's to publish — the model binds no operation that
//! creates a partner — so it is a fixed catalog here ([`LAST_MILE_PARTNERS`]), exactly
//! as the Environment catalog is ([`super::environment_catalog`]). What the ADDRESS
//! decides is one thing and no more: the territory a partner publishes is a set of
//! countries, and `Address$country` names one, so a partner reports the coverage it
//! publishes where it serves the country and "cannot provide connectivity" where it
//! does not. No coverage is derived from the street, the locality or the postal code:
//! which buildings a partner's network reaches is not published anywhere, and deriving
//! it from the text of a request would be inventing a partner's network map.

use std::time::{Duration, Instant, SystemTime};

use super::ComAmazonawsInterconnectInterconnectState;
use crate::ops::types::{
    Address, EstimatedInstallationTime, PartnerAvailabilitySearchMetadata,
    PartnerAvailabilitySearchResult, PartnerAvailabilitySearchSummary,
};

/// How long a search and its results stay readable.
///
/// Documented, not chosen: "The search and its results remain available for 24 hours
/// after the search starts" (`GetPartnerAvailabilitySearch`), and the listing reports
/// "the partner availability searches that you started in the last 24 hours"
/// (`ListPartnerAvailabilitySearches`) — one span, so the two operations stop
/// answering for a search at the same instant. Once it has elapsed the record leaves
/// the store with its token index entry, by the same clock-driven pass that settles
/// connection states, so a search really does release the memory and its identifier
/// then reads as absent.
pub const SEARCH_RETENTION: Duration = Duration::from_secs(24 * 60 * 60);

/// How long a started search takes to reach its terminal status, with every queried
/// partner's answer in.
///
/// AWS publishes no duration for a search — only that it "runs in the background" and
/// that "partners add results as they respond" — so this is an emulator-chosen span
/// inside the core's 250–750 ms window, the same window this service's two connection
/// spans are chosen inside ([`super::PROVISIONING_SPAN`], [`super::ACTIVATION_SPAN`]).
/// It sits at the window's long end because the WHOLE progression is shared out across
/// it: the partners are queried together, so they answer one after another inside this
/// one span rather than taking a span each. The due instants are derived from the
/// instant the search started; nothing ever sleeps on it.
pub const SEARCH_SETTLE_SPAN: Duration = Duration::from_millis(750);

/// How long ONE queried partner takes to answer a running search: an equal share of
/// [`SEARCH_SETTLE_SPAN`], so the last of the [`LAST_MILE_PARTNERS`] answers as that
/// span elapses however many partners the published catalog holds.
///
/// It is deliberately non-zero: a caller that reads straight back must still observe the
/// search running, with the answers received so far and not the whole set. Each
/// partner's due instant is DERIVED from the instant the search started; nothing ever
/// sleeps on it.
pub const PARTNER_RESPONSE_SPAN: Duration = Duration::from_nanos(
    (SEARCH_SETTLE_SPAN.as_nanos() / LAST_MILE_PARTNERS.len() as u128) as u64,
);

/// The most searches an account holds at once.
///
/// AWS enforces a quota on searches but publishes no number, so the limit itself is
/// emulator-chosen; what matters is that there IS one, and that exceeding it is
/// answered with the quota error the operation models
/// (`ServiceQuotaExceededException`) rather than by growing the store for the life of
/// the process. A search leaves the store once [`SEARCH_RETENTION`] has elapsed, so
/// the store is bounded by the clock as well as by this count.
pub const MAX_SEARCHES: usize = 100;

/// `SearchStatus`: "the search is running and is waiting for partners to respond".
pub const SEARCH_RUNNING_STATUS: &str = "PENDING";

/// `SearchStatus`: "all partners responded".
pub const SEARCH_COMPLETE_STATUS: &str = "COMPLETE";

/// `PartnerAvailabilitySearchResult$status`: "the address is on the partner's network".
pub const COVERAGE_ON_NET: &str = "ON_NET";

/// `PartnerAvailabilitySearchResult$status`: "the partner has a facility near the
/// address".
pub const COVERAGE_NEAR_BY_FACILITY: &str = "NEAR_BY_FACILITY";

/// `PartnerAvailabilitySearchResult$status`: "the partner can provide connectivity at
/// the address".
pub const COVERAGE_AVAILABLE: &str = "AVAILABLE";

/// `PartnerAvailabilitySearchResult$status`: "the partner cannot provide connectivity
/// at the address".
pub const COVERAGE_NOT_AVAILABLE: &str = "NOT_AVAILABLE";

/// Every coverage class `PartnerAvailabilitySearchResult$status` documents, in the
/// order its documentation lists them
/// (`smithy_query(query="doc",shape="PartnerAvailabilitySearchResult",member="status")`).
/// The member targets a plain `String`, so the model states these values in prose
/// rather than as an enum: this is that list, and the only values a result carries.
pub const COVERAGE_CLASSES: [&str; 4] = [
    COVERAGE_ON_NET,
    COVERAGE_NEAR_BY_FACILITY,
    COVERAGE_AVAILABLE,
    COVERAGE_NOT_AVAILABLE,
];

/// One Last Mile partner the service queries for availability, with what it publishes.
#[derive(Debug, Clone)]
pub struct LastMilePartner {
    /// `PartnerAvailabilitySearchResult$partnerId`, "the identifier of the partner":
    /// the partner's own published identifier, so every search reports one partner
    /// under one identifier.
    pub id: &'static str,
    /// `PartnerAvailabilitySearchResult$partnerName`.
    pub name: &'static str,
    /// The territory the partner publishes, as country codes: both ISO 3166-1 forms
    /// of each country it serves, because `Address$country` is `@length(min: 2, max: 3)`
    /// and so holds either the two-letter or the three-letter code, and a request may
    /// spell the same country in either.
    pub territory: &'static [&'static str],
    /// The coverage the partner publishes inside its territory, one of
    /// [`COVERAGE_CLASSES`].
    pub coverage: &'static str,
    /// The bandwidths it offers there (`availableBandwidths`, "the bandwidths the
    /// partner offers at the address"), each written as `ConnectionBandwidth`'s
    /// `^\d+[MG]bps$` pattern states.
    pub bandwidths: &'static [&'static str],
    /// The port types it offers there (`portTypes`), named by the IEEE port standards
    /// a last-mile handoff is published under.
    pub port_types: &'static [&'static str],
    /// `sla`, "the partner's service level agreement (SLA), as an availability
    /// percentage", inside the member's `@range(min: 0, max: 100)`.
    pub sla: f64,
    /// The low end of `estimatedInstallationTime`, in [`Self::installation_unit`].
    pub installation_min: i32,
    /// The high end of it.
    pub installation_max: i32,
    /// Which unit those two are counted in, one of the values
    /// `EstimatedInstallationTimeUnit` models
    /// ([`crate::ops::types::ESTIMATED_INSTALLATION_TIME_UNIT_VALUES`]).
    pub installation_unit: &'static str,
}

impl LastMilePartner {
    /// Whether this partner's published territory covers `country`, the country code
    /// the searched address names.
    ///
    /// Compared against the CANONICAL address ([`canonical_address`]), whose country
    /// code is already folded to the upper case the territory is published in, so the
    /// same country spelled either way and in either case reaches the same answer.
    pub fn serves(&self, country: &str) -> bool {
        self.territory.contains(&country)
    }
}

/// The Last Mile partners the service queries, in the order it queries them.
///
/// The model binds no operation that creates a partner, so this catalog is not the
/// emulator's to invent per request: it is what the service publishes, with each
/// partner's own identifier, territory, coverage class, bandwidths, port types, SLA
/// and installation estimate. Every search is answered from these entries and from the
/// searched address, so two searches of one address report the same partners with the
/// same offerings, whoever asks and whenever.
pub const LAST_MILE_PARTNERS: [LastMilePartner; 3] = [
    LastMilePartner {
        id: "lmp-northstar",
        name: "Northstar Metro Fiber",
        territory: &["US", "USA", "CA", "CAN"],
        coverage: COVERAGE_ON_NET,
        bandwidths: &["1Gbps", "10Gbps"],
        port_types: &["1000BASE-LX", "10GBASE-LR"],
        sla: 99.95,
        installation_min: 10,
        installation_max: 15,
        installation_unit: "BUSINESS_DAYS",
    },
    LastMilePartner {
        id: "lmp-meridian",
        name: "Meridian Access Networks",
        territory: &["US", "USA", "MX", "MEX", "BR", "BRA"],
        coverage: COVERAGE_NEAR_BY_FACILITY,
        bandwidths: &["500Mbps", "1Gbps", "2Gbps"],
        port_types: &["1000BASE-LX"],
        sla: 99.9,
        installation_min: 3,
        installation_max: 6,
        installation_unit: "WEEKS",
    },
    LastMilePartner {
        id: "lmp-caledonia",
        name: "Caledonia Broadband",
        territory: &["GB", "GBR", "IE", "IRL", "DE", "DEU", "FR", "FRA"],
        coverage: COVERAGE_AVAILABLE,
        bandwidths: &["1Gbps", "10Gbps", "100Gbps"],
        port_types: &["10GBASE-LR", "100GBASE-LR4"],
        sla: 99.99,
        installation_min: 30,
        installation_max: 45,
        installation_unit: "CALENDAR_DAYS",
    },
];

/// One started search, as the store holds it.
///
/// Every member is written once, where the search is minted, and never again: a
/// search's answers are a function of this record and of the clock, so there is
/// nothing for a later call to update.
#[derive(Debug, Clone)]
pub struct StoredSearch {
    /// The address the search runs on, in the one form the search uses
    /// ([`canonical_address`]) — which is what both
    /// `StartPartnerAvailabilitySearchResponse$canonicalAddress` and
    /// `PartnerAvailabilitySearchMetadata$address` ("the standardized Address that was
    /// searched") report, so the caller is told the address its results were produced
    /// for rather than the text it sent.
    pub address: Address,
    /// The bandwidth the request narrowed the search by ("limit results to partners
    /// that offer this bandwidth"), absent when it narrowed by none.
    pub bandwidth: Option<String>,
    /// The Region this search belongs to: this service's endpoints are regional, so a
    /// search is resolved only for requests signed for the Region it was started in,
    /// exactly as a connection is ([`super::visible_in`]).
    pub region: String,
    /// When the search started, as the two timestamp members report it.
    pub created_at: SystemTime,
    /// The same instant on the MONOTONIC clock, which is what every due below is
    /// measured from: a partner's answer falls due a span after the search started,
    /// and a wall clock the host may step is no basis for that.
    pub started: Instant,
}

/// A fresh `SearchIdentifier`: the hyphenated v4 UUID the member's pattern
/// (`^[0-9a-fA-F]{8}-…-[0-9a-fA-F]{12}$`, length exactly 36) describes.
///
/// The same text a `ConnectionSharedId` is minted as ([`super::new_shared_id`]),
/// because the model states that same pattern and that same length for both, so the
/// mint is not written twice.
pub fn new_search_id() -> String {
    super::new_shared_id()
}

/// The length one `Address` member may hold, as the model states it for that member
/// (`smithy_query(shape="Address")`).
///
/// Every member of the canonical address travels back on the member it came from, so
/// the standardisation is bounded by the member's OWN `@length`, not by a floor shared
/// across the structure: `street`, `locality`, `region` and `postalCode` carry
/// `@length(min: 1)`, `addressNumber` states no minimum, and `country` carries
/// `@length(min: 2, max: 3)`.
#[derive(Debug, Clone, Copy)]
struct MemberLength {
    /// The member's `@length(min:)`, zero where it states none.
    min: usize,
    /// The member's `@length(max:)`.
    max: usize,
}

impl MemberLength {
    /// Whether `value` is inside these bounds, counted in the characters a modelled
    /// string length counts.
    fn holds(self, value: &str) -> bool {
        let length = value.chars().count();
        length >= self.min && length <= self.max
    }
}

/// `Address$street`: `@length(min: 1, max: 256)`.
const STREET_LENGTH: MemberLength = MemberLength { min: 1, max: 256 };

/// `Address$addressNumber`: `@length(max: 64)`, with no minimum.
const ADDRESS_NUMBER_LENGTH: MemberLength = MemberLength { min: 0, max: 64 };

/// `Address$locality`: `@length(min: 1, max: 128)`.
const LOCALITY_LENGTH: MemberLength = MemberLength { min: 1, max: 128 };

/// `Address$region`: `@length(min: 1, max: 128)`.
const REGION_LENGTH: MemberLength = MemberLength { min: 1, max: 128 };

/// `Address$postalCode`: `@length(min: 1, max: 32)`.
const POSTAL_CODE_LENGTH: MemberLength = MemberLength { min: 1, max: 32 };

/// `Address$country`: `@length(min: 2, max: 3)` — "the ISO 3166 two-letter or
/// three-letter country code".
const COUNTRY_LENGTH: MemberLength = MemberLength { min: 2, max: 3 };

/// Every run of whitespace in `value` collapsed to a single space, with the
/// surrounding whitespace dropped.
fn collapse_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Normalise one free-text member of an address: the surrounding whitespace dropped
/// and every internal run of it collapsed to a single space.
///
/// Applied only where the normalised form stays inside `length`, the bounds the member
/// it travels on carries — otherwise the member keeps what it came with. A member whose
/// text is nothing BUT whitespace is the first case of that (its collapsed form is the
/// empty string, below every `@length(min: 1)` member's floor), and a member whose floor
/// is higher is the same case: a standardisation that put a value outside its own
/// member's bounds would hand back an address the operations that take one would refuse.
fn canonical_text(value: &str, length: MemberLength) -> String {
    let collapsed = collapse_whitespace(value);
    if length.holds(&collapsed) {
        collapsed
    } else {
        value.to_string()
    }
}

/// The same for a member whose value is a CODE rather than free text — `country` (an
/// ISO 3166-1 code) and `postalCode` — which are published in upper case, so the
/// canonical form folds the case as well.
///
/// Bounded by the same rule, which is why the folding is conditional: upper-casing is
/// not length-preserving in every script, so a folded form outside the member's bounds
/// is not applied, and nor is the whitespace collapse underneath it — the canonical
/// address stays inside the bounds its own members carry.
fn canonical_code(value: &str, length: MemberLength) -> String {
    let folded = collapse_whitespace(value).to_uppercase();
    if length.holds(&folded) {
        folded
    } else {
        canonical_text(value, length)
    }
}

/// The standardized form of `address`: the form the search runs on and reports.
///
/// ONE rule, applied where a search is minted, so the address the start reports, the
/// address the metadata reports and the address each partner's result reports are the
/// same value rather than three standardisations. What it does is spelled out by
/// [`canonical_text`] and [`canonical_code`]: whitespace normalised everywhere, case
/// folded on the two members that carry codes, each only where the normalised form
/// stays inside the length that member is modelled with, and nothing invented — no
/// member is re-spelled, re-ordered or filled in from another, because a
/// standardisation that guessed at what a caller meant would report an address nobody
/// searched.
pub fn canonical_address(address: &Address) -> Address {
    Address {
        street: canonical_text(&address.street, STREET_LENGTH),
        address_number: address
            .address_number
            .as_deref()
            .map(|number| canonical_text(number, ADDRESS_NUMBER_LENGTH)),
        locality: canonical_text(&address.locality, LOCALITY_LENGTH),
        region: canonical_text(&address.region, REGION_LENGTH),
        postal_code: canonical_code(&address.postal_code, POSTAL_CODE_LENGTH),
        country: canonical_code(&address.country, COUNTRY_LENGTH),
    }
}

/// Whether two addresses name the same place, member by member.
///
/// `Address` has no derived equality, and a repeated search carrying a `clientToken`
/// has to be told from a different search carrying the same token
/// ([`ComAmazonawsInterconnectInterconnectState::search_for_token`]). Compared on the
/// CANONICAL forms, so two spellings of one address — a stray double space, a
/// lower-case country code — are the same search rather than two.
pub fn address_eq(left: &Address, right: &Address) -> bool {
    left.street == right.street
        && left.address_number == right.address_number
        && left.locality == right.locality
        && left.region == right.region
        && left.postal_code == right.postal_code
        && left.country == right.country
}

/// When the partner at `index` of [`LAST_MILE_PARTNERS`] answers `stored`: one
/// [`PARTNER_RESPONSE_SPAN`] after the partner before it, so the answers arrive in
/// the order the service queries them.
fn response_due(stored: &StoredSearch, index: usize) -> Instant {
    stored.started + PARTNER_RESPONSE_SPAN * (u32::try_from(index).unwrap_or(u32::MAX) + 1)
}

/// How many of the queried partners had answered `stored` by `now`.
pub fn responded_count(stored: &StoredSearch, now: Instant) -> usize {
    LAST_MILE_PARTNERS
        .iter()
        .enumerate()
        .filter(|(index, _)| response_due(stored, *index) <= now)
        .count()
}

/// The `SearchStatus` of `stored` at `now`.
///
/// "PENDING – the search is running and is waiting for partners to respond" while any
/// queried partner has yet to answer, and "COMPLETE – all partners responded" once
/// every one of them has.
///
/// The other two statuses the member documents are the statuses of a FINISHED search
/// that some ("PARTIAL") or none ("FAILED") of its partners answered, and no search
/// here ends in either: every partner this service queries is one it publishes, and
/// each of them answers. They are unreachable for the same reason the `down` and
/// `failed` connection states are ([`super::owed_progression`]) — the fault they
/// report is one this emulator cannot have — rather than because a status is being
/// withheld.
pub fn search_status(stored: &StoredSearch, now: Instant) -> &'static str {
    if responded_count(stored, now) < LAST_MILE_PARTNERS.len() {
        SEARCH_RUNNING_STATUS
    } else {
        SEARCH_COMPLETE_STATUS
    }
}

/// When `stored` was "last updated", which is when the last answer it holds arrived:
/// the due instant of the most recent partner to have answered, or the instant the
/// search started while none has.
///
/// Derived from the same dues the results are, so the timestamp a read reports is the
/// instant the results it reports became what they are — and two reads made between
/// two answers report one `updatedAt` rather than the clock of whoever asked.
pub fn search_updated_at(stored: &StoredSearch, now: Instant) -> SystemTime {
    stored.created_at
        + PARTNER_RESPONSE_SPAN * u32::try_from(responded_count(stored, now)).unwrap_or(u32::MAX)
}

/// What one partner answers for the address `stored` runs on, or `None` when the
/// search's `bandwidth` narrows the partner out of the results.
///
/// The coverage is the partner's published class where its territory covers the
/// address's country and "cannot provide connectivity at the address" where it does
/// not; a partner that cannot provide connectivity there offers no bandwidth, no port
/// type, no SLA and no installation estimate AT THAT ADDRESS, so it reports none of
/// them rather than its offering somewhere else.
///
/// `bandwidth` then does what the member says — "limit results to partners that offer
/// this bandwidth" — against exactly those offered bandwidths, so a partner that does
/// not offer it is absent from the results rather than reported with an offering the
/// caller excluded.
///
/// `partnerPortal` and `moreInformationUri` are left unset: a URL this emulator handed
/// out would have to lead somewhere a caller can fetch, and nothing here serves a
/// partner's portal — the same reason the Environment catalog publishes no
/// `activationPageUrl`.
fn answer_of(partner: &LastMilePartner, stored: &StoredSearch) -> Option<PartnerAvailabilitySearchResult> {
    let coverage = if partner.serves(&stored.address.country) {
        partner.coverage
    } else {
        COVERAGE_NOT_AVAILABLE
    };
    let reachable = coverage != COVERAGE_NOT_AVAILABLE;
    let available_bandwidths: Vec<String> = if reachable {
        partner
            .bandwidths
            .iter()
            .map(|bandwidth| (*bandwidth).to_string())
            .collect()
    } else {
        Vec::new()
    };
    if stored
        .bandwidth
        .as_ref()
        .is_some_and(|wanted| !available_bandwidths.contains(wanted))
    {
        return None;
    }
    Some(PartnerAvailabilitySearchResult {
        partner_id: partner.id.to_string(),
        partner_name: partner.name.to_string(),
        // "The Address as standardized by the partner": the partners of this service
        // standardise an address by the one rule the search itself does
        // ([`canonical_address`]), so a result reports the address the search ran on
        // rather than a second standardisation of it.
        canonical_address: stored.address.clone(),
        available_bandwidths,
        status: coverage.to_string(),
        estimated_installation_time: reachable.then(|| EstimatedInstallationTime {
            min: partner.installation_min,
            max: partner.installation_max,
            unit: partner.installation_unit.to_string(),
        }),
        port_types: reachable.then(|| {
            partner
                .port_types
                .iter()
                .map(|port_type| (*port_type).to_string())
                .collect()
        }),
        sla: reachable.then_some(partner.sla),
        partner_portal: None,
        more_information_uri: None,
    })
}

/// The answers `stored` holds at `now`: one for each queried partner that has answered
/// by then and that the search's `bandwidth` does not narrow out.
///
/// "While the search is still running, the response contains the results received so
/// far", so this is a prefix of the answers a completed search reports — never a
/// different set — and it is derived from the record and the clock, so nothing a read
/// does changes what the next read sees.
pub fn search_results(stored: &StoredSearch, now: Instant) -> Vec<PartnerAvailabilitySearchResult> {
    LAST_MILE_PARTNERS
        .iter()
        .take(responded_count(stored, now))
        .filter_map(|partner| answer_of(partner, stored))
        .collect()
}

/// The `PartnerAvailabilitySearchMetadata` of `id` at `now`.
pub fn search_metadata(
    id: &str,
    stored: &StoredSearch,
    now: Instant,
) -> PartnerAvailabilitySearchMetadata {
    PartnerAvailabilitySearchMetadata {
        id: id.to_string(),
        status: search_status(stored, now).to_string(),
        created_at: ::aws_smithy_types::DateTime::from(stored.created_at),
        updated_at: ::aws_smithy_types::DateTime::from(search_updated_at(stored, now)),
        address: stored.address.clone(),
    }
}

/// Project a stored search into the `PartnerAvailabilitySearchSummary` the listing
/// reports, so both views report one record rather than two.
///
/// The summary is the metadata without the address — "each item is a summary that
/// doesn't include the searched address" — and every member it does carry is read off
/// the same record and the same clock the full view reads, so a search's status and
/// timestamps cannot differ between the two.
pub fn search_summary(
    id: &str,
    stored: &StoredSearch,
    now: Instant,
) -> PartnerAvailabilitySearchSummary {
    let metadata = search_metadata(id, stored, now);
    PartnerAvailabilitySearchSummary {
        id: metadata.id,
        status: metadata.status,
        created_at: metadata.created_at,
        updated_at: metadata.updated_at,
    }
}

/// How the service words a `searchIdentifier` that names no stored search.
///
/// Built the way this service's other identifier-addressed read refusals are
/// ([`super::connection_not_retrievable_message`]): its own refusal envelope, the
/// retrieval that could not be served, and the identifier the request carried. A
/// search that was never started, and one whose documented 24 hours have elapsed, get
/// the same sentence: both name nothing this endpoint holds.
pub fn search_not_retrievable_message(identifier: &str) -> String {
    format!(
        "{}Unable to retrieve partner availability search {identifier}, as it does not exist",
        super::REFUSAL_ENVELOPE
    )
}

/// How the start words the account's search quota ([`MAX_SEARCHES`]) being full.
///
/// Fixed text but for the limit itself, which is read from the one constant the start
/// counts against, so the number the caller is told is the number that refused it —
/// the shape [`super::connection_quota_exceeded_message`] states for this service's
/// other quota.
pub fn search_quota_exceeded_message() -> String {
    format!(
        "{}the account already holds the maximum of {MAX_SEARCHES} partner availability searches",
        super::REFUSAL_ENVELOPE
    )
}

/// How the start words a `clientToken` that already started a search but arrived with
/// different parameters, naming the token and the search it started.
///
/// A fault in the REQUEST — the token names a search other than the one this call
/// describes — worded the way this service words the same fault on the create
/// ([`super::client_token_reused_message`]), so a caller meets one sentence for one
/// mistake whichever operation it made it on.
pub fn search_token_reused_message(client_token: &str, search_id: &str) -> String {
    format!(
        "{}clientToken '{client_token}' was already used to start partner availability search '{search_id}' with different parameters",
        super::REFUSAL_ENVELOPE
    )
}

/// The tag `ListPartnerAvailabilitySearches` stamps on the cursors it issues, beside
/// the tags the service's other listings stamp on theirs
/// ([`super::ENVIRONMENT_CURSOR_TAG`]).
pub const SEARCH_CURSOR_TAG: &str = "pas:";

/// The scope a `ListPartnerAvailabilitySearches` cursor is issued under: this
/// operation's tag and the regional endpoint that served the page.
///
/// A cursor names the last key of ONE walked sequence, and the sequence this listing
/// walks is the searches of the Region the request was signed for; the request narrows
/// it by nothing else. So a cursor another Region's endpoint issued names a position in
/// a sequence this call never walked, and resuming after it would skip every search of
/// THIS sequence sorting at or below it.
pub fn search_cursor_scope(region: &str) -> String {
    format!("{SEARCH_CURSOR_TAG}{}", super::cursor_scope_field(region))
}

impl ComAmazonawsInterconnectInterconnectState {
    /// The search `identifier` names IN `region`, which is the only search a request
    /// signed for that Region can reach by identifier.
    ///
    /// A search belongs to the Region it was started in, so an identifier allocated
    /// through another Region's endpoint resolves to nothing here — the same answer an
    /// identifier that was never allocated gets.
    pub fn search_in(&self, region: &str, identifier: &str) -> Option<&StoredSearch> {
        self.searches
            .get(identifier)
            .filter(|stored| stored.region == region)
    }

    /// Every search a request signed for `region` sees, in `SearchIdentifier` order
    /// (`searches` is a `BTreeMap`, so iteration already is).
    pub fn searches_in<'a>(
        &'a self,
        region: &'a str,
    ) -> impl Iterator<Item = (&'a String, &'a StoredSearch)> {
        self.searches
            .iter()
            .filter(move |(_, stored)| stored.region == region)
    }

    /// What the `clientToken` of a repeated start names in `region`: the search that
    /// token started, with its identifier — the only search a replay can be answered
    /// from.
    ///
    /// Scoped the way every other resolution in this crate is: the entry is held under
    /// the Region the request addressed ([`super::idempotency_key`]) and the search it
    /// names is resolved through [`Self::search_in`], so a token first carried by
    /// another Region's endpoint resolves to nothing. A search whose retention has
    /// elapsed resolves to nothing either, because the record and its token entry
    /// leave the store together.
    pub fn search_for_token(&self, region: &str, token: &str) -> Option<(&String, &StoredSearch)> {
        let id = self.search_tokens.get(&super::idempotency_key(region, token))?;
        let (id, stored) = self.searches.get_key_value(id)?;
        (stored.region == region).then_some((id, stored))
    }

    /// Drop every search whose documented [`SEARCH_RETENTION`] has elapsed, and every
    /// token entry naming a search the store no longer holds.
    ///
    /// Called from [`Self::materialise_due_transitions`], which runs at the top of
    /// every operation: the expiry is owed at the instant the retention runs out
    /// whether or not anybody asks, so materialising it is not a write a read decided
    /// on. Dropping the dangling token entries is what BOUNDS that index: every entry
    /// names a search in `searches`, which holds at most [`MAX_SEARCHES`] records, so
    /// the index cannot grow past that however many `clientToken`s a caller invents.
    pub fn expire_due_searches(&mut self, now: Instant) {
        self.searches
            .retain(|_, stored| stored.started + SEARCH_RETENTION > now);
        let searches = &self.searches;
        self.search_tokens
            .retain(|_, id| searches.contains_key(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every value the published catalog carries on a member whose values the model
    /// states is one of those values: the coverage class
    /// (`PartnerAvailabilitySearchResult$status`, documented in prose) and the
    /// installation unit (`EstimatedInstallationTimeUnit`, a modelled enum). Over the
    /// WHOLE catalog, so an entry added to it cannot publish a value no client can
    /// read.
    #[test]
    fn catalog_publishes_only_modelled_values() {
        for partner in &LAST_MILE_PARTNERS {
            assert!(
                COVERAGE_CLASSES.contains(&partner.coverage),
                "case {:?}: expected one of the documented coverage classes {COVERAGE_CLASSES:?}, got {:?}",
                partner.id,
                partner.coverage
            );
            assert!(
                crate::ops::types::ESTIMATED_INSTALLATION_TIME_UNIT_VALUES
                    .contains(&partner.installation_unit),
                "case {:?}: expected one of the modelled EstimatedInstallationTimeUnit values {:?}, got {:?}",
                partner.id,
                crate::ops::types::ESTIMATED_INSTALLATION_TIME_UNIT_VALUES,
                partner.installation_unit
            );
            assert!(
                (0.0..=100.0).contains(&partner.sla),
                "case {:?}: expected an sla inside the modelled range 0..=100, got {:?}",
                partner.id,
                partner.sla
            );
            assert!(
                partner.installation_min >= 1 && partner.installation_max >= partner.installation_min,
                "case {:?}: expected 1 <= min <= max for the installation estimate, got {}..{}",
                partner.id,
                partner.installation_min,
                partner.installation_max
            );
        }
    }

    /// No two catalog entries publish one identifier: a result names one partner, so
    /// an identifier a search reports has to name exactly one of them.
    #[test]
    fn catalog_identifiers_are_distinct() {
        let ids: std::collections::BTreeSet<&str> =
            LAST_MILE_PARTNERS.iter().map(|partner| partner.id).collect();
        assert_eq!(
            ids.len(),
            LAST_MILE_PARTNERS.len(),
            "case \"the whole catalog\": expected one entry per identifier, got {ids:?}"
        );
    }

    /// One address, spelled however a row spells it.
    fn address(street: &str, postal_code: &str, country: &str) -> Address {
        Address {
            street: street.to_string(),
            address_number: None,
            locality: "Ashburn".to_string(),
            region: "VA".to_string(),
            postal_code: postal_code.to_string(),
            country: country.to_string(),
        }
    }

    /// A search of `address`, narrowed by `bandwidth`, started at `started`.
    fn search(address: Address, bandwidth: Option<&str>, started: Instant) -> StoredSearch {
        StoredSearch {
            address: canonical_address(&address),
            bandwidth: bandwidth.map(ToString::to_string),
            region: "us-east-1".to_string(),
            created_at: SystemTime::UNIX_EPOCH,
            started,
        }
    }

    /// The standardisation the search runs on, over the ways a caller can spell one
    /// address: whitespace around and inside every member, the case of the two members
    /// that carry CODES, and the forms a member may not be left in (an all-whitespace
    /// value, which `@length(min: 1)` would refuse back).
    ///
    /// The rule is asserted on the OUTPUT's own properties — no leading or trailing
    /// whitespace, no run of internal whitespace, codes folded up, and every member
    /// still inside the length the model gives it — so a row is not a second copy of
    /// the implementation.
    #[test]
    fn canonical_address_standardises_every_member() {
        let rows: [(&str, Address); 6] = [
            ("already standardized", address("2121 Cooperative Way", "20147", "US")),
            ("padded", address("  2121 Cooperative Way  ", " 20147 ", " us ")),
            ("internal runs", address("2121\tCooperative   Way", "20147", "us")),
            ("lower-case codes", address("2121 Cooperative Way", "sw1a 2aa", "gb")),
            ("three-letter country", address("2121 Cooperative Way", "20147", "usa")),
            ("whitespace only", address("   ", "20147", "US")),
        ];
        for (case, sent) in rows {
            let canonical = canonical_address(&sent);
            for (member, value, max) in [
                ("street", canonical.street.as_str(), 256),
                ("locality", canonical.locality.as_str(), 128),
                ("region", canonical.region.as_str(), 128),
                ("postalCode", canonical.postal_code.as_str(), 32),
                ("country", canonical.country.as_str(), 3),
            ] {
                assert!(
                    !value.is_empty() && value.chars().count() <= max,
                    "case {case:?}: expected {member} to stay inside its modelled length 1..{max}, got {value:?}"
                );
            }
            // A member whose text carries something is normalised; one that carries
            // nothing but whitespace keeps what it came with, because the empty string
            // is outside the member's own bound.
            for (member, sent, value) in [
                ("street", sent.street.as_str(), canonical.street.as_str()),
                ("postalCode", sent.postal_code.as_str(), canonical.postal_code.as_str()),
                ("country", sent.country.as_str(), canonical.country.as_str()),
            ] {
                if sent.split_whitespace().next().is_some() {
                    assert_eq!(
                        value,
                        value.trim(),
                        "case {case:?}: expected {member} to carry no surrounding whitespace, got {value:?}"
                    );
                    assert!(
                        !value.contains("  ") && !value.contains('\t'),
                        "case {case:?}: expected {member} to collapse its internal whitespace, got {value:?}"
                    );
                }
            }
            assert_eq!(
                canonical.country,
                canonical.country.to_uppercase(),
                "case {case:?}: expected the country code folded up, got {:?}",
                canonical.country
            );
            assert_eq!(
                canonical.postal_code,
                canonical.postal_code.to_uppercase(),
                "case {case:?}: expected the postal code folded up, got {:?}",
                canonical.postal_code
            );
            // Standardising twice changes nothing: the form the search runs on is the
            // form a result reports, so it has to be a fixed point.
            assert!(
                address_eq(&canonical, &canonical_address(&canonical)),
                "case {case:?}: expected the standardized address to be a fixed point, got {canonical:?} then {:?}",
                canonical_address(&canonical)
            );
        }
    }

    /// One address, with every member spelled as a row spells it.
    fn full_address(
        street: &str,
        address_number: Option<&str>,
        locality: &str,
        region: &str,
        postal_code: &str,
        country: &str,
    ) -> Address {
        Address {
            street: street.to_string(),
            address_number: address_number.map(ToString::to_string),
            locality: locality.to_string(),
            region: region.to_string(),
            postal_code: postal_code.to_string(),
            country: country.to_string(),
        }
    }

    /// The standardisation never hands a member back outside the length its OWN model
    /// gives it: where the normalised form would leave that member's bounds, the member
    /// keeps the value it was sent.
    ///
    /// The rows differ along which member's bound the normalisation would cross and in
    /// which direction: the floor of `country` (`@length(min: 2, max: 3)`), which a
    /// three-character value whose text is one character crosses by collapsing; the
    /// floor of the `@length(min: 1)` members, crossed only by text that is nothing but
    /// whitespace; the floor of `addressNumber`, which the model sets at none, so its
    /// normalisation always applies; and the CEILING of a code member, crossed by a
    /// case folding that is not length-preserving. Rows the bounds leave alone are
    /// there too, so a row cannot pass by the rule simply never applying.
    #[test]
    fn canonical_address_keeps_every_member_inside_its_modelled_length() {
        // 32 characters, the ceiling of `postalCode`, each of which upper-cases to TWO
        // characters, and two of them for the ceiling of `country`.
        let wide_code = "ß".repeat(POSTAL_CODE_LENGTH.max);
        let short_code = "ß".repeat(COUNTRY_LENGTH.min);
        let rows: [(&str, Address, Address); 7] = [
            (
                "already standardized",
                full_address("2121 Cooperative Way", Some("2121"), "Ashburn", "VA", "20147", "US"),
                full_address("2121 Cooperative Way", Some("2121"), "Ashburn", "VA", "20147", "US"),
            ),
            (
                "padded, inside every floor",
                full_address("  2121 Cooperative Way ", Some(" 2121 "), " Ashburn ", " VA ", " 20147 ", " us"),
                full_address("2121 Cooperative Way", Some("2121"), "Ashburn", "VA", "20147", "US"),
            ),
            (
                "a country whose collapse would fall below its floor",
                full_address("2121 Cooperative Way", None, "Ashburn", "VA", "20147", " u "),
                full_address("2121 Cooperative Way", None, "Ashburn", "VA", "20147", " u "),
            ),
            (
                "the same, padded with other whitespace",
                full_address("2121 Cooperative Way", None, "Ashburn", "VA", "20147", "\tu\n"),
                full_address("2121 Cooperative Way", None, "Ashburn", "VA", "20147", "\tu\n"),
            ),
            (
                "free text that is nothing but whitespace",
                full_address("   ", Some("  "), " ", "\t", "  ", "US"),
                full_address("   ", Some(""), " ", "\t", "  ", "US"),
            ),
            (
                "a fold that would cross a code's ceiling",
                full_address("2121 Cooperative Way", None, "Ashburn", "VA", &wide_code, &short_code),
                full_address("2121 Cooperative Way", None, "Ashburn", "VA", &wide_code, &short_code),
            ),
            (
                "lower-case codes the fold leaves inside their bounds",
                full_address("10 Downing St", None, "London", "England", "sw1a 2aa", "gbr"),
                full_address("10 Downing St", None, "London", "England", "SW1A 2AA", "GBR"),
            ),
        ];
        for (case, sent, expected) in rows {
            let canonical = canonical_address(&sent);
            for (member, length, value, expected) in [
                ("street", STREET_LENGTH, &canonical.street, &expected.street),
                ("locality", LOCALITY_LENGTH, &canonical.locality, &expected.locality),
                ("region", REGION_LENGTH, &canonical.region, &expected.region),
                (
                    "postalCode",
                    POSTAL_CODE_LENGTH,
                    &canonical.postal_code,
                    &expected.postal_code,
                ),
                ("country", COUNTRY_LENGTH, &canonical.country, &expected.country),
            ] {
                assert!(
                    length.holds(value),
                    "case {case:?}: expected {member} inside its modelled length {}..{}, got {value:?} of {} characters",
                    length.min,
                    length.max,
                    value.chars().count()
                );
                assert_eq!(
                    value, expected,
                    "case {case:?}: expected {member} to standardize to {expected:?}, got {value:?}"
                );
            }
            let number = canonical.address_number.clone();
            if let Some(number) = number.as_deref() {
                assert!(
                    ADDRESS_NUMBER_LENGTH.holds(number),
                    "case {case:?}: expected addressNumber inside its modelled length {}..{}, got {number:?} of {} characters",
                    ADDRESS_NUMBER_LENGTH.min,
                    ADDRESS_NUMBER_LENGTH.max,
                    number.chars().count()
                );
            }
            assert_eq!(
                number, expected.address_number,
                "case {case:?}: expected addressNumber to standardize to {:?}, got {number:?}",
                expected.address_number
            );
            // The form the search runs on is the form both reporting operations report,
            // so standardising it again has to change nothing — a member kept as it was
            // sent included.
            assert!(
                address_eq(&canonical, &canonical_address(&canonical)),
                "case {case:?}: expected the standardized address to be a fixed point, got {canonical:?} then {:?}",
                canonical_address(&canonical)
            );
        }
    }

    /// The clock carries a search: it runs while any queried partner has yet to
    /// answer, reports the answers received SO FAR, and completes when every one of
    /// them has answered — with `updatedAt` naming the instant the last answer it holds
    /// arrived.
    ///
    /// Driven by the clock the functions take, at every leg of the progression and at
    /// the instant just before each one falls due, so nothing here waits on the host.
    #[test]
    fn a_search_runs_until_every_queried_partner_has_answered() {
        let started = Instant::now();
        let stored = search(address("2121 Cooperative Way", "20147", "US"), None, started);
        let completed = search_results(&stored, started + PARTNER_RESPONSE_SPAN * 16);
        for answered in 0..=LAST_MILE_PARTNERS.len() {
            let legs = u32::try_from(answered).expect("a small leg count");
            for (case, now) in [
                ("at the instant it falls due", started + PARTNER_RESPONSE_SPAN * legs),
                (
                    "just before the next one does",
                    started + PARTNER_RESPONSE_SPAN * (legs + 1) - Duration::from_millis(1),
                ),
            ] {
                let results = search_results(&stored, now);
                assert_eq!(
                    results.len(),
                    answered,
                    "case {answered} answered, {case:?}: expected that many results, got {results:?}"
                );
                let expected_status = if answered < LAST_MILE_PARTNERS.len() {
                    SEARCH_RUNNING_STATUS
                } else {
                    SEARCH_COMPLETE_STATUS
                };
                assert_eq!(
                    search_status(&stored, now),
                    expected_status,
                    "case {answered} answered, {case:?}: expected the search to report {expected_status}"
                );
                assert_eq!(
                    search_updated_at(&stored, now),
                    stored.created_at + PARTNER_RESPONSE_SPAN * legs,
                    "case {answered} answered, {case:?}: expected updatedAt to name the last answer's instant"
                );
                // What a running search reports is a PREFIX of what the completed one
                // does: an answer already received is never withdrawn or re-ordered.
                let reported: Vec<&String> = results.iter().map(|result| &result.partner_id).collect();
                let prefix: Vec<&String> = completed
                    .iter()
                    .take(results.len())
                    .map(|result| &result.partner_id)
                    .collect();
                assert_eq!(
                    reported, prefix,
                    "case {answered} answered, {case:?}: expected the answers so far to be a prefix of the completed set"
                );
            }
        }
        // The search is RUNNING at the instant it starts, with nothing answered yet:
        // the span the clock owes each answer is never zero, so a caller reading
        // straight back sees a search still waiting.
        assert_eq!(
            search_status(&stored, started),
            SEARCH_RUNNING_STATUS,
            "case \"the instant it started\": expected the search to be running"
        );
        assert!(
            search_results(&stored, started).is_empty(),
            "case \"the instant it started\": expected no answer yet, got {:?}",
            search_results(&stored, started)
        );
    }

    /// The near end of the window this emulator fixes for a transition its own clock
    /// owes, which is the window every chosen span in this crate names in its own doc
    /// ([`SEARCH_SETTLE_SPAN`], [`crate::state::PROVISIONING_SPAN`],
    /// [`crate::state::ACTIVATION_SPAN`]).
    const CLOCK_OWED_MIN: Duration = Duration::from_millis(250);

    /// The far end of that window.
    const CLOCK_OWED_MAX: Duration = Duration::from_millis(750);

    /// Every progression this crate's clock owes settles inside that window, the partner
    /// availability search included: a search really does report its terminal status by
    /// the instant its settle span falls due, and is still running just before.
    ///
    /// The rows are every span this crate CHOOSES and the progression each one carries a
    /// resource through — a connection's transient provisioning state, a new connection's
    /// two activation legs, and a search's one answer per queried partner — so a span
    /// that stepped outside the window, on its own or multiplied by the legs it is
    /// charged for, cannot pass unnoticed. Every instant here is supplied to the
    /// functions under test, so nothing waits on the host.
    #[test]
    fn every_clock_owed_progression_settles_inside_the_projects_window() {
        let partners = u32::try_from(LAST_MILE_PARTNERS.len()).expect("a small catalog");
        let rows: [(&str, Duration, Duration); 3] = [
            (
                "a connection's transient provisioning state",
                crate::state::PROVISIONING_SPAN,
                crate::state::PROVISIONING_SPAN,
            ),
            (
                "a new connection to its ready state",
                crate::state::ACTIVATION_SPAN,
                crate::state::ACTIVATION_SPAN * 2,
            ),
            (
                "a partner availability search to its terminal status",
                PARTNER_RESPONSE_SPAN,
                PARTNER_RESPONSE_SPAN * partners,
            ),
        ];
        for (case, leg, settle) in rows {
            assert!(
                !leg.is_zero(),
                "case {case:?}: expected one leg of the progression to be non-zero, so the \
                 transient state is observable"
            );
            assert!(
                settle >= CLOCK_OWED_MIN && settle <= CLOCK_OWED_MAX,
                "case {case:?}: expected the whole progression to settle inside \
                 {CLOCK_OWED_MIN:?}..={CLOCK_OWED_MAX:?}, got {settle:?} ({leg:?} a leg)"
            );
        }
        // The queried partners SHARE the search's settle span rather than taking one
        // each: every answer is in by the time it elapses, and the shares fill it but
        // for the rounding of one.
        let settle = PARTNER_RESPONSE_SPAN * partners;
        assert!(
            settle <= SEARCH_SETTLE_SPAN && settle + PARTNER_RESPONSE_SPAN > SEARCH_SETTLE_SPAN,
            "case \"the catalog's share of the settle\": expected {partners} answers to fill \
             {SEARCH_SETTLE_SPAN:?}, got {settle:?}"
        );
        let started = Instant::now();
        let stored = search(address("2121 Cooperative Way", "20147", "US"), None, started);
        for (case, now, expected) in [
            (
                "just before the last answer falls due",
                started + settle - Duration::from_millis(1),
                SEARCH_RUNNING_STATUS,
            ),
            (
                "at the instant it falls due",
                started + settle,
                SEARCH_COMPLETE_STATUS,
            ),
        ] {
            let status = search_status(&stored, now);
            assert_eq!(
                status, expected,
                "case {case:?}: expected the search to report {expected}, got {status}"
            );
        }
        let answered = search_results(&stored, started + settle);
        assert_eq!(
            answered.len(),
            LAST_MILE_PARTNERS.len(),
            "case \"at the instant it falls due\": expected every queried partner's answer, got {answered:?}"
        );
    }

    /// A partner answers for the address it was given: the coverage it publishes where
    /// its territory covers the address's country, and "cannot provide connectivity"
    /// where it does not — reporting, there, no bandwidth, no port type, no SLA and no
    /// installation estimate.
    ///
    /// The rows differ along the country the address names, including both ISO forms of
    /// one country, either case, and a country no published territory covers. Every
    /// queried partner answers whatever the country is, so the row asserts the
    /// COVERAGE, not which partners are present.
    #[test]
    fn a_partner_answers_for_the_country_the_address_names() {
        let settled = Instant::now() + PARTNER_RESPONSE_SPAN * 16;
        let rows = ["US", "usa", "GB", "gbr", "BR", "JP"];
        for country in rows {
            let stored = search(
                address("2121 Cooperative Way", "20147", country),
                None,
                Instant::now(),
            );
            let results = search_results(&stored, settled);
            assert_eq!(
                results.len(),
                LAST_MILE_PARTNERS.len(),
                "case {country:?}: expected every queried partner to answer, got {results:?}"
            );
            for (partner, result) in LAST_MILE_PARTNERS.iter().zip(&results) {
                let serves = partner.serves(&stored.address.country);
                let expected = if serves {
                    partner.coverage
                } else {
                    COVERAGE_NOT_AVAILABLE
                };
                assert_eq!(
                    result.status, expected,
                    "case {country:?} / {:?}: expected the published coverage for a served country and {COVERAGE_NOT_AVAILABLE} otherwise",
                    partner.id
                );
                assert_eq!(
                    result.available_bandwidths.is_empty(),
                    !serves,
                    "case {country:?} / {:?}: expected bandwidths exactly where the partner serves the country, got {:?}",
                    partner.id,
                    result.available_bandwidths
                );
                assert_eq!(
                    result.sla.is_some(),
                    serves,
                    "case {country:?} / {:?}: expected an SLA exactly where the partner serves the country",
                    partner.id
                );
                assert_eq!(
                    result.estimated_installation_time.is_some(),
                    serves,
                    "case {country:?} / {:?}: expected an installation estimate exactly where the partner serves the country",
                    partner.id
                );
                assert_eq!(
                    result.port_types.is_some(),
                    serves,
                    "case {country:?} / {:?}: expected port types exactly where the partner serves the country",
                    partner.id
                );
            }
        }
        // The two ISO forms of one country are one country, and two different
        // countries are not: the address decides the coverage, and spelling does not.
        let coverage = |country: &str| -> Vec<String> {
            search_results(
                &search(
                    address("2121 Cooperative Way", "20147", country),
                    None,
                    Instant::now(),
                ),
                settled,
            )
            .into_iter()
            .map(|result| result.status)
            .collect()
        };
        assert_eq!(
            coverage("US"),
            coverage("usa"),
            "case \"both ISO forms of one country\": expected one answer"
        );
        assert_ne!(
            coverage("US"),
            coverage("GB"),
            "case \"two countries\": expected the address to decide the coverage"
        );
    }

    /// `bandwidth` limits the results to the partners that offer it at the address, and
    /// narrows nothing else: it is the answers' set that shrinks, not any partner's
    /// reported offering.
    ///
    /// The rows span a bandwidth every partner offers, ones only some offer, and one no
    /// partner offers, with the expectation computed from the UNNARROWED answers rather
    /// than restated.
    #[test]
    fn the_bandwidth_narrows_the_answers_to_the_partners_that_offer_it() {
        let settled = Instant::now() + PARTNER_RESPONSE_SPAN * 16;
        let searched = address("2121 Cooperative Way", "20147", "US");
        let unnarrowed = search_results(&search(searched.clone(), None, Instant::now()), settled);
        let offered: std::collections::BTreeSet<String> = unnarrowed
            .iter()
            .flat_map(|result| result.available_bandwidths.clone())
            .collect();
        let rows: Vec<String> = offered
            .iter()
            .cloned()
            .chain(["40Gbps".to_string()])
            .collect();
        for bandwidth in rows {
            let narrowed = search_results(
                &search(searched.clone(), Some(&bandwidth), Instant::now()),
                settled,
            );
            let expected: Vec<&PartnerAvailabilitySearchResult> = unnarrowed
                .iter()
                .filter(|result| result.available_bandwidths.contains(&bandwidth))
                .collect();
            assert_eq!(
                narrowed.len(),
                expected.len(),
                "case {bandwidth:?}: expected the partners that offer it, got {narrowed:?}"
            );
            for (answered, wanted) in narrowed.iter().zip(expected) {
                assert_eq!(
                    answered.partner_id, wanted.partner_id,
                    "case {bandwidth:?}: expected the narrowed answers in the order the unnarrowed ones arrive"
                );
                assert_eq!(
                    answered.available_bandwidths, wanted.available_bandwidths,
                    "case {bandwidth:?} / {:?}: expected the narrowing to leave the partner's offering alone",
                    answered.partner_id
                );
            }
        }
    }
}
