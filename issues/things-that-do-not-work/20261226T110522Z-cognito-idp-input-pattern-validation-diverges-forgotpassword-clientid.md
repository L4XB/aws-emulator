Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-acr-traj-forgot-password-without-app-client
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-acr-traj-forgot-password-without-app-client cognito-idp-create-user-pool-configuration-refusals
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$.__type
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$.message
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|CreateUserPool|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: e3fe15070758805e0d0908afc96e121079061e57

# cognito-idp: input @pattern validation diverges — ForgotPassword clientId unchecked, CreateUserPool smsMessage message wrong (2 causes)

> _Note: this issue was identified against the code base at commit `e3fe15070758805e0d0908afc96e121079061e57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ForgotPassword

## Description
Two net-new causes in the same place: the cognito-idp request pipeline does not apply Smithy @pattern constraints to incoming members the way AWS does. One member's pattern is never pre-validated at all, so the request falls through to a state lookup and is refused with the wrong error class; another member's pattern IS validated, but the emulator renders a pattern text in the validation sentence that is not the pattern AWS quotes. Both are defects in the shared request-validation layer for this service, not in the two operations' business logic.

Cause 1 of 2: ForgotPassword does not pre-validate ClientId against its @pattern, so a syntactically invalid client id is answered as a missing resource instead of an invalid parameter.
AWS: Smithy: ForgotPassword.ClientId -> ClientIdType, @required, @length min 1 max 128, @pattern ^[\w+]+$, @sensitive; modeled error InvalidParameterException (client, httpError 400). AWS applies the member constraint BEFORE any user/client lookup, so a ClientId that cannot match the pattern (e.g. any value containing '-', such as a user-pool id passed where a client id belongs) is refused with HTTP 400, __type InvalidParameterException and the standard AWS constraint-violation sentence "1 validation error detected: Value '<value>' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w+]+". Fixed text of that message: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the rejected value (from the request), the lowerCamel member path (here 'clientId'), and the pattern body from the model with its ^ and $ anchors stripped (here [\w+]+). Status and error code taken from the recorded response.
Emulator: answers HTTP 400 but with __type ResourceNotFoundException, header x-amzn-errortype 'ResourceNotFoundException:', and message 'Username/client id combination not found.' — i.e. the pattern check is skipped and the request reaches the client lookup, which reports the client as absent.
Why: a client that branches on the error code sees a resource-not-found condition and concludes the app client was deleted or belongs to another pool, when in fact it sent a malformed clientId; it will retry or re-create the client instead of correcting the parameter. Validation-error text that names the offending member and its constraint is also how SDK users locate a bad field, and none of that is emitted.
Fix: the ForgotPassword handler's input validation (the shared request-constraint/validation stage for cognito-idp that applies member @length/@pattern before the handler dispatches to state), which must run the ClientId @pattern check and raise InvalidParameterException ahead of the client lookup.
Traces: cognito-idp-acr-traj-forgot-password-without-app-client#task#4.

Cause 2 of 2: the CreateUserPool constraint-violation sentence quotes a different regular expression than AWS does for adminCreateUserConfig.inviteMessage.smsMessage.
AWS: Smithy: CreateUserPool.AdminCreateUserConfig -> AdminCreateUserConfigType.InviteMessageTemplate -> MessageTemplateType.SMSMessage -> SmsInviteMessageType, @length min 6 max 140 plus a @pattern; the on-disk model records that pattern only as the truncated fragment "^(?s)", so for the exact text AWS quotes this is recorded behavior only: the recorded refusal is HTTP 400, __type InvalidParameterException, message "1 validation error detected: Value '<value>' at 'adminCreateUserConfig.inviteMessage.smsMessage' failed to satisfy constraint: Member must satisfy regular expression pattern: (?s).*\{####\}(?s).*". Fixed text: the "1 validation error detected: ... Member must satisfy regular expression pattern: " frame plus the pattern itself, which is a property of the member and not of the request; variable parts: only the rejected value and the member path, both taken from the request.
Emulator: same status (400), same error code and same member path, but the message ends '... regular expression pattern: .*\{####\}.*' — the (?s) inline-flag groups that AWS reproduces verbatim from the member's pattern are dropped.
Why: the sentence is a requirement, and a client or test that compares the refusal message against AWS's (or that re-derives the acceptable template syntax from the quoted pattern) sees a different rule than AWS states. It also shows the emulator holds a hand-written approximation of the member's pattern rather than echoing the modeled one, so any other member validated the same way will quote an approximation too.
Emulator-authored text like this is adjacent to the regex-constraint wording already reported for a custom Number attribute in open issue 20261122T054242Z-cognito-idp-3-net-new-causes-id-token.md, but that issue covers a different member on a different operation and does not carry this step's replay key.
Fix: the CreateUserPool input validation / constraint-message serializer for cognito-idp, which should emit the member's modeled pattern verbatim (anchors stripped) rather than a locally re-spelled equivalent.
Traces: cognito-idp-create-user-pool-configuration-refusals#task#4.

## Evidence
Cause 1 — fixture cognito-idp-acr-traj-forgot-password-without-app-client, step task#4, operation ForgotPassword, expected status 400 / actual status 400:
  $.__type: expected 'InvalidParameterException', got 'ResourceNotFoundException'
  $.message: expected "1 validation error detected: Value '<clientId from request>' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w+]+" (recorded value in this run: us-west-2_01f79b29d), got 'Username/client id combination not found.'
  $headers.x-amzn-errortype: expected a shaped InvalidParameterException value, got 'ResourceNotFoundException:'
Smithy cited: ForgotPassword.ClientId -> ClientIdType @required @length(1,128) @pattern ^[\w+]+$; errors include InvalidParameterException (400) and ResourceNotFoundException (404).

Cause 2 — fixture cognito-idp-create-user-pool-configuration-refusals, step task#4, operation CreateUserPool, expected status 400 / actual status 400:
  $.message: expected "1 validation error detected: Value '<smsMessage from request>' at 'adminCreateUserConfig.inviteMessage.smsMessage' failed to satisfy constraint: Member must satisfy regular expression pattern: (?s).*\{####\}(?s).*", got the same sentence ending 'regular expression pattern: .*\{####\}.*' (the two (?s) groups are missing). Recorded value filling the template in this run: 'Welcome aboard.'
Smithy cited: AdminCreateUserConfigType.InviteMessageTemplate -> MessageTemplateType.SMSMessage -> SmsInviteMessageType @length(6,140) with a @pattern (model text truncated to "^(?s)"); CreateUserPool errors include InvalidParameterException (400).

## Steps to Reproduce
Cause 1: create a user pool, then call ForgotPassword with Username set to any value and ClientId set to a string that cannot match ^[\w+]+$ (for example a user-pool id such as us-west-2_<id>, which contains '-'), with no app client involved. AWS answers 400 InvalidParameterException with the "1 validation error detected ... at 'clientId' ... regular expression pattern: [\w+]+" sentence; the emulator answers 400 ResourceNotFoundException 'Username/client id combination not found.'. Replay fixture cognito-idp-acr-traj-forgot-password-without-app-client step task#4.

Cause 2: call CreateUserPool with AdminCreateUserConfig.InviteMessageTemplate.SMSMessage set to a 6..140 character string that does not contain the {####} placeholder (e.g. 'Welcome aboard.'). Both AWS and the emulator refuse with 400 InvalidParameterException, but compare the trailing quoted pattern: AWS prints '(?s).*\{####\}(?s).*', the emulator prints '.*\{####\}.*'. Replay fixture cognito-idp-create-user-pool-configuration-refusals step task#4.
