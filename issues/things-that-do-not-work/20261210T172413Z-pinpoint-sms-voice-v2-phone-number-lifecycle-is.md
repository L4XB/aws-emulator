Issue-Source: trace-sweep-divergence
Issue-Trace: pinpoint-sms-voice-v2-pool-keyword-lifecycle
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pinpoint-sms-voice-v2-pool-keyword-lifecycle pinpoint-sms-voice-v2-pool-origination-identity-association
Issue-Shape-Id: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Key: pinpoint-sms-voice-v2|RequestPhoneNumber|2xx->2xx|$.MonthlyLeasingPrice
Issue-Key: pinpoint-sms-voice-v2|RequestPhoneNumber|2xx->2xx|$.Status
Issue-Key: pinpoint-sms-voice-v2|DescribePhoneNumbers|2xx->2xx|$.PhoneNumbers[*].MessagingLimits
Issue-Key: pinpoint-sms-voice-v2|DescribePhoneNumbers|2xx->2xx|$.PhoneNumbers[*].MonthlyLeasingPrice
Issue-Key: pinpoint-sms-voice-v2|DescribePhoneNumbers|2xx->2xx|$.PhoneNumbers[*].PoolId
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|4xx->2xx|$.Message
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|4xx->2xx|$.Reason
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|4xx->2xx|$.ResourceId
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|4xx->2xx|$.ResourceType
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|4xx->2xx|$.__type
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|4xx->2xx|status
Issue-Key: pinpoint-sms-voice-v2|DescribePhoneNumbers|2xx->4xx|$
Issue-Key: pinpoint-sms-voice-v2|DescribePhoneNumbers|2xx->4xx|$.PhoneNumbers
Issue-Key: pinpoint-sms-voice-v2|DescribePhoneNumbers|2xx->4xx|$.PhoneNumbers[*].Status
Issue-Key: pinpoint-sms-voice-v2|DescribePhoneNumbers|2xx->4xx|status
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->2xx|$.MonthlyLeasingPrice
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->2xx|$.Status
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.CreatedTimestamp
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.IsoCountryCode
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.MessageType
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.MonthlyLeasingPrice
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.NumberCapabilities
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.NumberType
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.OptOutListName
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.PhoneNumber
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.PhoneNumberArn
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.PhoneNumberId
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.SelfManagedOptOutsEnabled
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.Status
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|$.TwoWayEnabled
Issue-Key: pinpoint-sms-voice-v2|ReleasePhoneNumber|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Trace-Services: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Commit: 5ca2aadffc6962f684448388cd41cc4fb67a01a8

# pinpoint-sms-voice-v2 phone-number lifecycle is not modeled: 6 net-new causes across status, leasing price, messaging limits, pool association and the release conflict guard

> _Note: this issue was identified against the code base at commit `5ca2aadffc6962f684448388cd41cc4fb67a01a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RequestPhoneNumber

## Description
The emulator's phone-number resource for pinpoint-sms-voice-v2 (End User Messaging SMS) carries no lifecycle state: the status never leaves ACTIVE, the lease price is a constant, the per-capability messaging limits and the owning pool are never reported, and ReleasePhoneNumber has no guard for a number that is still associated to a pool. Six causes, all on the phone-number resource and all in this one service.

Cause 1 of 6: RequestPhoneNumber reports an already-ACTIVE number with a zero lease price.
AWS: Smithy RequestPhoneNumberResult.Status targets NumberStatus, whose values are PENDING | ACTIVE | ASSOCIATING | DISASSOCIATING | DELETED; a freshly requested number is returned in the PENDING state and only later transitions to ACTIVE (the corpus polls DescribePhoneNumbers for ACTIVE afterwards, which only makes sense for a number that does not start ACTIVE). MonthlyLeasingPrice is a required String holding the monthly lease price in US dollars for the requested NumberType/IsoCountryCode (recorded behavior only for the exact figure: the recording shows a non-zero decimal price for a US number of the requested type).
Emulator: returns 200 with Status "ACTIVE" and MonthlyLeasingPrice "0.00" for every requested number.
Why: a client that waits for PENDING->ACTIVE has nothing to wait for and cannot distinguish a provisioning number from a usable one, and any client that reads the lease price (billing/estimation, console-style listings) sees every number as free.
Fix: the RequestPhoneNumber handler and the phone-number state in the pinpoint-sms-voice-v2 crate — record the number in PENDING and let it transition to ACTIVE, and derive MonthlyLeasingPrice from the number type/country rather than a hardcoded constant.
Traces: pinpoint-sms-voice-v2-pool-keyword-lifecycle#setup#1 (also pinpoint-sms-voice-v2-pool-origination-identity-association#setup#1 and #setup#3).

Cause 2 of 6: DescribePhoneNumbers omits MessagingLimits, omits PoolId for a pool-associated number, and repeats the zero lease price.
AWS: Smithy PhoneNumberInformation.MessagingLimits targets MessagingLimits { RateLimits: LongMap keyed by capability (SMS/MMS/VOICE/RCS), DailyMessageCaps } and is populated with the number's per-capability send rate; PhoneNumberInformation.PoolId is "The unique identifier of the pool associated with the phone number" and is present once AssociateOriginationIdentity has put the number in a pool; MonthlyLeasingPrice is required (see Cause 1).
Emulator: after a successful AssociateOriginationIdentity, DescribePhoneNumbers returns 200 with PhoneNumbers[0].MessagingLimits absent, PhoneNumbers[0].PoolId absent, and MonthlyLeasingPrice "0.00".
Why: the association is invisible in the describe response, so a client cannot tell which pool owns a number (it will re-associate, or mis-route sends), and rate-limit-aware senders get no send rate at all.
Fix: the DescribePhoneNumbers serializer plus the phone-number state that must record the owning pool on association and the per-capability rate limits on creation.
Traces: pinpoint-sms-voice-v2-pool-origination-identity-association#task#9.

Cause 3 of 6: ReleasePhoneNumber releases a pool-associated number instead of raising ConflictException.
AWS: Smithy ReleasePhoneNumber models ConflictException (client error, HTTP 400) and ConflictExceptionReason includes PHONE_NUMBER_ASSOCIATED_TO_POOL; a number that is still an origination identity of a pool cannot be released until it is disassociated. The recorded response is HTTP 400 with __type "com.amazonaws.smsvoice.exceptions#ConflictException", Reason "PHONE_NUMBER_ASSOCIATED_TO_POOL", ResourceType "phone-number", ResourceId set to the phone number id from the request, and Message of the fixed form 'Conflict Occurred - Reason="<reason>" ResourceType="<resourceType>" ResourceId="<resourceId>"' — the literal text 'Conflict Occurred - Reason=' / ' ResourceType=' / ' ResourceId=' and the quoting are fixed; the reason enum value, the resource type token ("phone-number") and the resource id come from the request and the emulator's state.
Emulator: returns 200 and actually releases the number — no __type, Message, Reason, ResourceType or ResourceId.
Why: the API's safety invariant disappears. A client that relies on the conflict to detect "still in a pool" silently destroys an origination identity that a pool still references, and error-handling paths for PHONE_NUMBER_ASSOCIATED_TO_POOL are never exercised.
Fix: the ReleasePhoneNumber handler's validation in the pinpoint-sms-voice-v2 crate — reject release while the number has an owning pool, with ConflictException/PHONE_NUMBER_ASSOCIATED_TO_POOL serialized with its Reason/ResourceType/ResourceId members.
Traces: pinpoint-sms-voice-v2-pool-origination-identity-association#task#10.

Cause 4 of 6: after DisassociateOriginationIdentity the number no longer exists, so DescribePhoneNumbers 400s where it must return the ACTIVE number.
AWS: disassociating an origination identity from a pool returns the number to standalone ownership; the phone number resource survives and DescribePhoneNumbers continues to return it with Status ACTIVE and PoolId absent. Smithy: DescribePhoneNumbers returns PhoneNumberInformationList and models ResourceNotFoundException only for ids the account does not own.
Emulator: DescribePhoneNumbers on the still-owned number returns HTTP 400 ResourceNotFoundException with Message 'Resource Not Found - ResourceType="phone-number" ResourceId="<phoneNumberId>"' (fixed text 'Resource Not Found - ResourceType=' / ' ResourceId=' with the type token and the id taken from the request), so the fixture's poll for Status ACTIVE never succeeds and is capped out.
Why: a client cannot read back a number after taking it out of a pool — a standard move-between-pools flow loses the resource entirely. Hypothesis: this is the downstream effect of Cause 3, which destroyed the number early; the fix for Cause 3 must restore this read, and it must be re-replayed to confirm.
Fix: the ReleasePhoneNumber validation (Cause 3) together with the phone-number state's disassociation path, which must clear only the pool linkage and leave the number ACTIVE.
Traces: pinpoint-sms-voice-v2-pool-origination-identity-association#task#14.

Cause 5 of 6: ReleasePhoneNumber returns Status ACTIVE instead of DELETED (and the zero lease price).
AWS: Smithy ReleasePhoneNumberResult.Status targets NumberStatus, which includes DELETED; a successful release reports the released number in the DELETED state, with MonthlyLeasingPrice still the number's lease price.
Emulator: returns 200 with Status "ACTIVE" and MonthlyLeasingPrice "0.00".
Why: the response asserts the number is still live immediately after it was released, so a client that keys cleanup or idempotency off the returned status believes the release did not take effect.
Fix: the ReleasePhoneNumber handler/serializer — set the terminal status on the released record and emit the real lease price.
Traces: pinpoint-sms-voice-v2-pool-origination-identity-association#teardown#20.

Cause 6 of 6: ReleasePhoneNumber of the previously disassociated number 400s instead of succeeding.
AWS: once a number has been disassociated from its pool, ReleasePhoneNumber succeeds with HTTP 200 and returns the full released-number shape (PhoneNumberArn, PhoneNumberId, PhoneNumber, Status DELETED, IsoCountryCode, MessageType, NumberCapabilities, NumberType, MonthlyLeasingPrice, OptOutListName, SelfManagedOptOutsEnabled, TwoWayEnabled, CreatedTimestamp).
Emulator: returns HTTP 400 ResourceNotFoundException for that number, with none of those members present.
Why: the normal teardown of an origination identity fails, and the client sees a number it legitimately owns reported as non-existent. Hypothesis: again the downstream effect of Cause 3 having already removed the record; it must be re-replayed after the guard is added.
Fix: the ReleasePhoneNumber handler plus the phone-number state's lifecycle (released records must exist and be returnable once, rather than vanishing on an unguarded earlier release).
Traces: pinpoint-sms-voice-v2-pool-origination-identity-association#teardown#21.

No open issue covers these: the open pinpoint-sms-voice-v2 issues are unimplemented-scaffold stubs (CreatePool, PutKeyword, PutOptedOutNumber, CreateNotifyConfiguration, PutProtectConfigurationRuleSetNumberOverride), the CreateProtectConfiguration id-format issues (20261209T085527Z / 20261209T102945Z) and CloudFormation/SendVoiceMessage issues — none of them touch the phone-number status, lease price, messaging limits, pool linkage or the release conflict guard, and none carries these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 63.6%, 35 steps mismatched):

1) RequestPhoneNumber — pinpoint-sms-voice-v2-pool-keyword-lifecycle#setup#1 (cluster of 3; also ...-pool-origination-identity-association#setup#1, #setup#3). Expected 200, got 200. $.Status: expected 'PENDING', got 'ACTIVE'. $.MonthlyLeasingPrice: expected '1.00', got '0.00'.

2) DescribePhoneNumbers — pinpoint-sms-voice-v2-pool-origination-identity-association#task#9. Expected 200, got 200. $.PhoneNumbers[0].MessagingLimits: expected {'RateLimits': {'SMS': 1}}, got None. $.PhoneNumbers[0].PoolId: expected the associated pool id, got None. $.PhoneNumbers[0].MonthlyLeasingPrice: expected '1.00', got '0.00'.

3) ReleasePhoneNumber — pinpoint-sms-voice-v2-pool-origination-identity-association#task#10. Expected status 400, got 200. Expected $.__type 'com.amazonaws.smsvoice.exceptions#ConflictException', $.Reason 'PHONE_NUMBER_ASSOCIATED_TO_POOL', $.ResourceType 'phone-number', $.ResourceId the requested phone number id, $.Message 'Conflict Occurred - Reason="PHONE_NUMBER_ASSOCIATED_TO_POOL" ResourceType="phone-number" ResourceId="<phoneNumberId>"'. Got none of these — a 200 success body instead.

4) DescribePhoneNumbers — pinpoint-sms-voice-v2-pool-origination-identity-association#task#14. Expected status 200 with PhoneNumbers[0] carrying Status 'ACTIVE', MessagingLimits {'RateLimits': {'SMS': 1}}, MonthlyLeasingPrice '1.00', NumberType 'SIMULATOR', OptOutListName 'Default', no PoolId. Got status 400 {'__type': 'ResourceNotFoundException', 'Message': 'Resource Not Found - ResourceType="phone-number" ResourceId="<phoneNumberId>"', 'ResourceType': 'phone-number', 'ResourceId': '<phoneNumberId>'}; $.PhoneNumbers missing; the poll for Status ACTIVE gave up after 37 attempts / 180s cap.

5) ReleasePhoneNumber — pinpoint-sms-voice-v2-pool-origination-identity-association#teardown#20. Expected 200, got 200. $.Status: expected 'DELETED', got 'ACTIVE'. $.MonthlyLeasingPrice: expected '1.00', got '0.00'.

6) ReleasePhoneNumber — pinpoint-sms-voice-v2-pool-origination-identity-association#teardown#21. Expected status 200, got 400. All of $.CreatedTimestamp, $.IsoCountryCode, $.MessageType, $.MonthlyLeasingPrice, $.NumberCapabilities, $.NumberType, $.OptOutListName, $.PhoneNumber, $.PhoneNumberArn, $.PhoneNumberId, $.SelfManagedOptOutsEnabled, $.Status ('DELETED'), $.TwoWayEnabled missing; a ResourceNotFoundException was returned instead.

Model evidence (services/service-com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2/smithy-model/com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2.json): NumberStatus = [PENDING, ACTIVE, ASSOCIATING, DISASSOCIATING, DELETED]; RequestPhoneNumberResult/ReleasePhoneNumberResult both carry Status + MonthlyLeasingPrice (String); PhoneNumberInformation requires MonthlyLeasingPrice and models MessagingLimits { RateLimits: LongMap keyed by SMS/MMS/VOICE/RCS, DailyMessageCaps } and PoolId; ReleasePhoneNumber models ConflictException (client, httpError 400) and ConflictExceptionReason includes PHONE_NUMBER_ASSOCIATED_TO_POOL.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture pinpoint-sms-voice-v2-pool-keyword-lifecycle step setup#1 — RequestPhoneNumber (IsoCountryCode US, MessageType TRANSACTIONAL, NumberCapabilities [SMS], NumberType SIMULATOR) and read $.Status and $.MonthlyLeasingPrice.
4. Causes 2-6: replay fixture pinpoint-sms-voice-v2-pool-origination-identity-association — step task#9 (DescribePhoneNumbers after AssociateOriginationIdentity: check MessagingLimits, PoolId, MonthlyLeasingPrice), step task#10 (ReleasePhoneNumber on the pool-associated number: expect 400 ConflictException/PHONE_NUMBER_ASSOCIATED_TO_POOL), step task#14 (DescribePhoneNumbers after DisassociateOriginationIdentity: expect 200 with Status ACTIVE), step teardown#20 (ReleasePhoneNumber: expect Status DELETED), step teardown#21 (ReleasePhoneNumber on the disassociated number: expect 200 with the full released-number shape).
5. All six must pass before this issue is closed.
