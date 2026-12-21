Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-session-tracking-requires-managed-login-domain
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-session-tracking-requires-managed-login-domain cognito-idp-session-configuration-max-per-user-limit cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|SetUserPoolSessionConfiguration|4xx->2xx|$.__type
Issue-Key: cognito-idp|SetUserPoolSessionConfiguration|4xx->2xx|$.message
Issue-Key: cognito-idp|SetUserPoolSessionConfiguration|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|SetUserPoolSessionConfiguration|4xx->2xx|status
Issue-Key: cognito-idp|GetUserPoolSessionConfiguration|2xx->2xx|$.UserSessionTracking
Issue-Key: cognito-idp|SetUserPoolSessionConfiguration|4xx->4xx|$.message
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|$
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|status
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 36df77ee652d4023ae3fc2c09b56031a2323e4d8

# cognito-idp: SetUserPoolSessionConfiguration enforces no managed-login or tier rules, its state is not readable back, and InitiatePointInTimeRecovery never answers (4 causes)

> _Note: this issue was identified against the code base at commit `36df77ee652d4023ae3fc2c09b56031a2323e4d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetUserPoolSessionConfiguration

## Description
Four net-new causes on cognito-idp, all found by replaying the wire corpus simparity-wire-aws-v1 against the emulator built from this checkout. Causes 1-3 are on the user-pool session-configuration surface (the write refuses nothing, so the read reports a state AWS never reaches, and the one refusal it does raise is worded for a different feature); cause 4 is an operation that never produces a response at all. Each cause must be closed separately.

Cause 1 of 4: SetUserPoolSessionConfiguration accepts UserSessionTracking=ENABLED on a pool whose domain is classic hosted UI (ManagedLoginVersion 1).
AWS: Smithy SetUserPoolSessionConfiguration -- input SetUserPoolSessionConfigurationRequest { UserPoolId (UserPoolIdType, @required, @length 1..55, @pattern ^[\w-]+_[0-9a-zA-Z]+$), UserSessionTracking (UserSessionTrackingType enum ENABLED|DISABLED, @required), TokenSession (UserPoolTokenSessionConfigType, @required) }; modelled errors include InvalidParameterException (client, httpError 400). User session tracking requires Managed Login (ManagedLoginVersion 2); when the pool's existing domain is Hosted UI classic the request is refused with HTTP 400, __type 'InvalidParameterException', the x-amzn-errortype header for that class, and the message "User session tracking cannot be enabled while a user pool domain uses Hosted UI classic (ManagedLoginVersion 1). Update the domain to use Managed Login (ManagedLoginVersion 2)." -- the entire sentence is fixed text for this error class; the literals 1 and 2 are the managed-login versions the rule names, not per-run values.
Emulator: answers HTTP 200 and stores UserSessionTracking=ENABLED. $.__type, $.message and the x-amzn-errortype header are all absent from the response.
Why: a caller believes session tracking is in force on a pool AWS would never leave in that combination; on real AWS the same call fails and the caller fixes the domain first, so the emulator leads it into a configuration whose sign-in and session surfaces behave differently from the recorded service.
Fix: SetUserPoolSessionConfiguration's input validation in the cognito-idp service crate's handler -- cross-check the pool's existing domain ManagedLoginVersion before accepting UserSessionTracking=ENABLED. This is the inverse direction of the domain-side rules; see Related below.
Traces: cognito-idp-session-tracking-requires-managed-login-domain#task#4.

Cause 2 of 4: GetUserPoolSessionConfiguration reports UserSessionTracking=ENABLED for a pool whose enable attempt AWS refused.
AWS: Smithy GetUserPoolSessionConfiguration (@readonly) -- output GetUserPoolSessionConfigurationResponse { UserPoolId, UserSessionTracking (UserSessionTrackingType enum ENABLED|DISABLED), TokenSession }. Because the enable in cause 1 is refused, the pool's tracking setting is unchanged and the read-back returns UserSessionTracking 'DISABLED'.
Emulator: returns HTTP 200 with UserSessionTracking 'ENABLED' -- it echoes the write it should have refused.
Why: a client that reads the session configuration back to confirm its own change (or to decide whether the session surface is usable) is told a feature is on that AWS has off, so every later branch on that flag is taken wrongly.
Fix: follows from cause 1 -- the state the SetUserPoolSessionConfiguration handler writes; GetUserPoolSessionConfiguration's serializer needs no separate change once the refused write stops mutating the pool. Closing cause 1 without re-replaying this step is not enough: the read path must be confirmed to report DISABLED.
Traces: cognito-idp-session-tracking-requires-managed-login-domain#task#5.

Cause 3 of 4: the feature-plan refusal on SetUserPoolSessionConfiguration names the wrong feature.
AWS: Smithy SetUserPoolSessionConfiguration models FeatureUnavailableInTierException ("thrown when a feature that you attempted to use or configure isn't included in your user pool's current feature plan"). For a pool on the LITE feature plan the refusal message is "The following feature is not available for the LITE pricing tier configured: Session Management" -- the fixed text is "The following feature is not available for the <tier> pricing tier configured: <feature>", where the tier name comes from the pool's configured feature plan and the feature name is AWS's own name for the refused capability, here 'Session Management'. The HTTP status and __type the emulator returns at this step already match the recording; only the message diverges.
Emulator: answers the same status but with the message "The following feature is not available for the LITE pricing tier configured: User Session Tracking" -- an emulator-authored feature name substituted for AWS's.
Why: the message is the only place the refused feature is named, so a client (or an operator reading a log) that matches on it to tell which capability the plan is missing never matches AWS's string and cannot map the refusal onto the feature it must upgrade for.
Fix: the SetUserPoolSessionConfiguration handler's tier gate in the cognito-idp crate -- emit AWS's feature name 'Session Management' in that message template.
Traces: cognito-idp-session-configuration-max-per-user-limit#task#8.

Cause 4 of 4: InitiatePointInTimeRecovery never answers -- the call hangs until the fixture's whole time budget is spent.
AWS: Smithy InitiatePointInTimeRecovery -- input { UserPoolId (@required, @length 1..55, @pattern ^[\w-]+_[0-9a-zA-Z]+$), RestoreTimestamp (DateType, @required) }, output InitiatePointInTimeRecoveryResponse { Restoration: RestorationType }; modelled errors ConcurrentModificationException / InvalidParameterException / LimitExceededException / OperationNotEnabledException (400), FeatureUnavailableInTierException / NotAuthorizedException (403), ResourceNotFoundException (404), TooManyRequestsException (429), InternalErrorException (500). This is an ordinary synchronous AWS JSON 1.1 call: every request gets exactly one HTTP response -- 200 carrying Restoration, or one of the modelled errors with its __type, x-amzn-errortype header and that class's message. Nothing in the model or the recording makes it long-polling.
Emulator: accepts the request and never responds. The replay records no status at all (actual status None) and reports '$: fixture budget 600s spent'; the single call consumed the fixture's entire 600 s budget, so the cancel and restore steps after it never ran.
Why: a client blocks until its own socket/SDK timeout instead of receiving either a Restoration or a modelled refusal. No error branch is reachable (there is no status and no __type to switch on), retries pile up on an open request, and any initiate/cancel/restore workflow stalls permanently rather than failing fast.
Fix: the InitiatePointInTimeRecovery handler in the cognito-idp service crate -- the operation must complete and emit a response (200 with Restoration, or the applicable modelled error such as OperationNotEnabledException / ResourceNotFoundException when recovery is not enabled or the pool is absent) instead of awaiting something that never resolves.
Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4.

Related open issues (none of them owns these replay keys, so the replay reports all four clusters unowned and they must be closed explicitly): 20261216T191428Z-cognito-idp-user-pool-domain-managed-login-and.md covers the DOMAIN-side rules (CreateUserPoolDomain/UpdateUserPoolDomain under session tracking, DescribeUserPoolDomain's ManagedLoginVersion), not the SetUserPoolSessionConfiguration direction in causes 1-3; 20261216T205159Z-cognito-idp-initiatepointintimerecovery-hangs-and-listuserpoolclients-leaks-refused.md describes the same InitiatePointInTimeRecovery hang as cause 4 but its replay keys do not bind this cluster, so the replay still reports it unowned.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, /__admin/health 200 and the data listener accepts; 430 fixtures replayed, 3982 steps, 3790 passed, 132 mismatched, 60 blocked, score 95.2%). All four clusters below carry stub_path "" and owned_by [] (net-new):
- SetUserPoolSessionConfiguration (cognito-idp-session-tracking-requires-managed-login-domain#task#4, verdict mismatch, divergence_key 'service=cognito-idp|SetUserPoolSessionConfiguration|status=400->200|keys=$.__type,$.message,$headers.x-amzn-errortype,status'): expected 400, got 200; $.__type missing (expected 'InvalidParameterException'); $.message missing (expected 'User session tracking cannot be enabled while a user pool domain uses Hosted UI classic (ManagedLoginVersion 1). Update the domain to use Managed Login (ManagedLoginVersion 2).'); $headers.x-amzn-errortype missing. Smithy: SetUserPoolSessionConfiguration models InvalidParameterException (client, httpError 400); UserSessionTracking is a @required UserSessionTrackingType enum (ENABLED|DISABLED).
- GetUserPoolSessionConfiguration (cognito-idp-session-tracking-requires-managed-login-domain#task#5, verdict mismatch, divergence_key 'service=cognito-idp|GetUserPoolSessionConfiguration|status=200->200|keys=$.UserSessionTracking'): expected 200, got 200; $.UserSessionTracking value_mismatch (expected 'DISABLED', got 'ENABLED').
- SetUserPoolSessionConfiguration (cognito-idp-session-configuration-max-per-user-limit#task#8, verdict mismatch, divergence_key 'service=cognito-idp|SetUserPoolSessionConfiguration|status=400->400|keys=$.message'): status matched at 400; $.message value_mismatch (expected 'The following feature is not available for the LITE pricing tier configured: Session Management', got 'The following feature is not available for the LITE pricing tier configured: User Session Tracking'). Smithy: FeatureUnavailableInTierException is bound to this operation and documented as the feature-plan refusal.
- InitiatePointInTimeRecovery (cognito-idp-point-in-time-recovery-cancel-then-restore#task#4, verdict mismatch, divergence_key 'service=cognito-idp|InitiatePointInTimeRecovery|status=0->None|keys=$,status'): actual_status null -- 'status: expected , got None' and '$: fixture budget 600s spent (expected None, got None)'. No HTTP response of any kind was produced. Smithy: output InitiatePointInTimeRecoveryResponse{Restoration}, errors ConcurrentModificationException/InvalidParameterException/LimitExceededException/OperationNotEnabledException (400), FeatureUnavailableInTierException/NotAuthorizedException (403), ResourceNotFoundException (404), TooManyRequestsException (429), InternalErrorException (500) -- every one of which is an HTTP response.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from this checkout, and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: replay fixture cognito-idp-session-tracking-requires-managed-login-domain. Earlier steps create a user pool and a Hosted UI classic domain (ManagedLoginVersion 1) on it. Step task#4 then calls SetUserPoolSessionConfiguration with UserSessionTracking=ENABLED: the emulator answers 200. Expected: 400 with __type 'InvalidParameterException', the x-amzn-errortype header, and the message 'User session tracking cannot be enabled while a user pool domain uses Hosted UI classic (ManagedLoginVersion 1). Update the domain to use Managed Login (ManagedLoginVersion 2).'
3. Cause 2: in the same fixture, step task#5 calls GetUserPoolSessionConfiguration for that pool. The emulator reports UserSessionTracking 'ENABLED'; AWS reports 'DISABLED' because the enable in step task#4 was refused.
4. Cause 3: replay fixture cognito-idp-session-configuration-max-per-user-limit. Step task#8 calls SetUserPoolSessionConfiguration on a pool whose feature plan is LITE. The status and __type match, but the message names 'User Session Tracking' where AWS names 'Session Management'.
5. Cause 4: replay fixture cognito-idp-point-in-time-recovery-cancel-then-restore and watch step task#4 -- InitiatePointInTimeRecovery against the pool created earlier in the fixture. The call never returns; the step burns the fixture's 600 s budget and the following cancel/restore steps never execute. Expected: one response -- 200 with Restoration, or one of the modelled errors.
