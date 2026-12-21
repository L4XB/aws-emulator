// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the RULE that `DescribeVoices` reports every voice Amazon Polly
//! publishes — each with its own language and the COMPLETE set of engines that voice
//! runs on — so a client discovers the generative voices and the `Engine` filter selects
//! a voice exactly when synthesis accepts that voice on that engine.
//!
//! The rule is checked over a TABLE that spans the class rather than the voices one
//! report quotes: generative-only voices in six different languages, one of them
//! bilingual, voices that run the generative engine beside an older one, and voices that
//! run no generative engine at all — plus the whole listing against the catalog the
//! service seeds, so a voice dropped from the listing fails here too.
//!
//! The expected rows name the AWS "Available voices" table linked from
//! `SynthesizeSpeech$Engine`'s documentation as their source (the member list comes from
//! `smithy_query(query="shape", shape="Voice,Engine")`: `Voice$SupportedEngines`
//! "specifies which engines ... are supported by a given voice", over the `Engine`
//! enumeration `[standard, neural, long-form, generative]`).

use std::collections::BTreeSet;

use service_com_amazonaws_polly_parrot_v1::ops::types::ENGINE_VALUES;
use service_com_amazonaws_polly_parrot_v1::state::VOICE_CATALOG;

use crate::lexicons_and_speech::{error_code, ids, voices, Polly};
use crate::voice_catalog::engines_of;

/// One expected row: the voice's id, its default language and that language's English
/// name, the languages it speaks BESIDE that one, and every engine the voice runs on —
/// in the one order this service reports engines in.
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

/// The rows the rule is checked over, from the AWS "Available voices" table: six
/// generative-only voices in five languages, one of them a bilingual voice, two voices
/// that run generative beside an older engine, and two voices with no generative engine,
/// which is the other side of the rule.
const TABLE: [Row; 11] = [
    ("Kenneth", "en-US", "US English", &[], &["generative"]),
    ("Curtis", "en-AU", "Australian English", &[], &["generative"]),
    ("Tina", "de-DE", "German", &[], &["generative"]),
    ("Hyunduk", "ko-KR", "Korean", &[], &["generative"]),
    ("Leo", "pt-BR", "Brazilian Portuguese", &[], &["generative"]),
    ("Arjun", "en-IN", "Indian English", &["hi-IN"], &["generative"]),
    // A row no report quoted: a generative-only voice of a language whose other voices
    // run older engines.
    ("Lennart", "de-DE", "German", &[], &["generative"]),
    ("Russell", "en-AU", "Australian English", &[], &["generative", "standard"]),
    ("Suvi", "fi-FI", "Finnish", &[], &["generative", "neural"]),
    ("Geraint", "en-GB-WLS", "Welsh English", &[], &["standard"]),
    ("Jitka", "cs-CZ", "Czech", &[], &["neural"]),
];

/// RULE: a voice Amazon Polly publishes is reported by `DescribeVoices` with its own
/// language and the complete set of engines it runs on — no published voice is withheld
/// from the listing, and no engine a voice runs on is dropped from its
/// `SupportedEngines`.
#[tokio::test]
async fn every_offered_voice_is_reported_with_every_engine_it_runs_on() {
    let polly = Polly::new();
    let all = voices(&polly, "").await;

    for (id, language_code, language_name, additional, engines) in TABLE {
        let voice = all
            .iter()
            .find(|voice| voice["Id"].as_str() == Some(id))
            .unwrap_or_else(|| panic!("case {id:?}: the listing must report this voice"));
        assert_eq!(
            voice["LanguageCode"].as_str(),
            Some(language_code),
            "case {id:?}: wrong LanguageCode, got {voice:?}"
        );
        assert_eq!(
            voice["LanguageName"].as_str(),
            Some(language_name),
            "case {id:?}: wrong LanguageName, got {voice:?}"
        );
        assert_eq!(
            voice.get("AdditionalLanguageCodes").cloned(),
            (!additional.is_empty()).then(|| serde_json::json!(additional)),
            "case {id:?}: wrong AdditionalLanguageCodes, got {voice:?}"
        );
        assert_eq!(
            engines_of(voice),
            engines.iter().map(|e| (*e).to_string()).collect::<Vec<_>>(),
            "case {id:?}: wrong SupportedEngines, got {voice:?}"
        );
    }

    // The same rule over the whole surface: every published row of the seeded catalog is
    // reported, so no voice of it — generative or otherwise — is held back from a client
    // enumerating voices.
    let published: BTreeSet<String> = VOICE_CATALOG
        .iter()
        .filter(|voice| voice.published)
        .map(|voice| voice.id.to_string())
        .collect();
    let reported = ids(&all);
    assert_eq!(
        reported, published,
        "case \"unfiltered\": the listing must be the published catalog, missing {:?}, \
         unpublished {:?}",
        published.difference(&reported).collect::<Vec<_>>(),
        reported.difference(&published).collect::<Vec<_>>()
    );
    let generative = published
        .iter()
        .filter(|id| {
            all.iter()
                .find(|voice| voice["Id"].as_str() == Some(id.as_str()))
                .is_some_and(|voice| engines_of(voice).iter().any(|e| e == "generative"))
        })
        .count();
    assert!(
        generative >= TABLE.len(),
        "the listing must report the service's generative voices, got {generative}"
    );
}

/// RULE: the `Engine` filter selects the voices whose reported `SupportedEngines` carry
/// that engine, and the listing is the same state synthesis checks a request against —
/// so for every modelled engine, a voice is in the filtered listing exactly when
/// `SynthesizeSpeech` accepts that voice on that engine.
#[tokio::test]
async fn the_engine_filter_selects_exactly_the_voices_synthesis_accepts() {
    let polly = Polly::new();

    for engine in ENGINE_VALUES {
        let filtered = ids(&voices(&polly, &format!("?Engine={engine}")).await);
        for (id, _, _, _, engines) in TABLE {
            let expected = engines.contains(engine);
            assert_eq!(
                filtered.contains(id),
                expected,
                "case {id:?}/{engine:?}: the filter must report this voice iff it runs on \
                 the engine, got {}",
                filtered.contains(id)
            );

            let response = polly
                .synthesize(&serde_json::json!({
                    "Text": "hi",
                    "VoiceId": id,
                    "Engine": engine,
                    "OutputFormat": "mp3",
                }))
                .await;
            if expected {
                assert_eq!(
                    response.status().as_u16(),
                    200,
                    "case {id:?}/{engine:?}: the listing reports this engine, so synthesis \
                     must accept it, body {:?}",
                    String::from_utf8_lossy(response.body())
                );
            } else {
                assert_eq!(
                    (response.status().as_u16(), error_code(&response)),
                    (400, "ValidationException".to_string()),
                    "case {id:?}/{engine:?}: an engine the listing does not report must be \
                     refused, body {:?}",
                    String::from_utf8_lossy(response.body())
                );
            }
        }
    }

    // A generative voice is discoverable through the filter a client probing for the
    // engine uses: the generative listing is a large share of the catalog, and every row
    // of it reports that engine.
    let generative = voices(&polly, "?Engine=generative").await;
    assert!(
        generative.len() > TABLE.len(),
        "the generative listing must carry the service's generative voices, got {}",
        generative.len()
    );
    for voice in &generative {
        assert!(
            engines_of(voice).iter().any(|e| e == "generative"),
            "case \"?Engine=generative\": voice {:?} does not run on it",
            voice["Id"]
        );
    }
}
