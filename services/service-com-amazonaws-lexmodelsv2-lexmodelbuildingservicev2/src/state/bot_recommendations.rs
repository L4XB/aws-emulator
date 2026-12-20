// SPDX-License-Identifier: CC0-1.0

//! The BOT RECOMMENDATIONS of a bot locale: the job `StartBotRecommendation` records over a
//! caller's transcripts, what `DescribeBotRecommendation` reports of it, and the recommended
//! intents `ListRecommendedIntents` serves.
//!
//! "Use this to provide your transcript data, and to start the bot recommendation process"
//! (`smithy_query(query="operation",operation="StartBotRecommendation")`): the job is
//! recorded against ONE locale of a bot's draft version, so every record carries that triple
//! and every read of it is scoped by it. What the job found is read off the transcripts the
//! request pointed at ([`super::bot_recommendation_transcripts`]) by the call that recorded
//! it, so the recommendation a caller reads back is one over bytes that were really there.
//!
//! A recommendation starts [`BOT_RECOMMENDATION_STATUS_PROCESSING`] and the terminal status
//! the clock owes — [`BOT_RECOMMENDATION_STATUS_AVAILABLE`] for a source that was read, and
//! [`BOT_RECOMMENDATION_STATUS_FAILED`] with the reasons for one that was not — falls due
//! [`BOT_RECOMMENDATION_SETTLES_AFTER`] later, materialised by the next read exactly as an
//! export's or an import's own terminal status is: the due instant is stored and nothing
//! sleeps for it.
//!
//! The RESULTS a finished recommendation reports are the two artifacts it assembled and the
//! statistics of what it found. Each artifact is a zip this emulator holds beside the job and
//! serves at the pre-signed address the read announces for it
//! ([`bot_recommendation_artifact_url`], `crate::service::bot_recommendation_artifacts`), so
//! a URL this service hands out leads back here and verifies.
//!
//! The map is BOUNDED by the locales the store may hold times the jobs a caller submits for
//! one, and the artifacts those jobs carry by
//! [`BOT_RECOMMENDATION_ARTIFACTS_HELD_BYTES`]: once the artifacts held pass that, the
//! OLDEST jobs are dropped until they fit again, and a job that was dropped is reported
//! exactly as one that was never recorded.

use super::*;
use crate::ops::types::{
    BotRecommendationResultStatistics, BotRecommendationSummary, EncryptionSetting,
    IntentStatistics, RecommendedIntentSummary, SlotTypeStatistics, TranscriptSourceSetting,
};

/// `BotRecommendationStatus` members this crate names. The full modelled set is
/// `smithy_query(query="shape",shape="BotRecommendationStatus")`: Processing | Deleting |
/// Deleted | Downloading | Updating | Available | Failed | Stopping | Stopped. AWS documents
/// this one as the status of a recommendation Amazon Lex is still working through, which is
/// what the call that starts one reports.
pub const BOT_RECOMMENDATION_STATUS_PROCESSING: &str = "Processing";

/// See [`BOT_RECOMMENDATION_STATUS_PROCESSING`]: the status in which the recommendation's
/// results are there to be read, which is what a job over a source that was read reaches.
pub const BOT_RECOMMENDATION_STATUS_AVAILABLE: &str = "Available";

/// See [`BOT_RECOMMENDATION_STATUS_PROCESSING`]: the status a job reaches when the
/// recommendation could not be made — "If the status is Failed, then the reasons for the
/// failure are listed in the failureReasons field".
pub const BOT_RECOMMENDATION_STATUS_FAILED: &str = "Failed";

/// What this service says when a recommendation is asked for a locale that already holds an
/// intent other than the one Amazon Lex creates every locale with.
///
/// The Amazon Lex V2 recommendation PROPOSES the intents of a bot locale, so it is offered for
/// a locale that holds no intent of its own: the fallback intent a locale is created with
/// ([`FALLBACK_INTENT_SIGNATURE`]) is not one, and a locale holding any OTHER intent is refused
/// with this sentence. It has no variable part — it names neither the locale nor the intents it
/// holds — so a client matching on this refusal sees the same text whatever the locale carried.
pub const BOT_RECOMMENDATION_NOT_SUPPORTED_MESSAGE: &str =
    "Bot recommendation requests aren't supported when the locale contains an intent other \
     than the FallbackIntent.";

/// Every locale the Automated Chatbot Designer — the feature `StartBotRecommendation` drives —
/// is offered in, which is a SUBSET of the locales Amazon Lex V2 itself accepts
/// ([`SUPPORTED_LOCALES`]).
///
/// The modelled `localeId` is a plain string whose doc says only that it "must match one of
/// the supported locales"
/// (`smithy_query(query="doc",shape="StartBotRecommendationRequest",member="localeId")`), so
/// the subset comes from the published Amazon Lex V2 documentation of the automated chatbot
/// designer, which offers it for English (US) alone.
pub const BOT_RECOMMENDATION_LOCALE_IDS: [&str; 1] = ["en_US"];

/// Is a bot recommendation offered in the locale that id names — see
/// [`BOT_RECOMMENDATION_LOCALE_IDS`]?
#[must_use]
pub fn bot_recommendation_offered_in_locale(locale_id: &str) -> bool {
    BOT_RECOMMENDATION_LOCALE_IDS.contains(&locale_id)
}

/// What this service says when a recommendation is asked for in a locale the feature is not
/// offered in ([`BOT_RECOMMENDATION_LOCALE_IDS`]): the request itself is invalid for that
/// locale, so the sentence names the operation that is not offered and the locale it was
/// asked for — the only variable part, taken from the request.
#[must_use]
pub fn bot_recommendation_unsupported_locale_message(locale_id: &str) -> String {
    format!("StartBotRecommendation isn't supported in locale {locale_id}.")
}

/// Every member of the modelled `TranscriptFormat` enum
/// (`smithy_query(query="shape",shape="TranscriptFormat")`), which names only the Amazon Lex
/// conversation-log format.
pub const TRANSCRIPT_FORMATS: [&str; 1] = ["Lex"];

/// Every member of the modelled `AssociatedTranscriptFilterName` enum
/// (`smithy_query(query="shape",shape="AssociatedTranscriptFilterName")`): the two things a
/// recommendation finds that its transcripts are associated with.
pub const ASSOCIATED_TRANSCRIPT_FILTER_NAMES: [&str; 2] = ["IntentId", "SlotTypeId"];

/// See [`ASSOCIATED_TRANSCRIPT_FILTER_NAMES`]: the filter that names a recommended INTENT.
pub const ASSOCIATED_TRANSCRIPT_FILTER_INTENT_ID: &str = "IntentId";

/// The member of the modelled `SearchOrder` enum
/// (`smithy_query(query="shape",shape="SearchOrder")`: Ascending | Descending, the same two
/// values as [`SORT_ORDERS`]) that orders a search from the last result back, which the
/// `searchOrder` member documents as the default
/// (`smithy_query(query="doc",shape="SearchAssociatedTranscriptsRequest",member="searchOrder")`:
/// "The default is Descending").
pub const SEARCH_ORDER_DESCENDING: &str = "Descending";

/// The order a search that names none is served in — see [`SEARCH_ORDER_DESCENDING`].
pub const DEFAULT_SEARCH_ORDER: &str = SEARCH_ORDER_DESCENDING;

/// The highest `nextIndex` a search may resume at, which is the modelled range of that member
/// (`smithy_query(query="shape",shape="NextIndex")`: 0..10000000).
pub const MAX_SEARCH_INDEX: usize = 10_000_000;

/// How long after the call that started it a recommendation reaches its terminal status.
///
/// AWS documents no duration for it (the API is asynchronous: the start answers `Processing`
/// and a client polls `DescribeBotRecommendation`), so the span is CHOSEN, and it is the one
/// the other jobs of this service settle in ([`EXPORT_SETTLES_AFTER`]): non-zero, so a
/// caller that reads the recommendation straight back still observes `Processing` and the
/// state errors of that status, and short enough that a client polling for the terminal
/// status moves on quickly. Nothing sleeps for it — the due instant is stored and the status
/// is materialised by the next read, which is what the clock already owed.
pub const BOT_RECOMMENDATION_SETTLES_AFTER: Duration = EXPORT_SETTLES_AFTER;

/// How long the addresses `DescribeBotRecommendation` reports for a recommendation's
/// artifacts stay valid.
///
/// AWS documents no expiry for either of the two `BotRecommendationResults` URLs, so the
/// span is CHOSEN, and it is the same one the archive of an export is announced for
/// ([`EXPORT_ARCHIVE_URL_EXPIRY`]).
pub const BOT_RECOMMENDATION_ARTIFACT_URL_EXPIRY: Duration = EXPORT_ARCHIVE_URL_EXPIRY;

/// How many bytes of assembled artifacts this store keeps across every recommendation it
/// holds.
///
/// A CHOSEN bound, the one the export archives are kept under applied to this slice
/// ([`EXPORT_ARCHIVES_HELD_BYTES`]): a job carries the two artifacts it assembled for as long
/// as the store holds the job, so once the artifacts held pass this the OLDEST jobs are
/// dropped until they fit again
/// ([`ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::fit_bot_recommendation_artifacts`]).
pub const BOT_RECOMMENDATION_ARTIFACTS_HELD_BYTES: usize = 16 * 1024 * 1024;

/// The first path segment every artifact address carries, which is what makes a request one
/// the artifact route serves rather than one of this model's own operations: no operation of
/// this service binds a URI under it (`smithy_query(query="digest")` lists every bound
/// route).
pub const BOT_RECOMMENDATION_ARTIFACT_PATH_SEGMENT: &str = "lexv2-bot-recommendation-artifacts";

/// The suffix an artifact object's path ends in — the zip archive it addresses.
const BOT_RECOMMENDATION_ARTIFACT_PATH_SUFFIX: &str = ".zip";

/// The file format the manifest of a recommended locale's archive states, which is the
/// member of the modelled `ImportExportFileFormat` enum
/// (`smithy_query(query="shape",shape="ImportExportFileFormat")`: LexJson | TSV | CSV) that
/// names the JSON definition tree this service writes.
const BOT_RECOMMENDATION_ARCHIVE_FILE_FORMAT: &str = "LexJson";

/// The document the associated-transcripts artifact carries: one entry per transcript the
/// recommendation read.
const ASSOCIATED_TRANSCRIPTS_FILE: &str = "AssociatedTranscripts.json";

/// One of the two artifacts a finished recommendation hands out.
///
/// The modelled `BotRecommendationResults` carries one URL for each
/// (`smithy_query(query="shape",shape="BotRecommendationResults")`): the definition of the
/// bot locale the recommendation proposes, and the transcripts it was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotRecommendationArtifact {
    /// "The presigned URL link of the recommended bot definition."
    BotLocaleExport,
    /// "The presigned url link of the associated transcript."
    AssociatedTranscripts,
}

impl BotRecommendationArtifact {
    /// How this artifact is named in the path its address carries. ONE place states the
    /// names, so the address that is signed and the request that is claimed back cannot
    /// disagree about which artifact is addressed.
    #[must_use]
    pub fn path_name(self) -> &'static str {
        match self {
            Self::BotLocaleExport => "bot-locale-export",
            Self::AssociatedTranscripts => "associated-transcripts",
        }
    }

    /// The artifact `name` addresses, or `None` when it names neither.
    #[must_use]
    pub fn from_path_name(name: &str) -> Option<Self> {
        [Self::BotLocaleExport, Self::AssociatedTranscripts]
            .into_iter()
            .find(|artifact| artifact.path_name() == name)
    }
}

/// One intent a recommendation found in the transcripts it read.
///
/// The utterances are the DISTINCT transcripts the source recorded for that intent, in the
/// order they were first seen, so `sampleUtterancesCount` — "the count of utterances
/// recorded for the recommended intent" — is read off what the record holds rather than
/// stored beside it.
#[derive(Debug, Clone)]
pub struct RecommendedIntent {
    pub intent_id: String,
    pub intent_name: String,
    pub sample_utterances: Vec<String>,
}

impl RecommendedIntent {
    /// This recommended intent as a `ListRecommendedIntents` summary entry.
    #[must_use]
    pub fn summary(&self) -> RecommendedIntentSummary {
        RecommendedIntentSummary {
            intent_id: Some(self.intent_id.clone()),
            intent_name: Some(self.intent_name.clone()),
            sample_utterances_count: Some(count_of(self.sample_utterances.len())),
        }
    }
}

/// One slot type a recommendation found in the transcripts it read, under the same contract
/// as [`RecommendedIntent`]: the utterances are the distinct transcripts whose turn filled
/// that slot.
#[derive(Debug, Clone)]
pub struct RecommendedSlotType {
    pub slot_type_id: String,
    pub slot_type_name: String,
    pub sample_utterances: Vec<String>,
}

/// A count as the modelled `Count` / `SampleUtterancesCount` integers carry it. Every count
/// reported here is a length of a bounded collection, so the clamp is unreachable.
fn count_of(length: usize) -> i32 {
    i32::try_from(length).unwrap_or(i32::MAX)
}

/// A bot recommendation, as `StartBotRecommendation` recorded it and
/// `DescribeBotRecommendation` / `ListRecommendedIntents` read it back.
#[derive(Debug, Clone)]
pub struct BotRecommendation {
    pub bot_recommendation_id: String,
    pub bot_id: String,
    pub bot_version: String,
    pub locale_id: String,
    /// The transcripts this recommendation was asked for, exactly as the request specified
    /// them: one read reports the setting back, so what a caller asked for is what every
    /// later read states.
    pub transcript_source_setting: TranscriptSourceSetting,
    /// The passwords and the key the request named for the artifacts this job assembles,
    /// where it named any — reported back by the start and by every read, and written to no
    /// log.
    pub encryption_setting: Option<EncryptionSetting>,
    pub bot_recommendation_status: String,
    pub failure_reasons: Vec<String>,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    /// The intents found in the transcripts, in the order the listing serves them.
    pub intents: Vec<RecommendedIntent>,
    /// The slot types found in those transcripts, which is what the result statistics count.
    pub slot_types: Vec<RecommendedSlotType>,
    /// The definition of the bot locale this recommendation proposes, held as the bytes a
    /// download of it serves. Assembled by the call that recorded the job, so it is that
    /// instant's snapshot, and refcounted, so announcing or serving it copies nothing.
    pub bot_locale_export: ::bytes::Bytes,
    /// The transcripts this recommendation was read from, held the same way.
    pub associated_transcripts: ::bytes::Bytes,
    /// The transition the clock owes this recommendation. `None` once it has reached a status
    /// nothing further is owed from. Set it through [`BotRecommendation::schedule_status`]
    /// rather than by hand.
    pub pending_status: Option<PendingJobStatus>,
}

impl BotRecommendation {
    /// The recommendation a start records: processing from the call that submitted it,
    /// carrying what that call found in the transcripts, with the terminal status the clock
    /// owes due [`BOT_RECOMMENDATION_SETTLES_AFTER`] later.
    ///
    /// That terminal status is [`BOT_RECOMMENDATION_STATUS_AVAILABLE`] for a job that read
    /// its source, and [`BOT_RECOMMENDATION_STATUS_FAILED`] carrying `failure_reasons` for
    /// one that could not: the work a recommendation exists to do is already done when the
    /// job is recorded, so what the clock owes is the status that tells a caller the results
    /// are there.
    #[allow(clippy::too_many_arguments)]
    pub fn started(
        bot_recommendation_id: String,
        bot_id: &str,
        bot_version: &str,
        locale_id: &str,
        transcript_source_setting: TranscriptSourceSetting,
        encryption_setting: Option<EncryptionSetting>,
        found: DiscoveredBotLocale,
        failure_reasons: Vec<String>,
        now: SystemTime,
    ) -> Self {
        let terminal = if failure_reasons.is_empty() {
            BOT_RECOMMENDATION_STATUS_AVAILABLE
        } else {
            BOT_RECOMMENDATION_STATUS_FAILED
        };
        let mut recommendation = Self {
            bot_recommendation_id,
            bot_id: bot_id.to_string(),
            bot_version: bot_version.to_string(),
            locale_id: locale_id.to_string(),
            transcript_source_setting,
            encryption_setting,
            bot_recommendation_status: BOT_RECOMMENDATION_STATUS_PROCESSING.to_string(),
            failure_reasons: Vec::new(),
            creation_date_time: now,
            last_updated_date_time: now,
            intents: found.intents,
            slot_types: found.slot_types,
            bot_locale_export: found.bot_locale_export,
            associated_transcripts: found.associated_transcripts,
            pending_status: None,
        };
        recommendation.schedule_status(
            terminal,
            failure_reasons,
            BOT_RECOMMENDATION_SETTLES_AFTER,
            now,
        );
        recommendation
    }

    /// Apply the status transition the clock has already made due, if any — the same
    /// contract as [`Export::settle`]. The instant the recommendation was last updated moves
    /// to the instant that transition fell due, because that transition is what updated it,
    /// and the reasons the new status reports arrive with it.
    pub fn settle(&mut self) {
        let Some(pending) = self.pending_status.take() else {
            return;
        };
        if Instant::now() >= pending.due {
            self.bot_recommendation_status = pending.status;
            self.failure_reasons = pending.failure_reasons;
            self.last_updated_date_time = pending.due_at;
        } else {
            self.pending_status = Some(pending);
        }
    }

    /// Schedule `status`, and the `failure_reasons` it reports, to become this
    /// recommendation's once `after` has elapsed from `now`, which is the wall clock reading
    /// of the call that scheduled it.
    pub fn schedule_status(
        &mut self,
        status: &str,
        failure_reasons: Vec<String>,
        after: Duration,
        now: SystemTime,
    ) {
        self.pending_status = Some(PendingJobStatus {
            status: status.to_string(),
            due: Instant::now() + after,
            due_at: now + after,
            failure_reasons,
        });
    }

    /// Has this recommendation reached the status in which its results are there to be read?
    ///
    /// Read off the status the record CARRIES, so a job still inside the span the clock owes
    /// is not one yet: the results are announced, served and listed only once the transition
    /// that finishes the job has fallen due.
    #[must_use]
    pub fn available(&self) -> bool {
        self.bot_recommendation_status == BOT_RECOMMENDATION_STATUS_AVAILABLE
    }

    /// Is this the recommendation that triple names? A recommendation belongs to one locale
    /// of one bot version, so every read is scoped by the same triple the operation's URI
    /// carries.
    #[must_use]
    pub fn is_in_locale(&self, bot_id: &str, bot_version: &str, locale_id: &str) -> bool {
        self.bot_id == bot_id && self.bot_version == bot_version && self.locale_id == locale_id
    }

    /// The stored `failureReasons`, as the wire shape renders them: absent rather than an
    /// empty list while the job has reached no status that reports one.
    #[must_use]
    pub fn wire_failure_reasons(&self) -> Option<Vec<String>> {
        (!self.failure_reasons.is_empty()).then(|| self.failure_reasons.clone())
    }

    /// What the results report of WHAT this recommendation found: "a statistical summary of
    /// the bot recommendation results", counted off the records the job holds.
    #[must_use]
    pub fn result_statistics(&self) -> BotRecommendationResultStatistics {
        BotRecommendationResultStatistics {
            intents: Some(IntentStatistics {
                discovered_intent_count: Some(count_of(self.intents.len())),
            }),
            slot_types: Some(SlotTypeStatistics {
                discovered_slot_type_count: Some(count_of(self.slot_types.len())),
            }),
        }
    }

    /// This recommendation as a `ListBotRecommendations` summary entry.
    #[must_use]
    pub fn summary(&self) -> BotRecommendationSummary {
        BotRecommendationSummary {
            bot_recommendation_status: self.bot_recommendation_status.clone(),
            bot_recommendation_id: self.bot_recommendation_id.clone(),
            creation_date_time: Some(to_date_time(self.creation_date_time)),
            last_updated_date_time: Some(to_date_time(self.last_updated_date_time)),
        }
    }

    /// The transcripts this recommendation associated with one of the things it found: the
    /// utterances of the intent or the slot type that id names, or `None` when it found
    /// none under that id.
    ///
    /// Which of the two an id is matched against is the filter's own name, the modelled
    /// `AssociatedTranscriptFilterName`
    /// (`smithy_query(query="shape",shape="AssociatedTranscriptFilterName")`).
    #[must_use]
    pub fn associated_transcripts_of_intent(&self, intent_id: &str) -> Option<&[String]> {
        self.intents
            .iter()
            .find(|intent| intent.intent_id == intent_id)
            .map(|intent| intent.sample_utterances.as_slice())
    }

    /// See [`Self::associated_transcripts_of_intent`]: the utterances whose turn filled the
    /// slot type that id names.
    #[must_use]
    pub fn associated_transcripts_of_slot_type(&self, slot_type_id: &str) -> Option<&[String]> {
        self.slot_types
            .iter()
            .find(|slot_type| slot_type.slot_type_id == slot_type_id)
            .map(|slot_type| slot_type.sample_utterances.as_slice())
    }

    /// The bytes of one of the two artifacts this recommendation hands out.
    #[must_use]
    pub fn artifact(&self, artifact: BotRecommendationArtifact) -> ::bytes::Bytes {
        match artifact {
            BotRecommendationArtifact::BotLocaleExport => self.bot_locale_export.clone(),
            BotRecommendationArtifact::AssociatedTranscripts => {
                self.associated_transcripts.clone()
            }
        }
    }

    /// How many bytes of artifacts this record holds — what
    /// [`BOT_RECOMMENDATION_ARTIFACTS_HELD_BYTES`] is charged against.
    #[must_use]
    pub fn artifact_bytes(&self) -> usize {
        self.bot_locale_export
            .len()
            .saturating_add(self.associated_transcripts.len())
    }
}

/// What a recommendation found in the transcripts it read, and the artifacts assembled from
/// it — everything about the job that is a property of the SOURCE rather than of the request.
#[derive(Debug, Clone, Default)]
pub struct DiscoveredBotLocale {
    pub intents: Vec<RecommendedIntent>,
    pub slot_types: Vec<RecommendedSlotType>,
    pub bot_locale_export: ::bytes::Bytes,
    pub associated_transcripts: ::bytes::Bytes,
}

/// A recommendation is held under the locale it is of and the id it was minted with: one id
/// names one recommendation of one locale of one bot version.
pub type BotRecommendationKey = (String, String, String, String);

/// [`BotRecommendationKey`] for one recommendation. ONE place states the form, so no two
/// readers key the map differently.
#[must_use]
pub fn bot_recommendation_key(
    bot_id: &str,
    bot_version: &str,
    locale_id: &str,
    bot_recommendation_id: &str,
) -> BotRecommendationKey {
    (
        bot_id.to_string(),
        bot_version.to_string(),
        locale_id.to_string(),
        bot_recommendation_id.to_string(),
    )
}

impl ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State {
    /// Mint an unused `botRecommendationId`, from the same counter and in the same
    /// `[0-9A-Z]{10}` space
    /// [`ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::mint_bot_id`] draws from, and
    /// checked against every stored recommendation before it is handed out — across locales,
    /// so the id alone names one recommendation and the address of its artifacts cannot
    /// reach another's.
    pub fn mint_bot_recommendation_id(&mut self) -> String {
        loop {
            self.id_seq += 1;
            let candidate = render_id(self.id_seq);
            if !self.holds_bot_recommendation_id(&candidate) {
                return candidate;
            }
        }
    }

    /// Does any locale hold a recommendation under this id?
    fn holds_bot_recommendation_id(&self, bot_recommendation_id: &str) -> bool {
        self.bot_recommendations
            .keys()
            .any(|(_, _, _, id)| id == bot_recommendation_id)
    }

    /// Mint `count` unused ids for the intents and the slot types one recommendation found:
    /// the same `[0-9A-Z]{10}` space
    /// [`ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::mint_bot_id`] draws from,
    /// checked against the intents and slot types this control plane holds AND against every
    /// stored recommendation's own, so an id handed out names one thing whichever read a
    /// client sees it in.
    ///
    /// The ids held are collected ONCE and each candidate is checked against that set, so
    /// minting a recommendation's ids costs one pass over the store rather than one per id —
    /// which matters because this runs under the state guard.
    pub fn mint_recommended_ids(&mut self, count: usize) -> Vec<String> {
        let mut taken: ::std::collections::HashSet<String> =
            self.intents.keys().map(|(.., id)| id.clone()).collect();
        taken.extend(self.slot_types.keys().map(|(_, id)| id.clone()));
        for recommendation in self.bot_recommendations.values() {
            taken.extend(
                recommendation
                    .intents
                    .iter()
                    .map(|intent| intent.intent_id.clone()),
            );
            taken.extend(
                recommendation
                    .slot_types
                    .iter()
                    .map(|slot_type| slot_type.slot_type_id.clone()),
            );
        }
        let mut minted: Vec<String> = Vec::new();
        // The id the service reserves for the fallback intent of a locale names that one
        // intent, so it is not one a recommendation's intent may be handed.
        taken.insert(FALLBACK_INTENT_ID.to_string());
        while minted.len() < count {
            self.id_seq += 1;
            let candidate = render_id(self.id_seq);
            if taken.insert(candidate.clone()) {
                minted.push(candidate);
            }
        }
        minted
    }

    /// The stored recommendation the triple and the id name, with any due status transition
    /// applied first — the same contract as
    /// [`ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::settled_export`].
    pub fn settled_bot_recommendation(
        &mut self,
        bot_id: &str,
        bot_version: &str,
        locale_id: &str,
        bot_recommendation_id: &str,
    ) -> Option<&BotRecommendation> {
        let recommendation = self.bot_recommendations.get_mut(&bot_recommendation_key(
            bot_id,
            bot_version,
            locale_id,
            bot_recommendation_id,
        ))?;
        recommendation.settle();
        Some(recommendation)
    }

    /// The stored recommendation that address names, settled the same way: an artifact's
    /// address carries the whole address of the job it belongs to, so a URL reaches an
    /// artifact only of the recommendation of the bot, version and locale it names.
    pub fn settled_addressed_bot_recommendation(
        &mut self,
        addressed: &AddressedBotRecommendationArtifact,
    ) -> Option<&BotRecommendation> {
        self.settled_bot_recommendation(
            &addressed.bot_id,
            &addressed.bot_version,
            &addressed.locale_id,
            &addressed.bot_recommendation_id,
        )
    }

    /// Apply every due recommendation transition, so a listing reports the same status a
    /// per-recommendation read would.
    pub fn settle_bot_recommendations(&mut self) {
        for recommendation in self.bot_recommendations.values_mut() {
            recommendation.settle();
        }
    }

    /// Every recommendation made for one locale of one bot version, settled first, so a
    /// listing reports the same statuses a per-recommendation read would.
    pub fn settled_bot_recommendations_in_locale(
        &mut self,
        bot_id: &str,
        bot_version: &str,
        locale_id: &str,
    ) -> Vec<&BotRecommendation> {
        self.settle_bot_recommendations();
        self.bot_recommendations
            .values()
            .filter(|recommendation| recommendation.is_in_locale(bot_id, bot_version, locale_id))
            .collect()
    }

    /// Does the locale that triple names hold any intent OTHER than the fallback intent
    /// Amazon Lex creates it with?
    ///
    /// The fallback intent is built on a built-in intent ([`Intent::is_fallback`]), so a
    /// locale nothing was added to holds no other intent; anything a bot author defined — a
    /// custom intent, or one built on another built-in — is one. What the locale holds
    /// besides intents (its slot types, say) is not: the recommendation proposes the
    /// locale's INTENTS, and that is what it is refused on.
    #[must_use]
    pub fn locale_holds_intent_other_than_fallback(
        &self,
        bot_id: &str,
        bot_version: &str,
        locale_id: &str,
    ) -> bool {
        self.intents_in_locale(bot_id, bot_version, locale_id)
            .any(|intent| !intent.is_fallback())
    }

    /// Drop the OLDEST recommendations until the artifacts this store holds fit inside
    /// [`BOT_RECOMMENDATION_ARTIFACTS_HELD_BYTES`], and answer how many went.
    ///
    /// Called by the start that records a job, so the bytes a caller can make this store hold
    /// are capped however many recommendations it submits. A job dropped here is reported
    /// exactly as one that was never recorded — the read answers the resource it does not
    /// hold — so this bounds the host's memory without changing what any answer says.
    pub fn fit_bot_recommendation_artifacts(&mut self) -> usize {
        let mut held: usize = self
            .bot_recommendations
            .values()
            .map(BotRecommendation::artifact_bytes)
            .sum();
        if held <= BOT_RECOMMENDATION_ARTIFACTS_HELD_BYTES {
            return 0;
        }
        let mut by_age: Vec<(SystemTime, BotRecommendationKey)> = self
            .bot_recommendations
            .iter()
            .map(|(key, recommendation)| (recommendation.creation_date_time, key.clone()))
            .collect();
        by_age.sort();
        let mut dropped = 0;
        for (_, key) in by_age {
            if held <= BOT_RECOMMENDATION_ARTIFACTS_HELD_BYTES {
                break;
            }
            if let Some(recommendation) = self.bot_recommendations.remove(&key) {
                held = held.saturating_sub(recommendation.artifact_bytes());
                dropped += 1;
            }
        }
        dropped
    }
}

/// The ADDRESS of one artifact: which recommendation of which locale it belongs to, and which
/// of the two artifacts it is.
///
/// The whole address is what the URL carries and what the route reads back, so an address
/// reaches an artifact only of the recommendation of the bot, version and locale it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressedBotRecommendationArtifact {
    pub bot_id: String,
    pub bot_version: String,
    pub locale_id: String,
    pub bot_recommendation_id: String,
    pub artifact: BotRecommendationArtifact,
}

/// The path an artifact object is addressed at: the published segment, the account whose
/// recommendations this store holds, the recommendation's own address — the bot, the bot
/// version, the locale and the job's id — and which of its two artifacts this is.
///
/// ONE place states the form, so the address [`bot_recommendation_artifact_url`] signs and
/// the request `crate::service` claims back cannot disagree about it (see
/// [`addressed_bot_recommendation_artifact`]).
#[must_use]
pub fn bot_recommendation_artifact_path(
    bot_id: &str,
    bot_version: &str,
    locale_id: &str,
    bot_recommendation_id: &str,
    artifact: BotRecommendationArtifact,
) -> String {
    format!(
        "/{BOT_RECOMMENDATION_ARTIFACT_PATH_SEGMENT}/{account}/{bot_id}/{bot_version}/{locale_id}/{bot_recommendation_id}/{name}{BOT_RECOMMENDATION_ARTIFACT_PATH_SUFFIX}",
        account = ::engine::emulator_account_id(),
        name = artifact.path_name(),
    )
}

/// The artifact `path` addresses, or `None` when it addresses none.
///
/// Read from the SAME parts [`bot_recommendation_artifact_path`] lays out: the published
/// segment, this emulator's account, the recommendation's whole address — with its ids of the
/// modelled `Id` shape (len 10..10, pattern `^[0-9a-zA-Z]+$`,
/// `smithy_query(query="shape",shape="Id")`) — and one of the two artifact names. Whether a
/// job is HELD at that address is not decided here but where the jobs are, so a URL for a
/// recommendation this store has dropped is answered as the artifact it no longer holds.
#[must_use]
pub fn addressed_bot_recommendation_artifact(
    path: &str,
) -> Option<AddressedBotRecommendationArtifact> {
    let rest = path.strip_prefix(&format!("/{BOT_RECOMMENDATION_ARTIFACT_PATH_SEGMENT}/"))?;
    let mut parts = rest.split('/');
    let account = parts.next()?;
    if account != ::engine::emulator_account_id() {
        return None;
    }
    let bot_id = parts.next()?;
    let bot_version = parts.next()?;
    let locale_id = parts.next()?;
    let bot_recommendation_id = parts.next()?;
    let object = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let modelled_id =
        |id: &str| id.len() == 10 && id.bytes().all(|byte| byte.is_ascii_alphanumeric());
    if !modelled_id(bot_id) || !modelled_id(bot_recommendation_id) || locale_id.is_empty() {
        return None;
    }
    let artifact = BotRecommendationArtifact::from_path_name(
        object.strip_suffix(BOT_RECOMMENDATION_ARTIFACT_PATH_SUFFIX)?,
    )?;
    Some(AddressedBotRecommendationArtifact {
        bot_id: bot_id.to_string(),
        bot_version: bot_version.to_string(),
        locale_id: locale_id.to_string(),
        bot_recommendation_id: bot_recommendation_id.to_string(),
        artifact,
    })
}

/// Whether `path` addresses a recommendation artifact at all — the published segment it
/// opens with, under the same contract as [`addresses_export_archive`].
#[must_use]
pub fn addresses_bot_recommendation_artifact(path: &str) -> bool {
    path.trim_start_matches('/')
        .split('/')
        .next()
        .is_some_and(|segment| segment == BOT_RECOMMENDATION_ARTIFACT_PATH_SEGMENT)
}

/// The address `DescribeBotRecommendation` reports for one of a job's artifacts, pre-signed
/// against the base URL this emulator is reached on, or `None` for a request that cannot be
/// signed.
///
/// Signed through the framework's own URL signer, exactly as an export's archive is
/// announced ([`export_archive_url`]): the signature names the `GET`, the path it was minted
/// for and the instant it stops verifying, and the host is the host the caller reached this
/// service on rather than one only AWS serves.
#[must_use]
pub fn bot_recommendation_artifact_url(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    recommendation: &BotRecommendation,
    artifact: BotRecommendationArtifact,
) -> Option<String> {
    let path = bot_recommendation_artifact_path(
        &recommendation.bot_id,
        &recommendation.bot_version,
        &recommendation.locale_id,
        &recommendation.bot_recommendation_id,
        artifact,
    );
    let request = smithy_server_runtime::SignedUrlRequest::new(
        smithy_server_runtime::http::Method::GET,
        ctx.identity().signing_name(),
        &path,
    );
    match ctx
        .url_signer()
        .sign(request, BOT_RECOMMENDATION_ARTIFACT_URL_EXPIRY)
    {
        Ok(signed) => Some(signed.as_str().to_string()),
        Err(error) => {
            ::tracing::warn!(
                %error,
                "a bot recommendation artifact URL could not be signed"
            );
            None
        }
    }
}

/// The zip holding the definition of the bot locale a recommendation proposes: the locale
/// itself and one document per recommended intent, carrying the utterances the transcripts
/// recorded for it.
///
/// The tree is the one `CreateExport` writes for a bot locale (see
/// [`super::export_archive`]), so what a caller downloads here is an archive this emulator
/// also imports. Every name a path is built from goes through that module's own sanitiser
/// ([`path_segment`]), so a name read out of a caller's transcripts addresses one entry of
/// the tree and nothing outside it.
pub fn recommended_bot_locale_archive(
    locale_id: &str,
    intents: &[RecommendedIntent],
) -> Result<::bytes::Bytes, ExportArchiveRefused> {
    let mut files = vec![
        ExportArchiveFile {
            path: EXPORT_ARCHIVE_MANIFEST.to_string(),
            document: rendered(&manifest(
                BOT_RECOMMENDATION_ARCHIVE_FILE_FORMAT,
                EXPORT_RESOURCE_TYPE_BOT_LOCALE,
            ))?,
        },
        ExportArchiveFile {
            path: format!(
                "{BOT_LOCALES_DIRECTORY}/{locale}/{BOT_LOCALE_DEFINITION_FILE}",
                locale = path_segment(locale_id),
            ),
            document: rendered(&::serde_json::json!({
                "identifier": locale_id,
                "name": locale_name(locale_id).unwrap_or(locale_id),
            }))?,
        },
    ];
    for intent in intents {
        files.push(ExportArchiveFile {
            path: format!(
                "{BOT_LOCALES_DIRECTORY}/{locale}/{INTENTS_DIRECTORY}/{name}/{INTENT_DEFINITION_FILE}",
                locale = path_segment(locale_id),
                name = path_segment(&intent.intent_name),
            ),
            document: rendered(&::serde_json::json!({
                "name": intent.intent_name,
                "identifier": intent.intent_id,
                "sampleUtterances": intent
                    .sample_utterances
                    .iter()
                    .map(|utterance| ::serde_json::json!({ "utterance": utterance }))
                    .collect::<Vec<::serde_json::Value>>(),
            }))?,
        });
    }
    export_archive_bytes(&files)
}

/// The zip holding the transcripts a recommendation was read from: one entry per transcript,
/// under the intent the source recorded it for.
pub fn associated_transcripts_archive(
    transcripts: &[(Option<String>, String)],
) -> Result<::bytes::Bytes, ExportArchiveRefused> {
    let entries: Vec<::serde_json::Value> = transcripts
        .iter()
        .map(|(intent_name, transcript)| {
            ::serde_json::json!({
                "intentName": intent_name,
                "transcript": transcript,
            })
        })
        .collect();
    let files = vec![ExportArchiveFile {
        path: ASSOCIATED_TRANSCRIPTS_FILE.to_string(),
        document: rendered(&::serde_json::json!({ "transcripts": entries }))?,
    }];
    export_archive_bytes(&files)
}

/// One definition document as the text an archive carries it as.
fn rendered(document: &::serde_json::Value) -> Result<String, ExportArchiveRefused> {
    ::serde_json::to_string_pretty(document).map_err(|_| ExportArchiveRefused::Unwritable)
}
