Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|$
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|status
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 59631a873e9a3b050afacc1c519ae9b1dc155ad1

# cognito-idp: InitiatePointInTimeRecovery never answers and the recovery flow cannot be driven

> _Note: this issue was identified against the code base at commit `59631a873e9a3b050afacc1c519ae9b1dc155ad1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiatePointInTimeRecovery

## Description
One net-new root cause (1 cause). It is NOT listed as owned by an open issue: the existing open issue 20261218T145730Z-cognito-idp-multi-step-flows-stall-webauthn-registration.md describes the same stall in prose, but its replay pointer binds only the WebAuthn cause (Issue-Trace: cognito-idp-passkey-registration-list-and-removal, Issue-Step: task#16); its Issue-Trace-Ids names the fixture 'cognito-idp-point-in-time-recovery-cancel-then-restore' WITHOUT a step, so that half of the pointer resolves to no cluster and this step is still unbound. It is re-filed here with the exact fixture#step so a fixer's replay actually exercises it.

Cause 1 of 1: InitiatePointInTimeRecovery returns no HTTP response at all, so the point-in-time recovery flow is undriveable.
AWS: InitiatePointInTimeRecovery is a synchronous control-plane call. Smithy: InitiatePointInTimeRecovery input UserPoolId (required, UserPoolIdType, @length 1..55, pattern ^[\\w-]+_[0-9a-zA-Z]+$) and RestoreTimestamp (required, DateType timestamp); output InitiatePointInTimeRecoveryResponse.Restoration : RestorationType {RestoreId (RestoreIdType, @length 36..36, pattern ^[0-9a-f]{8}\\b-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-\\b[0-9a-f]{12}$), RestoreStatus (RestoreStatusType), RestoreTimestamp, TriggerTimestamp, RestorePreview}. RestoreStatusType values are PREVIEW_GENERATING, PREVIEW_GENERATED, PREVIEW_CANCELLED, PREVIEW_GENERATION_FAILED, PREVIEW_EXPIRED, RESTORING, RESTORE_COMPLETED, TEMPORARY_INTERNAL_ERROR_SEE_SUPPORT_CASE, AWS_ABORTED, and the model documents the progression: a freshly initiated recovery is PREVIEW_GENERATING, becomes PREVIEW_GENERATED when the preview is ready, then PREVIEW_CANCELLED on CancelPointInTimeRecovery or RESTORING/RESTORE_COMPLETED on StartPointInTimeRecovery. The modelled refusals are ConcurrentModificationException 400, FeatureUnavailableInTierException 403, InvalidParameterException 400, LimitExceededException 400, NotAuthorizedException 403, OperationNotEnabledException 400, ResourceNotFoundException 404, TooManyRequestsException 429, InternalErrorException 500. Exactly one of a 200 carrying Restoration or one of those modelled errors is a valid outcome; no response at all is not an outcome the protocol permits.
Emulator: the request is accepted and then never answered. Replay reports no HTTP status for the step ('status: expected , got None') and the fixture burned its whole 600 s budget on this one call ('$: fixture budget 600s spent'); divergence key service=cognito-idp|InitiatePointInTimeRecovery|status=0->None|keys=$,status. Because no Restoration (and therefore no RestoreId) is ever produced, no restoration is recorded in state either, and every later step of the cancel-then-restore flow — CancelPointInTimeRecovery / DescribePointInTimeRecovery / StartPointInTimeRecovery, which all require RestoreId (@length 36..36, uuid pattern) — is unreachable.
Why: a client calling InitiatePointInTimeRecovery blocks until its own socket or SDK timeout rather than receiving a Restoration or a modelled refusal. It can neither read a RestoreStatus nor cancel or start a recovery, so any code that polls a recovery to a terminal state never terminates; and because the failure is a hang rather than a status, SDK error handling and retry classification never run, and a per-request timeout surfaces as a transport fault instead of the service's answer. A service that cannot answer at all also holds a connection for the caller's whole timeout window, so a client that issues the call serially stalls.
Fix: the InitiatePointInTimeRecovery handler and the restoration state it writes — the handler must complete synchronously, emitting a Restoration (RestoreId, RestoreStatus, RestoreTimestamp, TriggerTimestamp, RestorePreview) or one of the operation's modelled errors, and must persist the restoration keyed by RestoreId so the describe/cancel/start operations can advance it through RestoreStatusType. Any wait, poll loop or unfulfilled future in that path must not be on the request's critical section.
Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4.

## Evidence
Fixture cognito-idp-point-in-time-recovery-cancel-then-restore, step task#4, operation InitiatePointInTimeRecovery (service cognito-idp).
Expected: an HTTP response — a 200 whose body carries Restoration{RestoreId, RestoreStatus, RestoreTimestamp, TriggerTimestamp, RestorePreview}, or one of the modelled errors (ConcurrentModificationException 400, FeatureUnavailableInTierException 403, InvalidParameterException 400, LimitExceededException 400, NotAuthorizedException 403, OperationNotEnabledException 400, ResourceNotFoundException 404, TooManyRequestsException 429, InternalErrorException 500).
Actual: no response. Replay detail verbatim: "status: expected , got None" and "$: fixture budget 600s spent (expected None, got None)"; actual_status null, expected_status 0; verdict mismatch; divergence key service=cognito-idp|InitiatePointInTimeRecovery|status=0->None|keys=$,status; affected steps: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4 (affected_count 1); stub_path empty (the operation is not an unimplemented stub) and owned_by empty (no open issue carries this replay key).
Run summary: trace_set_id simparity-wire-aws-v1, emulator_up true, steps_total 3982, steps_passed 3791, steps_mismatched 131, steps_blocked 60, score_pct 95.2, divergence_count 39.
The 600 s figure is this corpus's per-fixture budget, not a requirement; the requirement is that the call answer synchronously at all.

## Steps to Reproduce
1. Create a user pool on a tier where point-in-time recovery is available (the fixture's earlier steps do this and they pass).
2. Call InitiatePointInTimeRecovery with UserPoolId = that pool's id and RestoreTimestamp = a point inside the pool's retention window.
3. AWS answers immediately with Restoration{RestoreId (36-char uuid), RestoreStatus = PREVIEW_GENERATING, RestoreTimestamp, TriggerTimestamp, RestorePreview}, or with one of the operation's modelled errors. The emulator returns nothing: the connection stays open and the call hangs until the caller's timeout (in replay, the fixture's entire 600 s budget).
4. Consequently DescribePointInTimeRecovery / CancelPointInTimeRecovery / StartPointInTimeRecovery cannot be called, because no RestoreId was ever issued.
Replay fixture cognito-idp-point-in-time-recovery-cancel-then-restore, step task#4.
