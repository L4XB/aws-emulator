// SPDX-License-Identifier: CC0-1.0

//! What a resource's TAG SET may be, and the refusal a set S3 does not hold earns.
//!
//! One place for the rule every tag set of this service is judged by — a bucket's, an
//! object's, and a set arriving as the URL-encoded `x-amz-tagging` header — and for the error
//! document each restriction is reported in: the code, the sentence, and the tag the refusal
//! is about. The limits each resource publishes ([`super::TagSetLimits`] and the two sets of
//! them) and the character class a tag's text is drawn from live beside the state they bound,
//! in this module's parent.

use super::*;

/// Which published restriction a tag set breaks.
///
/// Each variant is one of the published restrictions on a tag set, or the key-uniqueness
/// the set itself has. AWS answers every one of them with `InvalidTag`, which this
/// service's model does not declare as a shape
/// (`smithy_query(query="operation",operation="PutBucketTagging")` and the same query for
/// `PutObjectTagging` both report `errors: []`), so the caller renders it through the
/// framework's refusal channel — never as a success and never as a 501.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagSetRejectionCause {
    /// The tag set carries more tags than its resource's [`TagSetLimits::max_tags`].
    TooManyTags { count: usize },
    /// A tag carries an EMPTY key. `Tag$Key` targets `ObjectKey`, `length {min 1}`
    /// (`smithy_query(query="shape",shape="Tag")`), so the modelled `Tagging` container
    /// can never carry one — but a tag set that arrives as the URL-encoded
    /// `x-amz-tagging` header is not a modelled `Tag` list, so this is where such a pair
    /// is caught (see [`tag_set_from_header`]).
    EmptyKey,
    /// A key is longer than [`MAX_TAG_KEY_CHARS`] ([`tag_text_length`] counts it).
    KeyTooLong { chars: usize },
    /// A value is longer than [`MAX_TAG_VALUE_CHARS`] ([`tag_text_length`] counts it).
    ValueTooLong { key: String, chars: usize },
    /// Two tags in one set name the same key, so the set is not a key/value mapping.
    DuplicateKey { key: String },
    /// A key begins with the prefix AWS keeps for the tags it generates itself, spelled as
    /// that prefix is published ([`RESERVED_TAG_KEY_PREFIX`]): the key names a SYSTEM tag,
    /// which a caller may therefore not write.
    ReservedKeyPrefix { key: String },
    /// A key begins with that prefix in another CASE: the namespace is reserved whatever case
    /// a key spells it in ([`names_a_reserved_tag_key`]), and such a key is not even the
    /// spelling a system tag of it would carry — so what it breaks is the spelling rule rather
    /// than the reservation on writing AWS's own tags, and the sentence states that rule
    /// ([`MIS_CASED_RESERVED_TAG_KEY_MESSAGE`]).
    MisCasedReservedKeyPrefix { key: String },
    /// A key or a value carries a character outside the published class every tag set
    /// shares ([`tag_text_is_allowed`]).
    DisallowedCharacter {
        /// Which half of the tag carries it ([`TAG_KEY_FIELD`], [`TAG_VALUE_FIELD`]).
        field: &'static str,
        /// The character the published class does not allow.
        character: char,
    },
}

/// Why a tag set cannot be stored on a resource: the restriction it breaks, the limits it
/// was judged against — so the refusal names the resource and the bound — and the TAG the
/// refusal is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagSetRejection {
    /// The limits the set was judged against.
    pub limits: TagSetLimits,
    /// The restriction it breaks.
    pub cause: TagSetRejectionCause,
    /// The tag the restriction refused, or `None` for a restriction on the SET rather than
    /// on one of its tags.
    ///
    /// What the error document names the refusal by ([`TagSetRejection::tag_key`] and
    /// [`TagSetRejection::tag_value`] read it), because every sentence S3 states for a tag
    /// is fixed text that names no tag: the envelope is the only place a refused set says
    /// WHICH of its tags the caller must change.
    pub tag: Option<ResourceTag>,
}

impl std::fmt::Display for TagSetRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let TagSetLimits {
            too_many_tags_message,
            reserved_key_prefix_message,
            ..
        } = self.limits;
        match &self.cause {
            // The sentence this resource's tagging path states for a set past its published
            // maximum: fixed text naming the bound the set was judged against, never the
            // count the request carried.
            TagSetRejectionCause::TooManyTags { .. } => {
                write!(f, "{too_many_tags_message}")
            }
            TagSetRejectionCause::EmptyKey | TagSetRejectionCause::KeyTooLong { .. } => {
                write!(f, "{INVALID_TAG_KEY_MESSAGE}")
            }
            TagSetRejectionCause::ValueTooLong { .. } => {
                write!(f, "{INVALID_TAG_VALUE_MESSAGE}")
            }
            // Which half of the tag carried the character is what decides which of the two
            // sentences S3 states; the character itself is not in either of them.
            TagSetRejectionCause::DisallowedCharacter { field, .. } => {
                let message = if *field == TAG_KEY_FIELD {
                    INVALID_TAG_KEY_MESSAGE
                } else {
                    INVALID_TAG_VALUE_MESSAGE
                };
                write!(f, "{message}")
            }
            TagSetRejectionCause::DuplicateKey { .. } => {
                write!(f, "Cannot provide multiple Tags with the same key")
            }
            // The sentence this resource's tagging path states for the reservation, which
            // is fixed text: the key that carried the prefix is a variable part of the
            // ENVELOPE ([`TagSetRejection::tag_key`]) rather than of the message.
            TagSetRejectionCause::ReservedKeyPrefix { .. } => {
                write!(f, "{reserved_key_prefix_message}")
            }
            // A key that carries the reserved prefix in another CASE breaks the spelling rule
            // rather than the reservation on AWS's own tags, and ONE sentence states that
            // rule — the same on every path, because the rule is the key's and not the
            // resource's.
            TagSetRejectionCause::MisCasedReservedKeyPrefix { .. } => {
                write!(f, "{MIS_CASED_RESERVED_TAG_KEY_MESSAGE}")
            }
        }
    }
}

/// Which half of a tag [`TagSetRejectionCause::DisallowedCharacter`] names, for the KEY.
pub const TAG_KEY_FIELD: &str = "Tag.Key";

/// Which half of a tag [`TagSetRejectionCause::DisallowedCharacter`] names, for the VALUE.
pub const TAG_VALUE_FIELD: &str = "Tag.Value";

/// The `<Message>` S3 sends for a tag whose KEY breaks one of the published restrictions —
/// its length or the character class — and for a tag that carries no key at all.
///
/// Fixed text: S3 states which HALF of the tag was not valid and nothing else, interpolating
/// neither the key, the bound it broke nor the character class.
///
/// `pub` because the two TAGGING writes answer it from two layers for one fault: the key the
/// model's own floor refuses (`Tag$Key` targets `ObjectKey`, `length {min 1}`) is refused at
/// the request boundary (`crate::service::published_refusal`), and every other key this
/// sentence covers by the handler's own validator through [`TagSetRejection`] — so the two
/// cannot word one refusal two ways.
pub const INVALID_TAG_KEY_MESSAGE: &str = "The TagKey you have provided is invalid";

/// The `<Message>` S3 sends for a tag whose VALUE breaks one of those restrictions — the
/// value half of [`INVALID_TAG_KEY_MESSAGE`], worded the same way.
pub(super) const INVALID_TAG_VALUE_MESSAGE: &str = "The TagValue you have provided is invalid";

/// The prefix AWS keeps for the tags it generates itself, and which a caller's tag key may
/// therefore not begin with: "the `aws:` prefix is reserved for Amazon Web Services use",
/// and "you can't edit, delete, or add tags with the `aws:` prefix" (AWS *Tagging your
/// resources*, *Tag restrictions* — the same list both S3 tagging operations point at).
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// The `<Message>` S3's OBJECT tagging path sends for a tag key beginning with
/// [`RESERVED_TAG_KEY_PREFIX`].
///
/// Fixed text: S3 states the reservation and nothing else; the offending key is a member of
/// the error document rather than part of this sentence.
pub(super) const RESERVED_TAG_KEY_PREFIX_MESSAGE: &str = "Your TagKey cannot be prefixed with aws:";

/// The `<Message>` S3's BUCKET tagging path sends for the same reservation — the other
/// wording of that one refusal, stated about the TAGS rather than about the key's spelling:
/// a key in the reserved namespace names a tag the service generates, and a requester may
/// not write one.
///
/// Also fixed text, with no variable part: it names neither the key, the prefix nor the
/// bucket. Recorded behaviour, for the `Tagging` document of `PutBucketTagging`; the `Tags` a
/// `CreateBucket` asks the bucket to come into being with earn the other sentence S3 states
/// for the reservation ([`CREATED_BUCKET_TAG_SET_LIMITS`]).
pub(crate) const SYSTEM_TAGS_NOT_BY_REQUESTER_MESSAGE: &str =
    "System tags cannot be added/updated by requester";

/// The `<Message>` S3 sends for a tag key that carries the reserved prefix in a case other
/// than the one it is published in.
///
/// FIXED text stating the spelling rule itself: the namespace is reserved whatever case a key
/// spells it in, and only the published spelling is one a SYSTEM tag of that namespace carries
/// — so such a key is neither a tag a requester may write nor a system tag at all. Recorded
/// behaviour, and ONE sentence for every path a tag set arrives on, the rule being the key's
/// rather than the resource's.
pub const MIS_CASED_RESERVED_TAG_KEY_MESSAGE: &str =
    "Invalid Tag. Tags cannot start with \"aws:\"(case insensitive) unless they are System \
     Tags that start with \"aws:\"(case sensitive)";

/// Whether `key` lies in the namespace AWS keeps for the tags it generates itself: it begins
/// with [`RESERVED_TAG_KEY_PREFIX`], in ANY case.
///
/// The reservation is of the PREFIX and not of one spelling of it — "you can't edit, delete,
/// or add tags with the `aws:` prefix" names a namespace, and a key that differs from it only
/// in letter case names a tag in that same namespace — so the comparison folds case. One
/// place decides it, for every tag set and every path one arrives on.
pub fn names_a_reserved_tag_key(key: &str) -> bool {
    key.get(..RESERVED_TAG_KEY_PREFIX.len())
        .is_some_and(|opening| opening.eq_ignore_ascii_case(RESERVED_TAG_KEY_PREFIX))
}

impl TagSetRejection {
    /// The wire error code S3 answers this rejection with.
    ///
    /// Two codes, one per class of restriction, both HTTP 400: a tag set carrying more
    /// tags than its resource may hold is refused `BadRequest` — the set is too big,
    /// whatever is in it — while a restriction one INDIVIDUAL tag breaks (its key, its
    /// value, or the set naming that key twice) is refused `InvalidTag`, "the tag provided
    /// was not a valid tag. This error can occur if the tag did not pass input validation"
    /// (`PutBucketTagging`'s own list of special errors). Neither code is a shape in this
    /// model, so a caller renders it through the unmodelled channel.
    pub fn code(&self) -> &'static str {
        match self.cause {
            TagSetRejectionCause::TooManyTags { .. } => BAD_REQUEST_CODE,
            TagSetRejectionCause::EmptyKey
            | TagSetRejectionCause::KeyTooLong { .. }
            | TagSetRejectionCause::ValueTooLong { .. }
            | TagSetRejectionCause::DuplicateKey { .. }
            | TagSetRejectionCause::ReservedKeyPrefix { .. }
            | TagSetRejectionCause::MisCasedReservedKeyPrefix { .. }
            | TagSetRejectionCause::DisallowedCharacter { .. } => INVALID_TAG_CODE,
        }
    }

    /// The tag KEY this rejection's error document names, or `None` for a rejection whose
    /// document names none.
    ///
    /// S3's envelope for a refusal about ONE tag is
    /// `<Error><Code/><Message/><TagKey/><TagValue/><RequestId/><HostId/></Error>`: the
    /// code and the message are the fixed text of the class — each of them states which
    /// RESTRICTION the tag broke and names no tag — so the members between them are the
    /// variable part, copied from the request, and the only place the refusal says WHICH
    /// tag of the set it is about. The caller renders them through the naming channel, so
    /// no handler decides them for itself.
    ///
    /// A rejection about the SET rather than about one of its tags — its size — names no
    /// tag, and neither does one about a tag that carries no key at all: there is nothing
    /// for the document to name it by.
    pub fn tag_key(&self) -> Option<&str> {
        self.tag
            .as_ref()
            .map(|tag| tag.key.as_str())
            .filter(|key| !key.is_empty())
    }

    /// The tag VALUE that same document names, for a rejection about the value rather than
    /// about the key — the other half of the pair the request carried, written after
    /// [`TagSetRejection::tag_key`].
    ///
    /// Only a restriction the VALUE breaks names it: a key the published bounds refuse, a
    /// key in the reserved namespace and a key the set names twice are all about the key,
    /// and the value the request happened to pair with it is no part of why they were
    /// refused.
    pub fn tag_value(&self) -> Option<&str> {
        let refused_value = match &self.cause {
            TagSetRejectionCause::ValueTooLong { .. } => true,
            TagSetRejectionCause::DisallowedCharacter { field, .. } => *field == TAG_VALUE_FIELD,
            TagSetRejectionCause::TooManyTags { .. }
            | TagSetRejectionCause::EmptyKey
            | TagSetRejectionCause::KeyTooLong { .. }
            | TagSetRejectionCause::DuplicateKey { .. }
            | TagSetRejectionCause::ReservedKeyPrefix { .. }
            | TagSetRejectionCause::MisCasedReservedKeyPrefix { .. } => false,
        };
        refused_value
            .then(|| self.tag.as_ref().map(|tag| tag.value.as_str()))
            .flatten()
    }
}

/// The code S3 answers a tag set whose SIZE is past what the resource may hold:
/// "BadRequest", HTTP 400 (Amazon S3 "Error responses", list of error codes).
pub const BAD_REQUEST_CODE: &str = "BadRequest";

/// The code S3 answers a tag that does not pass input validation: "InvalidTag - The tag
/// provided was not a valid tag. This error can occur if the tag did not pass input
/// validation" (`PutBucketTagging`'s own list of special errors), HTTP 400.
pub const INVALID_TAG_CODE: &str = "InvalidTag";

/// The sentence S3 answers [`INVALID_TAG_CODE`] with for a tag predicate whose KEY states
/// nothing: the element left out of the predicate, or spelled out and left empty.
///
/// FIXED text, naming the member and the two ways it can state nothing, with nothing of the
/// request in it. It is the sentence the S3 Intelligent-Tiering family states that refusal in;
/// the other configuration families that take a tag predicate each publish their own
/// ([`EMPTY_TAG_KEY_MESSAGE`] for replication, [`tag_key_bounds_message`] where the refusal is
/// against the published bounds on a key), which is why each names its own rather than
/// sharing one.
pub const NULL_OR_EMPTY_TAG_KEY_MESSAGE: &str = "Tag Key cannot be null or empty.";

/// The HTTP status both tag-set codes are rendered with: 400, from that same list.
pub const TAG_REJECTION_STATUS: u16 = 400;

/// Whether `tags` may be stored as the tag set of a resource with these `limits`,
/// reporting the first restriction it breaks.
///
/// ONE rule for every tag set S3 holds: the count against the resource's own published
/// maximum, then each key and value against the character bounds every tag set shares, then
/// each key against the prefix AWS keeps for the tags it generates itself
/// ([`RESERVED_TAG_KEY_PREFIX`]), and the key-uniqueness the set itself has. The count is
/// checked before the per-tag rules so an enormous set is refused for what it is rather than
/// for whichever of its tags happens to come first, and a key's own bounds are checked
/// before the reservation so the key the refusal NAMES is one within those bounds.
///
/// The reservation is the one rule of the set that depends on WHO stated the key: a tag in
/// that namespace is AWS's own, so a requester may not ADD or UPDATE one, while the AWS
/// services that own such a tag set it from inside AWS through no public API
/// ([`TagKeyOrigin`]). A requester's set that carries such a key with the value the resource
/// ALREADY holds for it neither adds nor updates it — which is why `in_force`, the tag set
/// this one replaces, is part of the rule: a read-modify-write of a resource AWS has tagged
/// itself states those tags back unchanged, and refusing it would leave such a resource's
/// own tags unwritable. Every other restriction here is the set's own and holds whichever
/// path it arrived on.
pub fn validate_tag_set(
    tags: &[ResourceTag],
    limits: TagSetLimits,
    origin: TagKeyOrigin,
    in_force: &[ResourceTag],
) -> Result<(), TagSetRejection> {
    // A restriction on the SET names no tag; one a single tag breaks carries that tag, so
    // the error document can name it.
    let refuse_set = |cause| {
        Err(TagSetRejection {
            limits,
            cause,
            tag: None,
        })
    };
    let refuse_tag = |cause, tag: &ResourceTag| {
        Err(TagSetRejection {
            limits,
            cause,
            tag: Some(tag.clone()),
        })
    };
    if tags.len() > limits.max_tags {
        return refuse_set(TagSetRejectionCause::TooManyTags { count: tags.len() });
    }
    let mut seen: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    for tag in tags {
        if tag.key.is_empty() {
            return refuse_tag(TagSetRejectionCause::EmptyKey, tag);
        }
        let key_chars = tag_text_length(&tag.key);
        if key_chars > MAX_TAG_KEY_CHARS {
            return refuse_tag(TagSetRejectionCause::KeyTooLong { chars: key_chars }, tag);
        }
        if let Some(character) = first_disallowed_tag_char(&tag.key) {
            return refuse_tag(
                TagSetRejectionCause::DisallowedCharacter {
                    field: TAG_KEY_FIELD,
                    character,
                },
                tag,
            );
        }
        // Judged after the key's own bounds, so the key this refusal names in the error
        // document is one those bounds admit — and only for a key a REQUESTER states, since
        // the namespace is AWS's to write in, and only where stating it would ADD or UPDATE
        // the tag: a key already in force with this very value is neither.
        //
        // WHICH refusal it earns is the key's own SPELLING: the published spelling names a
        // system tag, which a requester may not write, while any other case of it is not even
        // the spelling such a tag would carry ([`MIS_CASED_RESERVED_TAG_KEY_MESSAGE`]).
        if origin == TagKeyOrigin::Caller
            && names_a_reserved_tag_key(&tag.key)
            && !carries_tag_unchanged(in_force, tag)
        {
            let key = tag.key.clone();
            return refuse_tag(
                match tag.key.starts_with(RESERVED_TAG_KEY_PREFIX) {
                    true => TagSetRejectionCause::ReservedKeyPrefix { key },
                    false => TagSetRejectionCause::MisCasedReservedKeyPrefix { key },
                },
                tag,
            );
        }
        let value_chars = tag_text_length(&tag.value);
        if value_chars > MAX_TAG_VALUE_CHARS {
            return refuse_tag(
                TagSetRejectionCause::ValueTooLong {
                    key: tag.key.clone(),
                    chars: value_chars,
                },
                tag,
            );
        }
        if let Some(character) = first_disallowed_tag_char(&tag.value) {
            return refuse_tag(
                TagSetRejectionCause::DisallowedCharacter {
                    field: TAG_VALUE_FIELD,
                    character,
                },
                tag,
            );
        }
        if !seen.insert(tag.key.as_str()) {
            return refuse_tag(
                TagSetRejectionCause::DuplicateKey {
                    key: tag.key.clone(),
                },
                tag,
            );
        }
    }
    Ok(())
}

/// Whether `tag` is already in force with exactly this value, so a set that carries it
/// leaves it as it is.
///
/// What the reservation on [`RESERVED_TAG_KEY_PREFIX`] forbids a requester is adding a tag
/// in that namespace and updating one; a value identical to the one in force does neither.
///
/// It decides what a set the request CARRIES may hold, and nothing about a key the set
/// omits: whether replacing a tag set with one that leaves out a key in that namespace is
/// the deletion the reservation also forbids is a separate rule of this surface, which this
/// emulator has no recorded answer for and which no caller here states.
pub(super) fn carries_tag_unchanged(in_force: &[ResourceTag], tag: &ResourceTag) -> bool {
    in_force
        .iter()
        .any(|held| held.key == tag.key && held.value == tag.value)
}

/// The tag set a write's `x-amz-tagging` header names, or which published restriction it
/// breaks — the ONE seam a handler uses, so no handler can store a header-delivered tag
/// set the limits would have refused.
///
/// "The tag-set for the object. The tag-set must be encoded as URL Query parameters. (For
/// example, "Key1=Value1")" — `PutObjectRequest$Tagging`, and the same sentence on
/// `CopyObjectRequest$Tagging` and `CreateMultipartUploadRequest$Tagging`. So the header
/// is an `application/x-www-form-urlencoded` string, read with the runtime's own parser
/// for that grammar (`aws_smithy_schema_server::query::parse_form_urlencoded`, which the
/// query-protocol services already read their bodies with): each `&`-separated pair is
/// one tag, percent escapes and `+` are decoded, and a pair with no `=` is a key with an
/// empty value. An EMPTY header carries no pairs and so is an empty tag set — the same
/// state as no tag set at all.
///
/// The PAIR COUNT is judged BEFORE the set is materialised, by counting the `&`-separated
/// pairs the same grammar defines — which allocates nothing — so a header naming more
/// pairs than the resource may hold is refused for exactly that without this process ever
/// holding a tag set it would never store. What is then materialised is at most
/// `limits.max_tags` tags, each judged by [`validate_tag_set`] like any other tag set.
pub fn tag_set_from_header(
    header: &str,
    limits: TagSetLimits,
    origin: TagKeyOrigin,
    in_force: &[ResourceTag],
) -> Result<Vec<ResourceTag>, TagSetRejection> {
    let pairs = header.split('&').filter(|pair| !pair.is_empty()).count();
    if pairs > limits.max_tags {
        return Err(TagSetRejection {
            limits,
            cause: TagSetRejectionCause::TooManyTags { count: pairs },
            tag: None,
        });
    }
    let tags: Vec<ResourceTag> =
        ::aws_smithy_schema_server::query::parse_form_urlencoded(header.as_bytes())
            .into_iter()
            .map(|(key, value)| ResourceTag { key, value })
            .collect();
    validate_tag_set(&tags, limits, origin, in_force)?;
    Ok(tags)
}
