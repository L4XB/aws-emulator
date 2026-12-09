Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-voice.group-update-member-priority-above-three-rejected chime-sdk-voice.termination-put-malformed-cidr-rejected chime-sdk-voice.list-voice-connector-groups-reflects-members-rename-and-delete
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice.group-update-member-priority-above-three-rejected|_refusal_template#13|AssertionError|raise AssertionError(f"the update should have been refused, but it answered {answer!r}")
Issue-Key: chime-sdk-voice.termination-put-malformed-cidr-rejected|_refused#10|AssertionError|raise AssertionError(f"the put was expected to be refused, but it answered {answer!r}")
Issue-Key: chime-sdk-voice.list-voice-connector-groups-reflects-members-rename-and-delete|run#15|AssertionError|assert re.fullmatch(rf"arn:aws[a-z-]*:chime::{ctx.account}:vcg/{re.escape(group_id)}", arn), (
Issue-Commit: 24a4d662d4924748a117391123b6fdcac5eeb66f

# Voice Connector group/termination writes skip three refusals and mint a Region-bearing vcg ARN

> _Note: this issue was identified against the code base at commit `24a4d662d4924748a117391123b6fdcac5eeb66f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateVoiceConnectorGroup

## Description
Three independent root causes in the chime-sdk-voice Voice Connector group / termination surface. They are numbered; each must be closed before this issue is submitted.

=== Cause 1 of 3: UpdateVoiceConnectorGroup accepts a member Priority above the per-group bound ===
AWS: The group's routing priorities are bounded at the per-group item ceiling. Smithy: VoiceConnectorItem$Priority targets VoiceConnectorItemPriority with @range(min:1,max:99) and @default(1), but VoiceConnectorItem's own documentation states "Limit: 3 VoiceConnectorItems per Voice Connector group", and the model declares no @length on VoiceConnectorItemList — so the priority bound is NOT expressible in the model and is enforced by the service. Recorded behavior: a priority above the bound is refused with HTTP 400 BadRequestException (UpdateVoiceConnectorGroup models BadRequestException @httpError 400) and message "VoiceConnectorItems priorities should be between 1 and 3". Fixed text of that message: "VoiceConnectorItems priorities should be between ", " and " — the two numbers are the enforced lower and upper bound of the priority range (1 and the per-group item ceiling), not values from one run; the check masks both digits so only the fixed text and the two-number shape are pinned. The refusal leaves the stored routing untouched; priority equal to the bound (3) is accepted and reads back.
Emulator: The update is ACCEPTED. It answers HTTP 202 with VoiceConnectorGroup.VoiceConnectorItems = [{VoiceConnectorId: <id>, Priority: 4}] and persists Priority 4, so a following GetVoiceConnectorGroup reports an out-of-range priority. services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/ops/update_voice_connector_group.rs only checks group existence, reference resolvability and items COUNT (MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP); no per-item priority bound is checked anywhere.
Why: A client that relies on AWS rejecting an out-of-range priority gets a success instead, and its routing table silently holds a priority AWS would never store. Error-path clients never see the BadRequestException they handle, and reads of the group afterwards return a priority outside the documented range, so call-distribution logic keyed on priority 1..3 breaks.
Fix: Validation in the UpdateVoiceConnectorGroup handler (and the same rule on the group-create path, which writes the same records through the same projection), with the message built by one shared constructor beside the existing per-group-ceiling refusal constructors in the service state module so the two writers cannot word it differently.
Traces: chime-sdk-voice.group-update-member-priority-above-three-rejected

=== Cause 2 of 3: PutVoiceConnectorTermination accepts a malformed CIDR in CidrAllowedList ===
AWS: Termination$CidrAllowedList is documented "The IP addresses allowed to make calls, in CIDR format" and targets StringList — the model states no pattern, so this is recorded behavior only: a put whose allowed-host list holds an entry that is not a well-formed CIDR address (here an IPv4 octet above 255) is refused with HTTP 400 BadRequestException (modeled on PutVoiceConnectorTermination, @httpError 400) and message "Invalid CIDR address: <entry>". Fixed text: "Invalid CIDR address: "; the trailing value is the offending CidrAllowedList entry taken verbatim from the request, not a literal from one run. The refusal is atomic — the previously stored allowed-host list is left exactly as it was.
Emulator: The put is ACCEPTED. It answers HTTP 200 with Termination {CpsLimit: 1, CallingRegions: ['US'], CidrAllowedList: ['192.0.2.300/32'], Disabled: True} and REPLACES the connector's whole termination configuration with the malformed list, so GetVoiceConnectorTermination then reports an unusable allowed-host entry. services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/ops/put_voice_connector_termination.rs resolves the connector and then stores the request's Termination unvalidated.
Why: A client validating SIP host allow-lists through the API gets a 200 for an address that can never match any peer, so termination silently allows nothing (or the operator believes a host is permitted when it is not), and the previous good allow-list is destroyed by a call AWS would have rejected without side effects.
Fix: Validation in the PutVoiceConnectorTermination handler, before the record is written, alongside the termination record's state module that owns the stored shape; the refusal payload belongs with the service's other BadRequestException constructors.
Traces: chime-sdk-voice.termination-put-malformed-cidr-rejected

=== Cause 3 of 3: the Voice Connector group ARN carries a Region ===
AWS: A Voice Connector group may span Regions (VoiceConnectorGroup's model doc: "You can include Voice Connectors from different AWS Regions in a group"), so its ARN is Region-LESS: arn:aws<partition-suffix>:chime::<account-id>:vcg/<VoiceConnectorGroupId> — an empty Region field between the "chime" namespace and the account id. VoiceConnectorGroup$VoiceConnectorGroupArn is modeled only as NonEmptyString, so the exact form is recorded behavior; the Region-less shape is what the recording shows and what the per-Region Voice Connector ARN (vc/<id>, which DOES carry a Region) is contrasted against.
Emulator: The group ARN is minted WITH a Region and reads back as arn:aws:chime:us-east-1:<account>:vcg/<id> — i.e. the Region field is populated instead of empty. The record constructor builds it by calling the shared emulator_arn helper with the service's DEFAULT_AWS_REGION constant and the "vcg/<id>" resource part, and every projection of the group (create, get, update, list) reports that stored string, so all of them diverge identically.
Why: A client that parses or matches the group ARN — IAM resource matching, a tagging call keyed on the ARN, cross-Region fault-tolerance tooling, or any equality check against an ARN it built itself from account + group id — fails against the emulator, because the emulator's ARN has six non-empty fields where AWS's has an empty Region. It also wrongly implies the group is pinned to one Region.
Fix: The Voice Connector group record's ARN derivation in the service's state module (the group record constructor, which currently passes the default Region into the shared ARN builder); the Region-less form must be used for the vcg resource type while the vc resource type keeps its Region.
Traces: chime-sdk-voice.list-voice-connector-groups-reflects-members-rename-and-delete (the same Region-bearing ARN is also visible in the UpdateVoiceConnectorGroup answer quoted under Cause 1)

Note: the open issue "GetVoiceConnectorGroup NotFoundException message uses wrong id phrase" (20261209T003951Z-chime-sdk-voice-getvoiceconnectorgroup-notfoundexception-message-uses-wrong-id-phrase.md) concerns a different operation's message and covers none of the three causes above. The two failures the suite marked ALREADY FILED (unimplemented ListVoiceConnectorGroups and GetVoiceConnectorLoggingConfiguration) are not included here.

## Evidence
Cause 1 — chime-sdk-voice.group-update-member-priority-above-three-rejected [mismatch]
  Expected (AWS): ClientError, Code="BadRequestException", HTTP 400, Message="VoiceConnectorItems priorities should be between <n> and <n>" (fixed text; <n> are the enforced bounds 1 and 3), stored priorities unchanged at [1].
  Actual (emulator): no error. HTTPStatusCode 202 with
    'VoiceConnectorGroup': {'VoiceConnectorGroupId': '<id>', 'Name': '<name>',
     'VoiceConnectorItems': [{'VoiceConnectorId': '<vc-id>', 'Priority': 4}], ...}
  Harness: AssertionError: the update should have been refused, but it answered {...'Priority': 4...}

Cause 2 — chime-sdk-voice.termination-put-malformed-cidr-rejected [mismatch]
  Request: PutVoiceConnectorTermination Termination={'CallingRegions': ['US'], 'CidrAllowedList': ['192.0.2.300/32'], 'CpsLimit': 1, 'Disabled': True} (the 300 octet is out of range), over a connector whose stored list was ['192.0.2.0/30'].
  Expected (AWS): ClientError, Code="BadRequestException", HTTP 400, Message="Invalid CIDR address: 192.0.2.300/32" (fixed text "Invalid CIDR address: " + the offending request entry), stored list still ['192.0.2.0/30'].
  Actual (emulator): no error. HTTPStatusCode 200 with
    'Termination': {'CpsLimit': 1, 'CallingRegions': ['US'], 'CidrAllowedList': ['192.0.2.300/32'], 'Disabled': True}
  Harness: AssertionError: the put was expected to be refused, but it answered {...}

Cause 3 — chime-sdk-voice.list-voice-connector-groups-reflects-members-rename-and-delete [mismatch]
  Expected (AWS): VoiceConnectorGroupArn matching arn:aws[a-z-]*:chime::<account-id>:vcg/<group-id> (empty Region field).
  Actual (emulator): 'arn:aws:chime:us-east-1:000000000000:vcg/<group-id>' — Region field populated.
  Harness: AssertionError: group ARN 'arn:aws:chime:us-east-1:000000000000:vcg/1618cab408c3ae9a54afa' is not the Region-less vcg/<id> ARN of this account
  (account id and group id above are this run's values; the requirement is only the empty Region field.)

## Steps to Reproduce
Cause 1:
1. CreateVoiceConnector(Name=<n>, AwsRegion=<region>, RequireEncryption=true) -> note VoiceConnectorId; wait until GetVoiceConnector answers.
2. CreateVoiceConnectorGroup(Name=<g>, VoiceConnectorItems=[{VoiceConnectorId:<id>, Priority:1}]) -> note VoiceConnectorGroupId.
3. UpdateVoiceConnectorGroup(VoiceConnectorGroupId=<gid>, Name=<g>, VoiceConnectorItems=[{VoiceConnectorId:<id>, Priority:4}]).
   AWS: 400 BadRequestException "VoiceConnectorItems priorities should be between 1 and 3"; emulator: 202 with Priority 4.
4. GetVoiceConnectorGroup(<gid>) — emulator reports Priority 4 (AWS still reports 1).

Cause 2:
1. CreateVoiceConnector as above; wait until it is readable.
2. PutVoiceConnectorTermination(VoiceConnectorId=<id>, Termination={CallingRegions:["US"], CidrAllowedList:["192.0.2.0/30"], CpsLimit:1, Disabled:true}) and confirm it reads back.
3. PutVoiceConnectorTermination with CidrAllowedList=["192.0.2.300/32"].
   AWS: 400 BadRequestException "Invalid CIDR address: 192.0.2.300/32" and the stored list stays ["192.0.2.0/30"]; emulator: 200 echoing the malformed list and overwriting the stored one.

Cause 3:
1. CreateVoiceConnector as above.
2. CreateVoiceConnectorGroup(Name=<g>, VoiceConnectorItems=[{VoiceConnectorId:<id>, Priority:3}]).
3. Read VoiceConnectorGroup.VoiceConnectorGroupArn from that answer (and from GetVoiceConnectorGroup / UpdateVoiceConnectorGroup).
   AWS: arn:aws:chime::<account-id>:vcg/<group-id>; emulator: arn:aws:chime:<region>:<account-id>:vcg/<group-id>.
