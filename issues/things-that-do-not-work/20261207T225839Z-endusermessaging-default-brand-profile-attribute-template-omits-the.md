Issue-Source: trace-sweep-divergence
Issue-Trace: endusermessaging-brand-profile-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: endusermessaging-brand-profile-lifecycle
Issue-Shape-Id: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Key: endusermessaging|ListBrandProfileAttributes|2xx->2xx|$.brandProfileAttributes[*]
Issue-Commit: e1397796554d03d8e6fbfe6ae6ef7bd5904c042d

# endusermessaging default brand-profile attribute template omits the Sender ID attribute, shifting ListBrandProfileAttributes

> _Note: this issue was identified against the code base at commit `e1397796554d03d8e6fbfe6ae6ef7bd5904c042d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBrandProfileAttributes

## Description
1 net-new cause. The open issue 20261117T042000Z-endusermessaging-createbrandprofile-attributescreated-undercounts-the-service-default-attribute.md covers the COUNT side of the same seed (CreateBrandProfile.attributesCreated reporting 24 where the recordings report 25) and the replay report marks that cluster as owned by it; it does NOT carry this ListBrandProfileAttributes step's replay key and the replay report marks this cluster neither owned nor stub-blocked, so the list-projection side is filed here and named against that issue rather than described as unrelated. The now-resolved 20261129T162012Z-endusermessaging-listbrandprofileattributes-pages-back-only-part-of-the.md does not cover it either: a resolved issue never covers a live failure, and the seed is still one slot short.

Cause 1 of 1: the service's default brand-profile attribute template is seeded one slot short — the 'Sender ID' default attribute is absent — so ListBrandProfileAttributes pages back a template whose entries from that name onward are shifted by one and whose last entry is missing.
AWS: Smithy (com.amazonaws.endusermessaging#EndUserMessaging, restJson1): ListBrandProfileAttributes GET /v1/brand-profiles/{brandProfileId}/attributes -> 200; output member brandProfileAttributes targets BrandProfileAttributeSummaryList, @required, @length(0..100), paginated (inputToken/outputToken nextToken, pageSize maxResults, items brandProfileAttributes). The model does not enumerate the default attribute template, so for its contents: recorded behavior only — a freshly created brand profile's ListBrandProfileAttributes answer pages back the service's default attribute template in attributeName sort order, and that template includes a 'Sender ID' attribute with attributeType TEXT and category MESSAGING_USE_CASE, sorting between 'Sample Message 1' and 'State'. The requirement is that the listing report the service's whole default template, each entry with the attributeName, attributeType and category the service gives it, in attributeName order — not any one recording's literal element index.
Emulator: 200, but the entry the recording has at that position is absent: the element where 'Sender ID' (TEXT, MESSAGING_USE_CASE) is expected is instead 'State' (TEXT, BUSINESS_ADDRESS), i.e. the following slot, because the seed holds 24 slots rather than 25 and omits 'Sender ID' entirely. The omission is deliberate in the source: services/service-com-amazonaws-endusermessaging-endusermessaging/src/state/brand_profile_attributes.rs documents at the DEFAULT_BRAND_PROFILE_ATTRIBUTES table that 'one further default attribute the service's answer reports between Sample Message 1 and State is left out because its name, type and category are not evidenced anywhere'. This replay step is that evidence: the recorded response names it 'Sender ID', attributeType TEXT, category MESSAGING_USE_CASE.
Why: a client that creates a brand profile and then lists its attributes to build its own view of the profile never sees the 'Sender ID' slot, so it cannot show, fill or validate it; every attribute at or after that name appears at a different index than on AWS, so any client that pages the list positionally reads one attribute as another. Because the per-name readers and writers key on attributeName, GetBrandProfileAttribute / UpdateBrandProfileAttribute / DeleteBrandProfileAttribute for 'Sender ID' are refused with ResourceNotFoundException (404) on a default attribute AWS provisions at create time, and CreateBrandProfileAttributes would accept a create of it as a brand-new name where AWS answers a ConflictException. The same short seed is what makes CreateBrandProfile.attributesCreated report one less than AWS.
Fix: the default-attribute seed in this service's state — the DEFAULT_BRAND_PROFILE_ATTRIBUTES table and default_brand_profile_attributes() that installs it, consumed by the CreateBrandProfile handler — must include the 'Sender ID' slot (attributeType TEXT, category MESSAGING_USE_CASE) in attributeName order between 'Sample Message 1' and 'State', so that the listing, the per-name readers/writers and attributesCreated all report the service's complete default template by construction.
Traces: endusermessaging-brand-profile-lifecycle#task#4 (ListBrandProfileAttributes). The attributesCreated 24-vs-25 clusters on CreateBrandProfile are the same root seed and are already owned by the open issue named above.

## Evidence
Replayed against the emulator from this checkout. Cluster endusermessaging-brand-profile-lifecycle#task#4, ListBrandProfileAttributes, expected 200 / actual 200 (1 affected step):
  $.brandProfileAttributes[17]: missing (expected {'attributeName': 'Sender ID', 'attributeType': 'TEXT', 'category': 'MESSAGING_USE_CASE', 'createdAt': '<shaped-not-asserted>', 'updatedAt': '<shaped-not-asserted>'}, got {'attributeName': 'State', 'attributeType': 'TEXT', 'category': 'BUSINESS_ADDRESS', 'createdAt': 1796684225, 'updatedAt': 1796684225})

  expected: the default-template listing of a freshly created profile contains a 'Sender ID' attribute, attributeType TEXT, category MESSAGING_USE_CASE, positioned in attributeName order between 'Sample Message 1' and 'State'.
  actual:   that position holds 'State' (TEXT, BUSINESS_ADDRESS) — the next slot — and 'Sender ID' appears nowhere in the listing; the emulator's template is 24 slots where the recordings' is 25.

The attributeName/attributeType/category triple is the requirement; the createdAt/updatedAt values in the same element (1796684225) and the brandProfileId in the request path are per-run values and are not part of it (the fixture does not assert them). Corroboration in the checkout: services/service-com-amazonaws-endusermessaging-endusermessaging/src/state/brand_profile_attributes.rs:654-657 states that exactly one default attribute between 'Sample Message 1' and 'State' is left out of DEFAULT_BRAND_PROFILE_ATTRIBUTES; the table at lines 658-779 holds 24 slots and jumps from 'Sample Message 1' to 'State'. The sibling CreateBrandProfile cluster in this same replay reports attributesCreated 24 against an expected 25, consistent with exactly one missing slot.

## Steps to Reproduce
1. POST /v1/brand-profiles with {"brandProfileName": "<any name matching ^[A-Za-z0-9_ -]*[A-Za-z0-9_-][A-Za-z0-9_ -]*$"} (CreateBrandProfile) and keep the returned brandProfileId.
2. GET /v1/brand-profiles/{brandProfileId}/attributes (ListBrandProfileAttributes), paging with nextToken to exhaustion, and collect brandProfileAttributes.
3. Look for the entry whose attributeName is 'Sender ID': AWS returns it with attributeType TEXT and category MESSAGING_USE_CASE, in attributeName order between 'Sample Message 1' and 'State'. The emulator returns no such entry, and the position it should occupy holds 'State' instead; the whole listing is 24 entries where AWS's is 25.
4. GET /v1/brand-profiles/{brandProfileId}/attributes/Sender%20ID (GetBrandProfileAttribute): the emulator answers ResourceNotFoundException (404) for a default attribute the create provisioned on AWS.
Replay: fixture endusermessaging-brand-profile-lifecycle step task#4.
