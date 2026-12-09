Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.get-similar-profiles-rejects-the-search-profiles-key-name customer-profiles.rule-based-matching-groups-profiles-sharing-an-email
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles.get-similar-profiles-rejects-the-search-profiles-key-name|_group_of#11|AssertionError|raise AssertionError(f"the match group never became {sorted(members)!r}; last answer {seen!r}")
Issue-Key: customer-profiles.rule-based-matching-groups-profiles-sharing-an-email|_wait_for#12|AssertionError|raise AssertionError(f"{what} never held; last read {last!r}")
Issue-Commit: f435937e472eb25d0a2cdcf033226b58357f9309

# Implement customer-profiles GetSimilarProfiles: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f435937e472eb25d0a2cdcf033226b58357f9309`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSimilarProfiles

## Description
`GetSimilarProfiles` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/get_similar_profiles.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `GetSimilarProfiles` call, so each one unblocks only when `GetSimilarProfiles` works: `customer-profiles.get-similar-profiles-rejects-the-search-profiles-key-name`, `customer-profiles.rule-based-matching-groups-profiles-sharing-an-email`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/get_similar_profiles.rs`. Replaying the corpus, the emulator refused the `GetSimilarProfiles` call: File "check_customer_profiles_get_similar_profiles_rejects_the_search_profiles_key_name.py", line 84, in run
    control = _group_of(ctx, lambda: lookup("ProfileId"), {first, second})
              ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  File "check_customer_profiles_get_similar_profiles_rejects_the_search_profiles_key_name.py", line 58, in _group_of
    raise AssertionError(f"the match group never became {sorted(members)!r}; last answer {seen!r}")
AssertionError: the match group never became ['04deb3add85448ba9faa3e44bd358600', '2cd2afff61734b729f6b5e8e5eefa3c3']; last answer {'Message': 'operation GetSimilarProfiles is scaffolded but not implemented in this emulator', 'Code': 'NotImplemented'}

## Steps to Reproduce
Boot the customer-profiles emulator
Call GetSimilarProfiles and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
