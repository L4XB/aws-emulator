Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: fc3d10a8bb9f152220ac4c4ddc4fc93274f5f712

# The ConflictException contract in six handler headers is a stale two-example text that drops the one bullet naming VerifyPhoneNumber — the two MPA headers in the same crate carry the model's four-bullet text

_Filed: 2027-01-02T04:25:10Z_
_Operation: VerifyPhoneNumber | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `fc3d10a8bb9f152220ac4c4ddc4fc93274f5f712`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model declares exactly ONE `ConflictException` shape, so every handler's "Modeled contract" header that reproduces it must reproduce the same sentence. Two of them do not match the other six.

`com.amazonaws.account#ConflictException`'s documentation enumerates FOUR triggering cases, and the third one is about this very operation: "The primary contact phone number changes after you call SendPhoneNumberVerification and before you call VerifyPhoneNumber." The headers of `put_mpa_configuration.rs` and `delete_mpa_configuration.rs` carry that full four-bullet text verbatim. The headers of `verify_phone_number.rs`, `send_phone_number_verification.rs`, `enable_region.rs`, `disable_region.rs`, `start_primary_email_update.rs` and `accept_primary_email_update.rs` instead carry an older, shorter two-example text ("For example, this happens if you try to enable a Region that is currently being disabled ... or if you try to change an account's root user email to an email address which is already in use."), which omits both the phone-number bullet and the pending-MPA-configuration bullet.

The omission is sharpest on `VerifyPhoneNumber`: the handler DOES implement the omitted rule — it resolves the verification through `Account::current_phone_verification_mut`, which honours a stored record only while it still speaks for the number now in the primary contact information, and answers `ConflictException(no_outstanding_passcode(..))` when the primary contact's phone number has changed since the passcode was sent. So the file's own stated contract leaves out the one documented conflict trigger the code under it exists to implement, and a reader who trusts the header (the headers explicitly present themselves as "What AWS documents for this operation, from this service's Smithy model") would conclude that path is unmodelled.

No behaviour changes: the fix is to regenerate/refresh the six stale `ConflictException` entries so every header in the crate states the one shape's one documentation sentence.

## Evidence

Model — `smithy_query(query="doc", shape="com.amazonaws.account#ConflictException")`:
```
<p>The request could not be processed because of a conflict in the current status of the resource. This happens in cases such as the following:</p> <ul> <li> <p>You try to enable a Region that is currently being disabled (in a status of DISABLING).</p> </li> <li> <p>You try to change an account’s root user email to an email address that is already in use.</p> </li> <li> <p>The primary contact phone number changes after you call <code>SendPhoneNumberVerification</code> and before you call <code>VerifyPhoneNumber</code>.</p> </li> <li> <p>You call <code>PutMpaConfiguration</code> or <code>DeleteMpaConfiguration</code> while the account has a pending multi-party approval configuration request.</p> </li> </ul>
```

Stale side — services/service-com-amazonaws-account-account/src/ops/verify_phone_number.rs:82-85:
```
//! * `ConflictException` (HTTP 409) — The request could not be processed because of a
//!   conflict in the current status of the resource. For example, this happens if you try to
//!   enable a Region that is currently being disabled (in a status of DISABLING) or if you
//!   try to change an account’s root user email to an email address which is already in use.
```

Current side, same crate — services/service-com-amazonaws-account-account/src/ops/put_mpa_configuration.rs:90-97:
```
//! * `ConflictException` (HTTP 409) — The request could not be processed because of a
//!   conflict in the current status of the resource. This happens in cases such as the
//!   following: You try to enable a Region that is currently being disabled (in a status of
//!   DISABLING). You try to change an account’s root user email to an email address that is
//!   already in use. The primary contact phone number changes after you call
//!   SendPhoneNumberVerification and before you call VerifyPhoneNumber. You call
//!   PutMpaConfiguration or DeleteMpaConfiguration while the account has a pending
//!   multi-party approval configuration request.
```
(`delete_mpa_configuration.rs:72-79` carries the identical four-bullet text.)

The code under the stale header implements the omitted bullet — services/service-com-amazonaws-account-account/src/ops/verify_phone_number.rs:198-209:
```
        // Nothing to evaluate the submitted passcode against: either no passcode
        // was ever sent to the number now in the primary contact information, or
        // the one sent was already submitted and consumed. Both are a conflict
        // with the number's current status, which the refusal reports.
        let status_before = account.phone_number_verification_status();
        let now = ::std::time::SystemTime::now();
        let Some(verification) = account.current_phone_verification_mut() else {
            return Err(VerifyPhoneNumberErrorModeled::ConflictException(
                crate::state::no_outstanding_passcode(status_before),
            )
            .into());
        };
```
and services/service-com-amazonaws-account-account/src/state.rs:1466-1477:
```
    /// This account's verification record, but only while it speaks for the
    /// phone number currently in the primary contact information — what
    /// `VerifyPhoneNumber` checks a submitted passcode against.
    pub fn current_phone_verification_mut(&mut self) -> Option<&mut PhoneNumberVerification> {
        let phone_number = self.primary_phone_number_identity();
        self.phone_verification
            .as_mut()
            .filter(|verification| verification.phone_number == phone_number)
    }
```

The same stale entry appears at send_phone_number_verification.rs:80, enable_region.rs:76, disable_region.rs:77, start_primary_email_update.rs:92 and accept_primary_email_update.rs:95 (grep for `For example, this happens if you try to` in `src/ops`).

Test coverage: `tests/all/phone_number_verification.rs` drives the number-changed conflict over HTTP (see its line 1138, "differ stores another number, so the verification of the first no longer …"); no test asserts any header text, so refreshing the six entries changes no response and breaks no test.

## Steps to Reproduce

1. Run smithy_query(query="doc", shape="com.amazonaws.account#ConflictException") and note the four enumerated cases, the third naming SendPhoneNumberVerification/VerifyPhoneNumber and the fourth naming PutMpaConfiguration/DeleteMpaConfiguration
2. Read services/service-com-amazonaws-account-account/src/ops/verify_phone_number.rs lines 82-85 and observe only the first two cases, introduced by "For example, this happens if you try to"
3. Read services/service-com-amazonaws-account-account/src/ops/put_mpa_configuration.rs lines 90-97 and observe the full four-case text for the SAME error shape
4. grep -n "For example, this happens if you try to" services/service-com-amazonaws-account-account/src/ops/*.rs and observe six handlers carry the stale text while the two MPA handlers carry the current one
5. Read verify_phone_number.rs lines 198-209 and state.rs lines 1466-1477 and observe the handler implements the phone-number-changed conflict its own header omits
