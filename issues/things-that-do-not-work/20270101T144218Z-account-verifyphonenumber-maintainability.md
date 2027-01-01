Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 076669ab0899bb1a1ece0879f01038e3cdbce7aa

# The "does this verification still speak for the primary contact's number?" predicate is written out twice in state.rs

_Filed: 2027-01-01T14:42:18Z_
_Operation: VerifyPhoneNumber | Class: maintainability_

> _Note: this issue was identified against the code base at commit `076669ab0899bb1a1ece0879f01038e3cdbce7aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one rule about a stored phone-number verification: a verification is ABOUT a number, not about an account, so a stored record is honoured only while the number it was sent to is still the NUMBER (not the bytes) in the account's primary contact information. That rule is a single comparison — `verification.phone_number == self.primary_phone_number_identity()` — and it is implemented TWICE on `Account`, once in the reporting accessor `phone_number_verification_status` and once in the mutating accessor `current_phone_verification_mut`. `VerifyPhoneNumber`'s handler calls both copies in consecutive statements, so the two are relied on to agree inside one request.

Rust's borrow rules justify two accessors (one `&self`, one `&mut self`); they do not require the PREDICATE to be spelled twice. The crate's own doc on the second accessor says in so many words that it is "The same number-rather-than-bytes question" the first one reports by, which is the acknowledgement that one rule has two homes. The copies can drift: any change to what makes a stored record still apply (for example, also requiring that it was sent after the last `PutContactInformation`) has to be made in two places, and a change made in only one would let `GetContactInformation` report `VERIFIED` for a record `VerifyPhoneNumber` no longer accepts a passcode against, or the reverse.

This contradicts the convention this same module states a dozen times for every other shared rule: `region_opt_target`, `Account::start_region_opt`, `alternate_contact_type_target`, `validated_contact_information` and `Account::reported_region_status` are each "The ONE statement of that rule", with callers keeping only the mapping into their own operation's error enum. The phone-verification identity question is the one shared rule that was not single-homed.

The fix is a single predicate the two accessors consult — e.g. `PhoneNumberVerification::speaks_for(&self, number: &str) -> bool`, or an immutable `Account::current_phone_verification(&self)` that `phone_number_verification_status` reads through — which leaves every response byte-identical and every existing test passing. NOTE: this is NOT the already-fixed `PutMpaConfiguration` maintainability issue (the configuration-request ADMISSION decision), which is a different rule in a different module.

## Evidence

COPY 1 — the reporting accessor, services/service-com-amazonaws-account-account/src/state.rs:1442-1450:
```rust
    pub fn phone_number_verification_status(&self) -> &'static str {
        let phone_number = self.primary_phone_number_identity();
        match &self.phone_verification {
            Some(verification) if verification.phone_number == phone_number => {
                verification.state.as_wire()
            }
            _ => UNVERIFIED_PHONE_NUMBER,
        }
    }
```

COPY 2 — the mutating accessor, services/service-com-amazonaws-account-account/src/state.rs:1458-1463:
```rust
    pub fn current_phone_verification_mut(&mut self) -> Option<&mut PhoneNumberVerification> {
        let phone_number = self.primary_phone_number_identity();
        self.phone_verification
            .as_mut()
            .filter(|verification| verification.phone_number == phone_number)
    }
```

THE CRATE'S OWN ACKNOWLEDGEMENT THAT IT IS ONE QUESTION — services/service-com-amazonaws-account-account/src/state.rs:1452-1457:
```rust
    /// This account's verification record, but only while it speaks for the
    /// phone number currently in the primary contact information — what
    /// `VerifyPhoneNumber` checks a submitted passcode against. The same
    /// number-rather-than-bytes question
    /// [`phone_number_verification_status`](Self::phone_number_verification_status)
    /// reports by.
```

BOTH COPIES ARE RELIED ON INSIDE ONE REQUEST — services/service-com-amazonaws-account-account/src/ops/verify_phone_number.rs:202-209:
```rust
        let status_before = account.phone_number_verification_status();
        let now = ::std::time::SystemTime::now();
        let Some(verification) = account.current_phone_verification_mut() else {
            return Err(VerifyPhoneNumberErrorModeled::ConflictException(
                crate::state::no_outstanding_passcode(status_before),
            )
            .into());
        };
```

THE CONVENTION THIS CRATE STATES FOR EVERY OTHER SHARED RULE — services/service-com-amazonaws-account-account/src/state.rs:743-750 (`region_opt_target`):
```rust
/// The ONE statement of that rule. `EnableRegion` and `DisableRegion` both
/// decide through it — after the account-target rule, which is one decision
/// taken whole before a handler decides anything of its own, and before the
/// store is touched, so a refused call writes nothing — so which Regions count
/// as opt targets, and which refusal every other case earns, changes here alone
/// and cannot drift between the two operations.
```
and services/service-com-amazonaws-account-account/src/state.rs:1549-1556 (`Account::reported_region_status`): "The ONE statement of that rule: `GetRegionOptStatus` reports it for the one Region its request names and `ListRegions` projects it over the whole catalog … so how a reported status is derived changes here alone and cannot drift between the two reads."

TESTS THAT PIN THE BEHAVIOUR A REFACTOR MUST NOT CHANGE (all in services/service-com-amazonaws-account-account/tests/all/phone_number_verification.rs):
- `a_verification_does_not_carry_over_to_another_phone_number` (line 454) — storing a different number puts the reported status back to `UNVERIFIED` AND makes the old passcode verify nothing, i.e. it exercises both copies
- `a_re_put_of_the_same_number_keeps_its_verification_whatever_its_spacing` (line 1101) — the read path keeps `VERIFIED` and the mut path keeps the passcode outstanding across a whitespace-only re-put
- `a_put_of_another_number_drops_the_verification_of_the_first` (line 1142) — the other direction, on both paths
- `the_passcode_flow_verifies_the_primary_contact_phone_number` (line 296) and `a_flow_with_nothing_to_act_on_is_refused` (line 660) — the `status_before` the refusal above names

## Steps to Reproduce

1. Open services/service-com-amazonaws-account-account/src/state.rs and read `Account::phone_number_verification_status` (lines 1442-1450) and `Account::current_phone_verification_mut` (lines 1458-1463) side by side: both compute `self.primary_phone_number_identity()` and both gate on `verification.phone_number == phone_number`.
2. Read the doc comment at state.rs:1452-1457: it states that the second accessor decides "The same number-rather-than-bytes question" the first one reports by — one rule, two homes.
3. Read services/service-com-amazonaws-account-account/src/ops/verify_phone_number.rs:202-209: the handler calls `phone_number_verification_status()` and then `current_phone_verification_mut()`, so one request depends on the two copies agreeing.
4. Compare with state.rs:743-750 and state.rs:1549-1556, where this crate states that a rule two sibling operations decide by lives in exactly one place so it "cannot drift".
5. Change what makes a stored verification still apply (for example, add a condition to the match arm in `phone_number_verification_status`) and note it must be edited again in `current_phone_verification_mut`, or `GetContactInformation` and `VerifyPhoneNumber` will disagree about the same record.
