Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: 09b1e69b1c68029f8bee911b59f8589ae74ce0e4

# bounded_message applies the modelled @length(max: 1000) of an error Message in BYTES, so a refusal quoting a non-ASCII request value is cut to as few as 250 characters

_Filed: 2026-12-08T11:17:48Z_
_Operation: CreateIdentitySource | Class: error-response_

> _Note: this issue was identified against the code base at commit `09b1e69b1c68029f8bee911b59f8589ae74ce0e4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::bounded_message` is the one place this crate holds every refusal it builds by interpolating a request value to the modelled bound of its `Message` member. The bound it applies, `MAX_EXCEPTION_MESSAGE`, is documented as coming straight from the model: "Longest `Message` this service emits on a modelled error, from the `@length(max: 1000)` every error's `Message` member declares". But the comparison is made against `message.len()` — the BYTE length of the string — not against its character count.

The crate states the unit a modelled `@length` measures in, and it is characters: `state/addressed_arn.rs` says "A `@length` measures a string in CHARACTERS, so every length bound below is read in characters and never in bytes", and every ARN grammar in that module now counts `arn.chars().count()`. The tag family's not-found reasons in the same unit: `tagged_resource_not_found` passes the `ResourceArn` through unbounded because "`ResourceArn` is `@length(max: 1000)` here — exactly the bound on `ResourceNotFoundException$Message` — so the value always fits the message it becomes and is never cut", an argument that only holds if both bounds count characters.

So `bounded_message` reads a CHARACTER bound as a BYTE limit, and the sentence it truncates is cut far earlier than the model requires: a message of 1000 bytes of 4-byte characters is 250 characters, a quarter of what `Message` allows. The truncation also always drops the TAIL of the sentence, which is the part naming the rule the request broke — the caller is left with a prefix of the echoed value and no statement of what was wrong.

The cleanest reachable path is `CreateIdentitySource`: `IamIdentityCenter$Region` targets `String` with `@length(max: 1000)` and NO pattern, so a 500-character multibyte value passes the framework's constraint boundary, reaches `crate::state::invalid_region("Region", &parameters.region)`, and produces a message of ~1047 bytes but only ~547 characters — well inside `ValidationException$Message`'s own bound, yet cut at byte 1000 so that ` is not an Amazon Web Services Region.` never reaches the caller. Every other refusal this crate interpolates a value into runs through the same helper (`cross_account_access_denied`, the `DeleteIdentitySource` in-use conflict, the `CancelSession`/`UpdateApprovalTeam`/`StartActiveApprovalTeamDeletion` conflicts, `ListSessions`' filter refusals, `unattachable_policy`, `repeated_identity`), so one unit mismatch reaches every quoting refusal in the service.

## Evidence

The helper, reading the bound in BYTES — services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:4693-4702:
```
pub fn bounded_message(message: String) -> String {
    if message.len() <= MAX_EXCEPTION_MESSAGE {
        return message;
    }
    let mut end = MAX_EXCEPTION_MESSAGE;
    while end > 0 && !message.is_char_boundary(end) {
        end -= 1;
    }
    message[..end].to_string()
}
```

The constant it compares against, documented as the MODELLED bound — services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:292-298:
```
/// Longest `Message` this service emits on a modelled error, from the
/// `@length(max: 1000)` every error's `Message` member declares — `ValidationException`,
/// `ConflictException`, `AccessDeniedException`, `ResourceNotFoundException`,
/// `InvalidParameterException`, `ServiceQuotaExceededException`, `TooManyTagsException`,
/// `ThrottlingException` and `InternalServerException` alike. It is the bound
/// [`bounded_message`] holds every refusal to.
pub const MAX_EXCEPTION_MESSAGE: usize = 1000;
```

The unit this crate states a modelled `@length` is measured in — services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state/addressed_arn.rs:30-33:
```
//! on the function, so what this service accepts cannot drift from what the model
//! declares. A `@length` measures a string in CHARACTERS, so every length bound below is
//! read in characters and never in bytes: every ARN pattern of this service puts a class
//! in the partition position that admits a character outside ASCII, so a bound counted in
//! bytes would refuse a value the member's own pattern and length admit.
```
and the sibling bounds that honour it — addressed_arn.rs:121 `arn.chars().count() <= MAX_ADDRESSED_ARN`, addressed_arn.rs:135 `if arn.chars().count() > MAX_ADDRESSED_ARN`, addressed_arn.rs:176 `if arn.chars().count() > MAX_POLICY_REFERENCE`, addressed_arn.rs:201 `arn.chars().count() <= MAX_POLICY_REFERENCE`, addressed_arn.rs:221 `if arn.chars().count() > MAX_IDC_INSTANCE_ARN`.

The sibling that reasons in the SAME unit for the same `Message` bound — services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:4607-4619:
```
/// Its message is BUILT FROM THE REQUEST and is the `ResourceArn` member verbatim, with
/// no surrounding prose: on this family the not-found message IS the identifier of the
/// resource that was not found, which is what a caller reads out of it. `ResourceArn` is
/// `@length(max: 1000)` here — exactly the bound on `ResourceNotFoundException$Message`
/// — so the value always fits the message it becomes and is never cut.
pub fn tagged_resource_not_found(resource_arn: &str) -> ResourceNotFoundException {
```
(1000 "exactly" fits 1000 only when both are characters; under byte counting a 1000-character multibyte ARN is up to 4000 bytes.)

The reachable caller — services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:4749-4754:
```
pub fn invalid_region(member: &str, region: &str) -> ValidationException {
    ValidationException {
        message: bounded_message(format!(
            "{member} {region:?} is not an Amazon Web Services Region."
        )),
```
reached from services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/create_identity_source.rs:281-286:
```
        if !crate::state::is_aws_region(&parameters.region) {
            return Err(CreateIdentitySourceErrorModeled::ValidationException(
                crate::state::invalid_region("Region", &parameters.region),
            )
            .into());
        }
```
The member it quotes carries no pattern and a 1000-character maximum, so arbitrary Unicode of that length passes the constraint boundary: `smithy_query(query="shape",shape="IamIdentityCenter")` gives `"Region": {"target": "String", "required": true, "length": {"max": 1000}}`, and `ValidationException$Message` is `{"required": true, "length": {"max": 1000}}`.

Test coverage: tests/all/refusal_message_bound.rs is the suite's statement of this rule and tests/all/rejection_wording.rs covers the refusal sentences; neither carries a non-ASCII value, so nothing pins the unit `bounded_message` reads the bound in. The character unit is already settled for this crate by the FIXED issue 20261206T195328Z-mpa-getapprovalteam-validation ("The addressed-ARN grammar bounds ApprovalTeamArn/SessionArn in BYTES, although the same module states a modelled @length counts CHARACTERS"), whose fix is the `chars().count()` calls quoted above — so counting characters here follows that fix rather than reversing it.

## Steps to Reproduce

1. POST /identity-sources (CreateIdentitySource) as the organization's management account, with `IdentitySourceParameters.IamIdentityCenter.InstanceArn` a well-formed instance ARN (e.g. `arn:aws:sso:::instance/ssoins-1234567890abcdef`) and `IdentitySourceParameters.IamIdentityCenter.Region` set to 500 repetitions of the character 'é' — 500 characters, inside the member's `@length(max: 1000)`, so the framework's constraint boundary admits it.
2. The handler reaches `crate::state::is_aws_region` (src/ops/create_identity_source.rs:281), the value names no Region, and `invalid_region("Region", region)` builds `Region "ééé…" is not an Amazon Web Services Region.` — 547 characters, 1047 bytes.
3. Observe the 400 `ValidationException`: `bounded_message` (src/state.rs:4694) compares 1047 BYTES against `MAX_EXCEPTION_MESSAGE` = 1000 and truncates, so the body carries ~524 characters ending mid-value and the clause ` is not an Amazon Web Services Region.` is gone — although the message is 547 characters, inside the `@length(max: 1000)` the model declares for `ValidationException$Message`.
4. Contrast with the same call using 500 ASCII characters for `Region`: the message is 547 bytes, under the limit, and the whole sentence (value plus the rule it broke) reaches the caller — the two requests are the same length in the unit the model measures, and only one is cut.
5. Same contrast on any other quoting refusal, e.g. TagResource with a well-formed `ResourceArn` of 400 multibyte characters in another account (src/state.rs:4537 `cross_account_access_denied` → `bounded_message`): the 403 sentence is cut at byte 1000 even though it is far inside 1000 characters.
