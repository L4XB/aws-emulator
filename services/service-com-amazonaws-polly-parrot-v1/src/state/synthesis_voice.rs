// SPDX-License-Identifier: CC0-1.0

//! WHICH VOICE a synthesis request's `VoiceId` names — the one resolution every
//! synthesis path shares.
//!
//! `VoiceId` on a synthesis path identifies a voice of the ACCOUNT AND REGION the
//! request was signed for, and such a voice comes from either of two places: the voices
//! Amazon Polly provides (the seeded catalog, [`crate::state::VOICE_CATALOG`]) and the
//! ones `CreateVoice` made in that Region (the custom-voice store,
//! [`crate::state::custom_voices`]), whose ids Amazon Polly mints as "`vc-` followed by
//! hexadecimal characters" (`Voice$Id`) and which no published list of voice names
//! carries. So the STORE decides what the id names: an id neither place holds is the
//! modelled `ResourceNotFoundException` the synthesis operations declare, and one that is
//! held is the voice the request is served with.
//!
//! The two kinds of voice report different members, but synthesis needs the same four
//! things of either, so both project onto [`SynthesisVoice`]: the language the text is
//! read in when the request selects none, the engines the voice is offered on, the gender
//! that decides its timbre — a custom voice has none, "Custom voices don't include this
//! field" (`Voice$Gender`) — and the status it is in, which only a custom voice has: a
//! voice Amazon Polly provides is always ready, while a custom one is usable only once it
//! reaches `active` ("For a custom voice, the voice isn't in the status that the
//! operation requires" — `ConflictException`).

use std::time::SystemTime;

use super::{
    ComAmazonawsPollyParrotV1State, StoredCustomVoice, StoredVoice, CUSTOM_VOICE_ENGINES,
    VOICE_STATUS_ACTIVE,
};

/// One voice of this account and Region, as a synthesis request reads it.
///
/// Built from whichever store holds the voice, so no synthesis path reads a voice's
/// language, engines or timbre from anywhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SynthesisVoice {
    /// The voice's own `LanguageCode`: the language the text is read in when the request
    /// selects none ("If a bilingual voice is used and no language code is specified,
    /// Amazon Polly uses the default language of the bilingual voice").
    pub language_code: String,
    /// `Voice$Gender`, which decides the timbre of the speech — `None` for a custom
    /// voice, which has no gender to read.
    pub gender: Option<String>,
    /// The `Engine` values the voice is offered on (`Voice$SupportedEngines`), which is
    /// what narrows the engine a request may name.
    pub supported_engines: Vec<String>,
    /// The voice's `VoiceStatus`, for the kind of voice that has one; `None` for a voice
    /// Amazon Polly provides, which is not a resource with a lifecycle.
    pub status: Option<String>,
}

impl SynthesisVoice {
    /// Whether this voice is available on `engine`.
    #[must_use]
    pub fn supports_engine(&self, engine: &str) -> bool {
        self.supported_engines.iter().any(|offered| offered == engine)
    }

    /// Whether this voice is in the status synthesis requires.
    ///
    /// A voice Amazon Polly provides has no status and is always ready; a custom voice is
    /// ready once it is `active` and in no other status — while it is still being created,
    /// and if its creation failed, it is a voice the request conflicts with rather than a
    /// voice that can speak.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.status
            .as_deref()
            .is_none_or(|status| status == VOICE_STATUS_ACTIVE)
    }
}

impl From<&StoredVoice> for SynthesisVoice {
    fn from(stored: &StoredVoice) -> Self {
        Self {
            language_code: stored.language_code.to_string(),
            gender: Some(stored.gender.to_string()),
            supported_engines: stored
                .supported_engines
                .iter()
                .map(|engine| (*engine).to_string())
                .collect(),
            // A voice the service provides carries no `Status`: "Voices that Amazon Polly
            // provides don't include this field."
            status: None,
        }
    }
}

impl From<&StoredCustomVoice> for SynthesisVoice {
    fn from(stored: &StoredCustomVoice) -> Self {
        Self {
            language_code: stored.language_code.clone(),
            // "Custom voices don't include this field" (`Voice$Gender`), so there is no
            // gender to read and the speech is given the timbre a voice of neither
            // gender gets.
            gender: None,
            supported_engines: CUSTOM_VOICE_ENGINES
                .iter()
                .map(|engine| (*engine).to_string())
                .collect(),
            status: Some(stored.status.clone()),
        }
    }
}

impl ComAmazonawsPollyParrotV1State {
    /// The voice `voice_id` names for a request signed for `region`, or `None` when
    /// neither the provided catalog nor that Region's custom voices hold one under that
    /// id — which is what makes such a request the modelled "not found".
    ///
    /// `&mut self`, for the same reason [`ComAmazonawsPollyParrotV1State::settled_custom_voice`]
    /// takes it: reading a custom voice materialises the status transition the clock
    /// already owed it ([`settle_voice_status`]), a write that was due at `now` whether or
    /// not anybody called.
    ///
    /// The provided catalog is consulted first, because it is the one store whose ids the
    /// model declares; a minted `CustomVoiceId` matches `^vc-[0-9a-f]+$` and no voice name
    /// does, so the two sets of ids cannot collide and the order decides nothing else.
    pub fn settled_synthesis_voice(
        &mut self,
        region: &str,
        voice_id: &str,
        now: SystemTime,
    ) -> Option<SynthesisVoice> {
        if let Some(provided) = self.voice(voice_id) {
            return Some(SynthesisVoice::from(provided));
        }
        // Through the one read of a stored custom voice, so the clock-settlement a read
        // makes lives where every other read of one makes it.
        self.settled_custom_voice(region, voice_id, now)
            .map(SynthesisVoice::from)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use super::*;
    use crate::state::{PendingVoiceStatus, VOICE_STATUS_FAILED, VOICE_STATUS_PENDING};

    /// A stored custom voice of `region`, in `status`, with nothing owed by the clock.
    fn stored_custom(voice_id: &str, language_code: &str, status: &str) -> StoredCustomVoice {
        StoredCustomVoice {
            voice_id: voice_id.to_string(),
            name: "Narrator".to_string(),
            language_code: language_code.to_string(),
            voice_arn: ::engine::emulator_arn("polly", "us-east-1", &format!("voice/{voice_id}")),
            creation_time: SystemTime::UNIX_EPOCH,
            status: status.to_string(),
            status_reason: None,
            recordings: Vec::new(),
            customer_managed_encryption: None,
            client_token: None,
            tags: BTreeMap::new(),
            pending_status: None,
        }
    }

    /// RULE: a synthesis `VoiceId` resolves against the voices of the account and Region
    /// the request was signed for — the provided catalog and that Region's custom voices —
    /// and names nothing otherwise.
    ///
    /// The rows differ along the kind of voice, the Region it lives in and the form of the
    /// id, which is what the rule generalises over.
    #[test]
    fn a_voice_id_names_a_voice_of_this_account_and_region_or_nothing() {
        let mut state = ComAmazonawsPollyParrotV1State::default();
        state.store_custom_voice("us-east-1", stored_custom("vc-0123456789", "en-US", VOICE_STATUS_ACTIVE));
        state.store_custom_voice("eu-west-1", stored_custom("vc-abcdefabcd", "de-DE", VOICE_STATUS_ACTIVE));
        let now = SystemTime::UNIX_EPOCH;

        // (case, region, id, the language the resolved voice reads in)
        let rows: [(&str, &str, &str, Option<&str>); 8] = [
            ("a provided voice", "us-east-1", "Joanna", Some("en-US")),
            ("a provided voice in another Region", "eu-west-1", "Joanna", Some("en-US")),
            ("another provided voice", "us-east-1", "Marlene", Some("de-DE")),
            ("a custom voice of this Region", "us-east-1", "vc-0123456789", Some("en-US")),
            ("a custom voice of another Region", "eu-west-1", "vc-abcdefabcd", Some("de-DE")),
            ("a custom voice of the wrong Region", "us-east-1", "vc-abcdefabcd", None),
            ("a custom id nothing was created under", "us-east-1", "vc-ffffffffff", None),
            ("a name no voice carries", "us-east-1", "Nobody", None),
        ];
        for (case, region, voice_id, language) in rows {
            let resolved = state.settled_synthesis_voice(region, voice_id, now);
            assert_eq!(
                resolved.as_ref().map(|voice| voice.language_code.as_str()),
                language,
                "case {case:?} ({voice_id:?} in {region:?}): wrong resolution, got {resolved:?}"
            );
        }
    }

    /// RULE: a voice Amazon Polly provides reports its gender and its own engines and is
    /// always ready; a custom voice reports no gender, the engines custom voices are
    /// offered on, and is ready only in `active`.
    #[test]
    fn what_synthesis_reads_of_a_voice_follows_the_kind_of_voice_it_is() {
        let mut state = ComAmazonawsPollyParrotV1State::default();
        for (id, status) in [
            ("vc-00000000aa", VOICE_STATUS_ACTIVE),
            ("vc-00000000bb", VOICE_STATUS_PENDING),
            ("vc-00000000cc", VOICE_STATUS_FAILED),
        ] {
            state.store_custom_voice("us-east-1", stored_custom(id, "en-US", status));
        }
        let now = SystemTime::UNIX_EPOCH;

        let provided = state
            .settled_synthesis_voice("us-east-1", "Joanna", now)
            .expect("a provided voice resolves");
        assert_eq!(
            (provided.gender.as_deref(), provided.status.as_deref()),
            (Some("Female"), None),
            "a provided voice reports its gender and no status, got {provided:?}"
        );
        assert!(
            provided.is_ready() && provided.supports_engine("standard"),
            "a provided voice is ready and offered on its own engines, got {provided:?}"
        );

        // (case, id, ready?)
        for (case, id, ready) in [
            ("active", "vc-00000000aa", true),
            ("still being created", "vc-00000000bb", false),
            ("failed to be created", "vc-00000000cc", false),
        ] {
            let custom = state
                .settled_synthesis_voice("us-east-1", id, now)
                .expect("a stored custom voice resolves");
            assert_eq!(
                custom.is_ready(),
                ready,
                "case {case:?}: expected ready={ready}, got {custom:?}"
            );
            assert_eq!(
                custom.gender, None,
                "case {case:?}: a custom voice has no gender, got {custom:?}"
            );
            assert!(
                custom.supports_engine(CUSTOM_VOICE_ENGINES[0])
                    && !custom.supports_engine("standard"),
                "case {case:?}: a custom voice is offered on the custom-voice engines alone, \
                 got {custom:?}"
            );
        }
    }

    /// RULE: resolving a custom voice materialises the status the clock already owes it,
    /// and never one that is not yet due — the same settlement every other read of a
    /// custom voice makes.
    #[test]
    fn resolution_settles_the_status_the_clock_already_owes() {
        let due_at = SystemTime::UNIX_EPOCH + Duration::from_secs(30);
        for (case, now, ready) in [
            ("before the voice is owed active", SystemTime::UNIX_EPOCH, false),
            ("at the instant it is owed", due_at, true),
            ("after it is owed", due_at + Duration::from_secs(1), true),
        ] {
            let mut state = ComAmazonawsPollyParrotV1State::default();
            let mut voice = stored_custom("vc-0123456789", "en-US", VOICE_STATUS_PENDING);
            voice.pending_status = Some(PendingVoiceStatus {
                due_at,
                status: VOICE_STATUS_ACTIVE.to_string(),
                reason: None,
            });
            state.store_custom_voice("us-east-1", voice);
            let resolved = state
                .settled_synthesis_voice("us-east-1", "vc-0123456789", now)
                .expect("a stored custom voice resolves");
            assert_eq!(
                resolved.is_ready(),
                ready,
                "case {case:?}: expected ready={ready}, got {resolved:?}"
            );
        }
    }
}
