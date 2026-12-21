Issue-Source: trace-sweep-divergence
Issue-Trace: polly-catalog-describe-voices
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: polly-catalog-describe-voices
Issue-Shape-Id: com.amazonaws.polly#Parrot_v1
Issue-Key: polly|DescribeVoices|2xx->2xx|$.Voices[Name="Arjun"]
Issue-Key: polly|DescribeVoices|2xx->2xx|$.Voices[Name="Carlos"]
Issue-Key: polly|DescribeVoices|2xx->2xx|$.Voices[Name="Carolina"]
Issue-Key: polly|DescribeVoices|2xx->2xx|$.Voices[Name="Curtis"]
Issue-Key: polly|DescribeVoices|2xx->2xx|$.Voices[Name="Hyunduk"]
Issue-Key: polly|DescribeVoices|2xx->2xx|$.Voices[Name="Kenneth"]
Issue-Key: polly|DescribeVoices|2xx->2xx|$.Voices[Name="Kiara"]
Issue-Key: polly|DescribeVoices|2xx->2xx|$.Voices[Name="Leo"]
Issue-Key: polly|DescribeVoices|2xx->2xx|$.Voices[Name="Nate"]
Issue-Key: polly|DescribeVoices|2xx->2xx|$.Voices[Name="Russell"].SupportedEngines[*]
Issue-Key: polly|DescribeVoices|2xx->2xx|$.Voices[Name="Suvi"].SupportedEngines[*]
Issue-Key: polly|DescribeVoices|2xx->2xx|$.Voices[Name="Tina"]
Issue-Finder-Service: com.amazonaws.polly#Parrot_v1
Issue-Trace-Services: com.amazonaws.polly#Parrot_v1
Issue-Commit: 3817d0f464e9f2578aea8599e25da720f0ccb8a1

# Polly DescribeVoices hides the generative voice catalog: generative-only voices are unlisted and listed voices under-report SupportedEngines

> _Note: this issue was identified against the code base at commit `3817d0f464e9f2578aea8599e25da720f0ccb8a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVoices

## Description
Cause 1 of 1: the provided-voice catalog DescribeVoices serves has no generative coverage — the generative-only voices are deliberately withheld from the listing, and two voices that AWS reports as generative-capable report only their older engines (fixture polly-catalog-describe-voices, step task#1).

AWS: DescribeVoices "Returns the list of voices: the voices that Amazon Polly provides and the custom voices in your account" and its response is the set a client picks a VoiceId from — "When synthesizing speech (SynthesizeSpeech), you provide the voice ID for the voice you want from the list of voices returned by DescribeVoices" (Smithy: com.amazonaws.polly#DescribeVoices, GET /v1/voices, 200, output DescribeVoicesOutput$Voices -> VoiceList). Voice$SupportedEngines "Specifies which engines (standard, neural, long-form or generative) are supported by a given voice" and Engine is the enum [standard, neural, long-form, generative] (Smithy: com.amazonaws.polly#Voice, com.amazonaws.polly#Engine). The model declares no notion of a voice that exists but is not listed: every voice the service offers for synthesis is reported here, with its own LanguageCode/LanguageName/Gender and the full set of engines it runs on. The recorded response (status 200, recorded behavior only for the catalog's contents) reports the generative-only voices as ordinary members of the list and reports the generative engine on voices that also run on an older engine.

Emulator: the 200 response omits every generative-only voice and drops the generative engine from two listed voices. Missing entries in the replayed response: Kenneth, Nate, Tina, Carlos, Hyunduk, Carolina, Leo, Arjun, Kiara and Curtis — each present in the recording as a full Voice (e.g. Kenneth: Gender Male, LanguageCode en-US, LanguageName "US English", SupportedEngines [generative]) and absent entirely from the emulator's list. Under-reported entries: Russell is served SupportedEngines [standard] where the recording reports [generative, standard], and Suvi is served [neural] where the recording reports [generative, neural] (the engine ORDER the emulator uses already matches the recording — generative first — so the divergence is membership, not ordering). The withholding is intentional in the code: services/service-com-amazonaws-polly-parrot-v1/src/state.rs keeps the generative-only rows in a second table, UNLISTED_VOICES, documented as "NOT reported by DescribeVoices" and consulted only when resolving a VoiceId a request names, while VOICE_CATALOG (the table DescribeVoices reads) carries Russell with &["standard"] and Suvi with &["neural"]. The split also disagrees with the recording on some of those voices' own attributes — the recording has Nate as en-US "US English", Tina as de-DE "German" and Carolina as pt-BR "Brazilian Portuguese", where the unlisted table has them as en-AU, en-US and es-MX — so the rows cannot simply be moved across; each voice's language must be the one AWS reports for it.

Why: DescribeVoices is the discovery call a client builds its voice picker and its engine choice from. A client enumerating voices sees no generative voice at all, and a client calling DescribeVoices with Engine=generative gets a list missing twelve voices, so it concludes those voices and that engine are unavailable and never issues the SynthesizeSpeech/StartSpeechSynthesisTask call it would have made — even though this same emulator resolves those very VoiceIds when a request names one directly. Any voice-selection UI or capability probe driven off this response is silently wrong about which engines the service offers.

Fix: the service's voice state — the seeded provided catalog read by the DescribeVoices handler. The catalog the handler lists must be the whole set of voices the service offers (VOICE_CATALOG plus the rows currently quarantined in UNLISTED_VOICES, each carrying the language and engines AWS reports for it), and the SupportedEngines of a listed voice must carry every engine that voice runs on, so the Engine= filter selects the generative voices rather than an empty-ish subset. The handler's filtering and engine-ordering logic itself is already correct; it is the data it reads, and the two-table split that hides half of it, that diverge.

Traces: polly-catalog-describe-voices#task#1 (DescribeVoices, expected 200 / actual 200, body divergence on $.Voices).

Related open issues (none of which cover this): 20261217T001221Z-polly-startspeechsynthesistask-serializes-synthesistask-creationtime-in-a-shape.md and 20261030T071447Z-polly-synthesizespeech-output-stream-diverges-from-the-rendered.md concern other operations' response bodies.

## Evidence
Fixture polly-catalog-describe-voices, step task#1, DescribeVoices (GET /v1/voices). Expected status 200, actual status 200; the body diverges.

Missing from $.Voices (expected present, got None):
  Kenneth  {Gender: Male,   LanguageCode: en-US, LanguageName: US English,             SupportedEngines: [generative]}
  Nate     {Gender: Male,   LanguageCode: en-US, LanguageName: US English,             SupportedEngines: [generative]}
  Tina     {Gender: Female, LanguageCode: de-DE, LanguageName: German,                 SupportedEngines: [generative]}
  Carlos   {Gender: Male,   LanguageCode: es-US, LanguageName: US Spanish,             SupportedEngines: [generative]}
  Hyunduk  {Gender: Male,   LanguageCode: ko-KR, LanguageName: Korean,                 SupportedEngines: [generative]}
  Carolina {Gender: Female, LanguageCode: pt-BR, LanguageName: Brazilian Portuguese,   SupportedEngines: [generative]}
  Leo      {Gender: Male,   LanguageCode: pt-BR, LanguageName: Brazilian Portuguese,   SupportedEngines: [generative]}
  ... and Arjun, Kiara, Curtis (same class: generative-only voices)

Wrong SupportedEngines:
  $.Voices[Name="Russell"].SupportedEngines[0]: expected 'generative', got 'standard'
  $.Voices[Name="Russell"].SupportedEngines[1]: expected 'standard', got None   => expected [generative, standard], got [standard]
  $.Voices[Name="Suvi"].SupportedEngines[0]:    expected 'generative', got 'neural'
  $.Voices[Name="Suvi"].SupportedEngines[1]:    expected 'neural', got None      => expected [generative, neural], got [neural]

Source of the divergence in the checkout:
  services/service-com-amazonaws-polly-parrot-v1/src/state.rs:904-1021  VOICE_CATALOG (the table DescribeVoices reads) — line 927 Russell &["standard"], line 1000 Suvi &["neural"]
  services/service-com-amazonaws-polly-parrot-v1/src/state.rs:1035-1046 UNLISTED_VOICES — the ten generative-only voices, documented "NOT reported by DescribeVoices"
  services/service-com-amazonaws-polly-parrot-v1/src/ops/describe_voices.rs:255-270 the handler lists guard.voices (VOICE_CATALOG) only

Model references: smithy_query(query="operation", operation="DescribeVoices") -> output Voices: VoiceList, http GET /v1/voices 200; smithy_query(query="shape", shape="Voice,Engine") -> Voice$SupportedEngines: EngineList, Engine enum [standard, neural, long-form, generative].

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture polly-catalog-describe-voices, step task#1 issues DescribeVoices (GET /v1/voices) with no Engine/LanguageCode filter.
3. Compare the returned $.Voices against the recorded response: the ten generative-only voices (Kenneth, Nate, Tina, Carlos, Hyunduk, Carolina, Leo, Arjun, Kiara, Curtis) are absent, and Russell/Suvi come back without 'generative' in SupportedEngines.
4. Equivalently, call DescribeVoices with Engine=generative: the emulator's list omits those twelve voices, so no generative-only voice can be discovered even though SynthesizeSpeech accepts those same VoiceIds.
