// SPDX-License-Identifier: CC0-1.0

//! The opaque handles this service hands a client and reads back: the pagination cursors a
//! listing continues at, and the shard iterator a reader of a shard holds.
//!
//! One concern, one file: every one of these handles is minted the same way — a payload the
//! service wrote, sealed with a digest of it ([`seal_token`], [`unseal_token`]) so a handle a
//! caller altered or built itself fails to verify instead of decoding as a cursor into another
//! page — and every one of them is read back against the listing or the shard it was minted
//! for, inside the lifetime it was minted with. The records those handles address live beside
//! this file in [`super`]; what lives here is the handle grammar alone.

use super::*;

/// How many bytes of the digest a sealed handle carries beside its payload. Eight is enough
/// that altering a handle's bytes is not read as another handle, and keeps the hex form
/// short.
pub(super) const TOKEN_DIGEST_BYTES: usize = 8;

/// The opaque wire form of `payload`: its bytes with a digest of them appended, hex encoded.
///
/// The digest is what makes a handle VERIFIABLE. A client passes back the handle it was
/// handed rather than constructing one, so a string whose bytes have been altered —
/// corrupted in transit, truncated, or built by the caller — has to fail to verify instead
/// of decoding as a cursor into some other page. Nothing here authenticates anything; the
/// digest only tells an altered handle apart from one this service minted.
pub(super) fn seal_token(payload: &str) -> String {
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(payload.as_bytes());
    let mut sealed = payload.as_bytes().to_vec();
    sealed.extend_from_slice(&digest[..TOKEN_DIGEST_BYTES]);
    ::hex::encode(sealed)
}

/// The payload `token` seals, or `None` when `token` is not a handle this service minted: it
/// is not the hex of a sealed byte string, the digest it carries does not verify those bytes,
/// or the bytes are not text.
pub(super) fn unseal_token(token: &str) -> Option<String> {
    let sealed = ::hex::decode(token).ok()?;
    let split = sealed.len().checked_sub(TOKEN_DIGEST_BYTES)?;
    let (payload, carried) = sealed.split_at(split);
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(payload);
    if digest[..TOKEN_DIGEST_BYTES] != *carried {
        return None;
    }
    String::from_utf8(payload.to_vec()).ok()
}

/// Why a `NextToken` a request carries names no page of the listing it was handed to.
///
/// The two are DISJOINT, and the modelled refusals they map to are too: a token that does not
/// decode and verify is not one this service ever issued, so it is a malformed request
/// parameter, refused under the input-validation class the listing models for one
/// (`ValidationException` where the operation binds it, otherwise the generic
/// `InvalidArgumentException` for a parameter that "can't be used"), while a token that
/// decodes and verifies but whose mint instant is past the cursor lifetime is the one
/// `ExpiredNextTokenException` publishes ("The pagination token passed to the operation is
/// expired"). Deciding the first before the second is what keeps a corrupt cursor from being
/// reported as a stale one — the two carry opposite advice to a paginating client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextTokenRefusal {
    /// Not a token this service issued for this listing: it does not decode, its digest does
    /// not verify it, it is tagged for another listing, or it names another region.
    NotIssued,
    /// A token this service issued whose lifetime has elapsed ([`PAGE_TOKEN_TTL`]), carrying
    /// the instant it was minted at — the instant it lapsed is that one plus the lifetime, and
    /// the refusal names it ([`next_token_expired_message`]).
    Expired {
        /// When the page that handed this token out was served, in milliseconds since the
        /// epoch.
        issued_at_millis: u128,
    },
}

/// How a listing refuses a `NextToken` that is not one it issued: the sentence Kinesis
/// answers for that error class, whose text is fixed — the token itself is opaque, so there
/// is no part of it a refusal could name.
pub const INVALID_NEXT_TOKEN_MESSAGE: &str = "Invalid NextToken.";

/// Which listing of ONE stream's members a cursor belongs to, which is what it is tagged
/// with: a string this service never issued, and one minted for ANOTHER listing, both name
/// no page of the listing being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StreamListing {
    /// `ListShards`, whose cursor names the shard its next page starts at.
    Shards,
    /// `ListStreamConsumers`, whose cursor names the consumer its next page starts at.
    Consumers,
}

impl StreamListing {
    /// The tag this listing's cursors carry.
    pub(super) const fn tag(self) -> &'static str {
        match self {
            Self::Shards => "listShards",
            Self::Consumers => "listStreamConsumers",
        }
    }
}

/// The wire form of a cursor into one stream's members: the listing it was minted for, the
/// instant it was minted, the instant the stream was created, the member the next page
/// starts at, and the stream's ARN.
///
/// Opaque (hex of a sealed byte string, [`seal_token`]) because the model gives `NextToken`
/// no structure: a client passes back what it was handed rather than constructing one. Two
/// hex characters per byte keeps it far inside the modelled length 1..1048576.
pub(super) fn encode_stream_page(
    listing: StreamListing,
    issued_at_millis: u128,
    stream_created_at_millis: u128,
    next_name: &str,
    stream_arn: &str,
) -> String {
    seal_token(&format!(
        "{}:{issued_at_millis}:{stream_created_at_millis}:{next_name}:{stream_arn}",
        listing.tag()
    ))
}

/// What `token` carries for `listing` — the instant it was minted, the instant the stream
/// was created, the member the next page starts at and the stream's ARN — or `None` when it
/// is not one this service issued for that listing.
pub(super) fn decode_stream_page(
    listing: StreamListing,
    token: &str,
) -> Option<(u128, u128, String, String)> {
    let decoded = unseal_token(token)?;
    // The ARN carries colons of its own, so it is the LAST field: the tag, the two
    // instants and the member's name (whose `@pattern` admits no colon) are taken first.
    let mut fields = decoded.splitn(5, ':');
    if fields.next()? != listing.tag() {
        return None;
    }
    let issued_at_millis = fields.next()?.parse().ok()?;
    let stream_created_at_millis = fields.next()?.parse().ok()?;
    let next_name = fields.next()?.to_string();
    let stream_arn = fields.next()?.to_string();
    if next_name.is_empty() || stream_arn.is_empty() {
        return None;
    }
    Some((
        issued_at_millis,
        stream_created_at_millis,
        next_name,
        stream_arn,
    ))
}

/// Milliseconds since the epoch at `at`, which is how an instant travels inside a
/// pagination token.
pub fn epoch_millis(at: SystemTime) -> u128 {
    at.duration_since(UNIX_EPOCH)
        .map(|since| since.as_millis())
        .unwrap_or(0)
}

/// Where a truncated `ListShards` page continues, which stream's shards it continues, and
/// when the page that handed the token out was served.
///
/// The token "unambiguously identifies the stream" (`ListShardsInput$NextToken`), so it
/// carries the stream's ARN AND the instant that stream was created — a name a delete
/// released and a later create took again is another stream, and the pair names only one of
/// them — beside the shard the next page starts at; and it expires, so it carries the
/// instant it was minted. All of it travels INSIDE the token: a read mints one without
/// writing anything a later caller could see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShardPageToken {
    /// The ARN of the stream whose shards are being listed.
    pub stream_arn: String,
    /// When that stream was created, in milliseconds since the epoch.
    pub stream_created_at_millis: u128,
    /// The id of the first shard the page did NOT return, which the next page starts at.
    pub next_shard_id: String,
    /// When the page that handed this token out was served, in milliseconds since the
    /// epoch.
    pub issued_at_millis: u128,
}

impl ShardPageToken {
    /// The token that resumes at `next_shard_id` for the stream `stream_arn` created at
    /// `stream_created_at`, minted at `issued_at`.
    pub fn new(
        stream_arn: &str,
        stream_created_at: SystemTime,
        next_shard_id: &str,
        issued_at: SystemTime,
    ) -> Self {
        Self {
            stream_arn: stream_arn.to_string(),
            stream_created_at_millis: epoch_millis(stream_created_at),
            next_shard_id: next_shard_id.to_string(),
            issued_at_millis: epoch_millis(issued_at),
        }
    }

    /// This token as the opaque `NextToken` a client is handed
    /// ([`encode_stream_page`]).
    pub fn encode(&self) -> String {
        encode_stream_page(
            StreamListing::Shards,
            self.issued_at_millis,
            self.stream_created_at_millis,
            &self.next_shard_id,
            &self.stream_arn,
        )
    }

    /// The token `token` carries, or `None` when it is not one this service issued.
    pub fn decode(token: &str) -> Option<Self> {
        let (issued_at_millis, stream_created_at_millis, next_shard_id, stream_arn) =
            decode_stream_page(StreamListing::Shards, token)?;
        Some(Self {
            stream_arn,
            stream_created_at_millis,
            next_shard_id,
            issued_at_millis,
        })
    }

    /// Whether the token names `stream`: the same ARN, created at the same instant.
    pub fn names(&self, stream: &Stream) -> bool {
        self.stream_arn == stream.arn
            && self.stream_created_at_millis == epoch_millis(stream.created_at)
    }

    /// Whether the token is past its lifetime at `now` ([`LIST_SHARDS_TOKEN_TTL`]).
    ///
    /// A mint instant no clock of this emulator could have produced — one that cannot be
    /// represented, or one still in the future — names no page either, so it counts as past
    /// its lifetime rather than reaching the store.
    pub fn is_expired(&self, now: SystemTime) -> bool {
        is_past_token_lifetime(self.issued_at_millis, now)
    }

    /// Where `token` resumes this listing at `now`, or why it names no page.
    ///
    /// Decode and verification come FIRST, so the two refusals stay disjoint: see
    /// [`NextTokenRefusal`].
    pub fn resume(token: &str, now: SystemTime) -> Result<Self, NextTokenRefusal> {
        let decoded = Self::decode(token).ok_or(NextTokenRefusal::NotIssued)?;
        if decoded.is_expired(now) {
            return Err(NextTokenRefusal::Expired {
                issued_at_millis: decoded.issued_at_millis,
            });
        }
        Ok(decoded)
    }
}

/// Where a truncated `ListStreamConsumers` page continues, which stream's consumers it
/// continues, and when the page that handed the token out was served.
///
/// The token "unambiguously identifies the stream" (`ListStreamConsumersInput$NextToken`),
/// so it carries the stream's ARN AND the instant that stream was created — a name a delete
/// released and a later create took again is another stream, and the pair names only one of
/// them — beside the consumer the next page starts at; and it expires, so it carries the
/// instant it was minted. All of it travels INSIDE the token: a read mints one without
/// writing anything a later caller could see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerPageToken {
    /// The ARN of the stream whose consumers are being listed.
    pub stream_arn: String,
    /// When that stream was created, in milliseconds since the epoch.
    pub stream_created_at_millis: u128,
    /// The name of the first consumer the page did NOT return, which the next page starts
    /// at.
    pub next_consumer_name: String,
    /// When the page that handed this token out was served, in milliseconds since the
    /// epoch.
    pub issued_at_millis: u128,
}

impl ConsumerPageToken {
    /// The token that resumes at `next_consumer_name` for the stream `stream_arn` created
    /// at `stream_created_at`, minted at `issued_at`.
    pub fn new(
        stream_arn: &str,
        stream_created_at: SystemTime,
        next_consumer_name: &str,
        issued_at: SystemTime,
    ) -> Self {
        Self {
            stream_arn: stream_arn.to_string(),
            stream_created_at_millis: epoch_millis(stream_created_at),
            next_consumer_name: next_consumer_name.to_string(),
            issued_at_millis: epoch_millis(issued_at),
        }
    }

    /// This token as the opaque `NextToken` a client is handed
    /// ([`encode_stream_page`]).
    pub fn encode(&self) -> String {
        encode_stream_page(
            StreamListing::Consumers,
            self.issued_at_millis,
            self.stream_created_at_millis,
            &self.next_consumer_name,
            &self.stream_arn,
        )
    }

    /// The token `token` carries, or `None` when it is not one this service issued for this
    /// listing.
    pub fn decode(token: &str) -> Option<Self> {
        let (issued_at_millis, stream_created_at_millis, next_consumer_name, stream_arn) =
            decode_stream_page(StreamListing::Consumers, token)?;
        Some(Self {
            stream_arn,
            stream_created_at_millis,
            next_consumer_name,
            issued_at_millis,
        })
    }

    /// Whether the token names `stream`: the same ARN, created at the same instant.
    pub fn names(&self, stream: &Stream) -> bool {
        self.stream_arn == stream.arn
            && self.stream_created_at_millis == epoch_millis(stream.created_at)
    }

    /// Whether the token is past its lifetime at `now` ([`PAGE_TOKEN_TTL`]).
    ///
    /// A mint instant no clock of this emulator could have produced — one that cannot be
    /// represented, or one still in the future — names no page either, so it counts as past
    /// its lifetime rather than reaching the store.
    pub fn is_expired(&self, now: SystemTime) -> bool {
        is_past_token_lifetime(self.issued_at_millis, now)
    }

    /// Where `token` resumes this listing at `now`, or why it names no page.
    ///
    /// Decode and verification come FIRST, so the two refusals stay disjoint: see
    /// [`NextTokenRefusal`].
    pub fn resume(token: &str, now: SystemTime) -> Result<Self, NextTokenRefusal> {
        let decoded = Self::decode(token).ok_or(NextTokenRefusal::NotIssued)?;
        if decoded.is_expired(now) {
            return Err(NextTokenRefusal::Expired {
                issued_at_millis: decoded.issued_at_millis,
            });
        }
        Ok(decoded)
    }
}

/// Which listing a regional cursor belongs to, which is what it is tagged with: a string
/// this service never issued, and one minted for ANOTHER listing, both name no page of the
/// listing being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionalListing {
    /// `ListStreams`, whose cursor names the stream its next page starts at.
    Streams,
    /// `ListChannels`, whose cursor names the channel its next page starts at.
    Channels,
    /// `ListQueues`, whose cursor names the queue its next page starts at.
    Queues,
}

impl RegionalListing {
    /// The tag this listing's cursors carry.
    pub(super) const fn tag(self) -> &'static str {
        match self {
            Self::Streams => "listStreams",
            Self::Channels => "listChannels",
            Self::Queues => "listQueues",
        }
    }
}

/// Where a truncated page of a regional listing continues, and whose resources it continues.
///
/// Both `ListStreams` and `ListChannels` page a set of resources that a name unique inside
/// one region addresses, so ONE cursor serves them: the listing it was minted for, the
/// region the page was served for, the resource the next page starts at, and the instant it
/// was minted, since it expires. All of it travels INSIDE the token: a read mints one
/// without writing anything a later caller could see. `ListQueues` pages the same way, and so
/// reads the same cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionalPageToken {
    /// The listing this cursor was minted for.
    pub listing: RegionalListing,
    /// The region whose resources are being listed.
    pub region: String,
    /// The name of the first resource the page did NOT return, which the next page starts
    /// at.
    pub next_name: String,
    /// When the page that handed this token out was served, in milliseconds since the
    /// epoch.
    pub issued_at_millis: u128,
}

impl RegionalPageToken {
    /// The token that resumes `listing` over `region` at `next_name`, minted at `issued_at`.
    pub fn new(
        listing: RegionalListing,
        region: &str,
        next_name: &str,
        issued_at: SystemTime,
    ) -> Self {
        Self {
            listing,
            region: region.to_string(),
            next_name: next_name.to_string(),
            issued_at_millis: epoch_millis(issued_at),
        }
    }

    /// This token as the opaque `NextToken` a client is handed.
    ///
    /// Opaque (hex of a sealed byte string, [`seal_token`]) because the model gives
    /// `NextToken` no structure: a client passes back what it was handed rather than
    /// constructing one. Two hex characters per byte keeps it far inside the modelled length
    /// 1..1048576.
    pub fn encode(&self) -> String {
        seal_token(&format!(
            "{}:{}:{}:{}",
            self.listing.tag(),
            self.issued_at_millis,
            self.region,
            self.next_name
        ))
    }

    /// The token `token` carries for `listing`, or `None` when it is not one this service
    /// issued for that listing.
    pub fn decode(listing: RegionalListing, token: &str) -> Option<Self> {
        let decoded = unseal_token(token)?;
        let mut fields = decoded.splitn(4, ':');
        if fields.next()? != listing.tag() {
            return None;
        }
        let issued_at_millis = fields.next()?.parse().ok()?;
        let region = fields.next()?.to_string();
        let next_name = fields.next()?.to_string();
        if region.is_empty() || next_name.is_empty() {
            return None;
        }
        Some(Self {
            listing,
            region,
            next_name,
            issued_at_millis,
        })
    }

    /// Whether the token is past its lifetime at `now` ([`PAGE_TOKEN_TTL`]).
    ///
    /// A mint instant no clock of this emulator could have produced — one that cannot be
    /// represented, or one still in the future — names no page either, so it counts as past
    /// its lifetime rather than reaching the store.
    pub fn is_expired(&self, now: SystemTime) -> bool {
        is_past_token_lifetime(self.issued_at_millis, now)
    }

    /// Where `token` resumes `listing` over `region` at `now`, or why it names no page.
    ///
    /// Decode and verification come FIRST, so the two refusals stay disjoint: see
    /// [`NextTokenRefusal`]. A cursor whose region is not the one the request was signed for
    /// resumes another region's listing, so it is not a token THIS listing issued either.
    pub fn resume(
        listing: RegionalListing,
        region: &str,
        token: &str,
        now: SystemTime,
    ) -> Result<Self, NextTokenRefusal> {
        let decoded = Self::decode(listing, token).ok_or(NextTokenRefusal::NotIssued)?;
        if decoded.region != region {
            return Err(NextTokenRefusal::NotIssued);
        }
        if decoded.is_expired(now) {
            return Err(NextTokenRefusal::Expired {
                issued_at_millis: decoded.issued_at_millis,
            });
        }
        Ok(decoded)
    }
}

/// Whether a pagination token minted at `issued_at_millis` is past [`PAGE_TOKEN_TTL`] at
/// `now`, which is the ONE lifetime rule every cursor of this service is judged by.
pub(super) fn is_past_token_lifetime(issued_at_millis: u128, now: SystemTime) -> bool {
    let millis = u64::try_from(issued_at_millis).unwrap_or(u64::MAX);
    let Some(issued_at) = UNIX_EPOCH.checked_add(Duration::from_millis(millis)) else {
        return true;
    };
    match now.duration_since(issued_at) {
        Ok(age) => age > PAGE_TOKEN_TTL,
        // Minted after the instant it is being used at, which no page of this emulator
        // ever is.
        Err(_) => true,
    }
}

/// What a shard iterator is tagged with, so a string the service never issued is refused
/// rather than read as a position in a shard.
pub(super) const SHARD_ITERATOR_TAG: &str = "shardIterator";

/// How long a shard iterator stays usable: "A shard iterator expires 5 minutes after it is
/// returned to the requester" (`GetShardIterator`).
pub const SHARD_ITERATOR_TTL: Duration = Duration::from_secs(300);

/// Where in a shard a reader starts, which is what a shard iterator names.
///
/// The five positions are the `ShardIteratorType` values the model declares
/// (`smithy_query(query="shape",shape="ShardIteratorType")`), reduced to what a reader
/// needs to resolve a position: a sequence number, an instant, or one of the two ends of
/// the shard's retained data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShardPosition {
    /// `TRIM_HORIZON` — "the last untrimmed record in the shard in the system, which is the
    /// oldest data record in the shard".
    TrimHorizon,
    /// `LATEST` — "just after the most recent record in the shard, so that you always read
    /// the most recent data in the shard", PINNED when the iterator is handed out: a shard
    /// that already held records is pinned to the newest of them
    /// ([`Self::AfterSequenceNumber`]), so this position is only ever carried by an
    /// iterator issued for a shard that held NONE — and every record such a shard holds
    /// when it is read arrived after the iterator was issued.
    Latest,
    /// `AT_SEQUENCE_NUMBER` — "the position denoted by a specific sequence number".
    AtSequenceNumber(String),
    /// `AFTER_SEQUENCE_NUMBER` — "right after the position denoted by a specific sequence
    /// number".
    AfterSequenceNumber(String),
    /// `AT_TIMESTAMP` — "the position denoted by a specific time stamp", in milliseconds
    /// since the epoch, as `GetShardIteratorInput$Timestamp` documents ("A time stamp is the
    /// Unix epoch date with precision in milliseconds").
    AtTimestamp(u128),
}

impl ShardPosition {
    /// How the position travels inside an iterator: the `ShardIteratorType` that names it
    /// and, for the three types that take one, the value the request supplied.
    pub(super) fn encoded(&self) -> String {
        match self {
            Self::TrimHorizon => SHARD_ITERATOR_TYPE_TRIM_HORIZON.to_string(),
            Self::Latest => SHARD_ITERATOR_TYPE_LATEST.to_string(),
            Self::AtSequenceNumber(sequence_number) => {
                format!("{SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER}={sequence_number}")
            }
            Self::AfterSequenceNumber(sequence_number) => {
                format!("{SHARD_ITERATOR_TYPE_AFTER_SEQUENCE_NUMBER}={sequence_number}")
            }
            Self::AtTimestamp(millis) => {
                format!("{SHARD_ITERATOR_TYPE_AT_TIMESTAMP}={millis}")
            }
        }
    }

    /// The position `encoded` carries, or `None` for a field no [`Self::encoded`] produces.
    pub(super) fn decoded(encoded: &str) -> Option<Self> {
        let (iterator_type, value) = match encoded.split_once('=') {
            Some((iterator_type, value)) => (iterator_type, Some(value)),
            None => (encoded, None),
        };
        match (iterator_type, value) {
            (SHARD_ITERATOR_TYPE_TRIM_HORIZON, None) => Some(Self::TrimHorizon),
            (SHARD_ITERATOR_TYPE_LATEST, None) => Some(Self::Latest),
            (SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER, Some(value)) => {
                (!value.is_empty()).then(|| Self::AtSequenceNumber(value.to_string()))
            }
            (SHARD_ITERATOR_TYPE_AFTER_SEQUENCE_NUMBER, Some(value)) => {
                (!value.is_empty()).then(|| Self::AfterSequenceNumber(value.to_string()))
            }
            (SHARD_ITERATOR_TYPE_AT_TIMESTAMP, Some(value)) => {
                value.parse().ok().map(Self::AtTimestamp)
            }
            _ => None,
        }
    }
}

/// The `ShardIteratorType` values the model declares
/// (`smithy_query(query="shape",shape="ShardIteratorType")`). Each names one
/// [`ShardPosition`], and the three that take a value are the ones whose documentation says
/// which member supplies it.
pub const SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER: &str = "AT_SEQUENCE_NUMBER";
/// See [`SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER`].
pub const SHARD_ITERATOR_TYPE_AFTER_SEQUENCE_NUMBER: &str = "AFTER_SEQUENCE_NUMBER";
/// See [`SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER`].
pub const SHARD_ITERATOR_TYPE_AT_TIMESTAMP: &str = "AT_TIMESTAMP";
/// See [`SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER`].
pub const SHARD_ITERATOR_TYPE_TRIM_HORIZON: &str = "TRIM_HORIZON";
/// See [`SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER`].
pub const SHARD_ITERATOR_TYPE_LATEST: &str = "LATEST";

/// Which shard of which stream a reader is positioned in, where in it, and when the
/// iterator was handed out.
///
/// "A shard iterator specifies the shard position from which to start reading data records
/// sequentially" (`GetShardIterator`), and the position is all a later `GetRecords` needs,
/// so every part of it travels INSIDE the iterator: handing one out writes nothing a later
/// caller could see. The stream's ARN and creation instant are both carried, so a name a
/// delete released and a later create took again is not read with the earlier stream's
/// iterator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShardIteratorToken {
    /// The ARN of the stream the shard belongs to.
    pub stream_arn: String,
    /// When that stream was created, in milliseconds since the epoch.
    pub stream_created_at_millis: u128,
    /// The id of the shard being read.
    pub shard_id: String,
    /// Where in the shard the reader starts.
    pub position: ShardPosition,
    /// When the iterator was handed out, in milliseconds since the epoch.
    pub issued_at_millis: u128,
}

impl ShardIteratorToken {
    /// The iterator that starts at `position` in `shard_id` of `stream`, handed out at
    /// `issued_at`.
    pub fn new(
        stream: &Stream,
        shard_id: &str,
        position: ShardPosition,
        issued_at: SystemTime,
    ) -> Self {
        Self {
            stream_arn: stream.arn.clone(),
            stream_created_at_millis: epoch_millis(stream.created_at),
            shard_id: shard_id.to_string(),
            position,
            issued_at_millis: epoch_millis(issued_at),
        }
    }

    /// This iterator as the opaque `ShardIterator` a client is handed.
    ///
    /// Opaque (hex of a tagged byte string) because the model gives `ShardIterator` no
    /// structure: a client passes back what it was handed rather than constructing one. Two
    /// hex characters per byte keeps a stream ARN, a shard id and a position inside the
    /// modelled length 1..512.
    pub fn encode(&self) -> String {
        hex::encode(format!(
            "{SHARD_ITERATOR_TAG}:{}:{}:{}:{}:{}",
            self.issued_at_millis,
            self.stream_created_at_millis,
            self.shard_id,
            self.position.encoded(),
            self.stream_arn
        ))
    }

    /// The iterator `iterator` carries, or `None` when it is not one this service issued.
    pub fn decode(iterator: &str) -> Option<Self> {
        let decoded = String::from_utf8(hex::decode(iterator).ok()?).ok()?;
        // The ARN carries colons of its own, so it is the LAST field: the tag, the two
        // instants, the shard id (whose `@pattern` admits no colon) and the position (whose
        // own fields carry none) are taken first.
        let mut fields = decoded.splitn(6, ':');
        if fields.next()? != SHARD_ITERATOR_TAG {
            return None;
        }
        let issued_at_millis = fields.next()?.parse().ok()?;
        let stream_created_at_millis = fields.next()?.parse().ok()?;
        let shard_id = fields.next()?.to_string();
        let position = ShardPosition::decoded(fields.next()?)?;
        let stream_arn = fields.next()?.to_string();
        if shard_id.is_empty() || stream_arn.is_empty() {
            return None;
        }
        Some(Self {
            stream_arn,
            stream_created_at_millis,
            shard_id,
            position,
            issued_at_millis,
        })
    }

    /// Whether the iterator names `stream`: the same ARN, created at the same instant.
    pub fn names(&self, stream: &Stream) -> bool {
        self.stream_arn == stream.arn
            && self.stream_created_at_millis == epoch_millis(stream.created_at)
    }

    /// Whether the iterator is past its lifetime at `now` ([`SHARD_ITERATOR_TTL`]).
    ///
    /// A mint instant no clock of this emulator could have produced — one that cannot be
    /// represented, or one still in the future — names no position either, so it counts as
    /// past its lifetime rather than reaching the store.
    pub fn is_expired(&self, now: SystemTime) -> bool {
        let millis = u64::try_from(self.issued_at_millis).unwrap_or(u64::MAX);
        let Some(issued_at) = UNIX_EPOCH.checked_add(Duration::from_millis(millis)) else {
            return true;
        };
        match now.duration_since(issued_at) {
            Ok(age) => age > SHARD_ITERATOR_TTL,
            // Handed out after the instant it is being used at, which no iterator of this
            // emulator ever is.
            Err(_) => true,
        }
    }
}
