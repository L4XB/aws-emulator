Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: a5c033dec3b7e657018e3d31e708d6e8b80b96a3

# GetMedia never returns the modelled NotAuthorizedException, a gap the handler's own doc admits as "filed as its own gap issue" when no such issue exists

_Filed: 2026-12-08T03:53:45Z_
_Operation: GetMedia | Class: error-response_

> _Note: this issue was identified against the code base at commit `a5c033dec3b7e657018e3d31e708d6e8b80b96a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetMedia` declares six modelled error shapes. Five of them are constructed somewhere in the handler (`invalid_argument`, `resource_not_found`, `invalid_endpoint`, `client_limit_exceeded`, `connection_limit_exceeded`). The sixth, `NotAuthorizedException`, is declared in the operation's error enum and then never constructed on any path, so the class the model declares for "The caller is not authorized to perform an operation on the given stream, or the token has expired" is unreachable from every request.

The crate ADMITS this as a gap in two places and asserts the gap has already been filed as its own issue — it has not: the only issue on record for this service is the (fixed) bootstrap issue, so nothing tracks the admitted gap and the comment's claim is false.

This issue is NOT asking to change the IAM-layer refusal path. That path deliberately answers the unmodelled `AccessDeniedException` (403) and is pinned by tests with a stated reason (`src/service/authorization.rs:6-14`, `tests/all/media_plane_authorization.rs:409`). What is missing is the condition the crate's own prose calls "the stream-level/expired-token refusal" that `NotAuthorizedException` carries: no path of the handler, and nothing in `crate::state`, ever decides it, so the declared 401 class is dead code in the error enum.

## Evidence

Smithy (`smithy_query(query="shape", shape="NotAuthorizedException")`), declared as a `GetMedia` error with `httpError: 401`:
  "<p>Status Code: 403, The caller is not authorized to perform an operation on the given\n      stream, or the token has expired.</p>"

The crate's own admission — services/.../src/ops/get_media.rs:44-46:
  "//! stream-level/expired-token refusal the modelled `NotAuthorizedException` (401) carries
   //! is not modelled here and is filed as its own gap issue."

services/.../src/service/authorization.rs:9-11:
  "//! The code AWS refuses such a call with is
   //! `AccessDeniedException`, which neither Kinesis Video media model declares a shape for —
   //! their `NotAuthorizedException` is the stream-level refusal — so it is answered through"

The variant exists but is never constructed — the only occurrences of the name in `src/` are the declaration and prose:
  services/.../src/ops/get_media.rs:183: `    NotAuthorizedException(NotAuthorizedException),`
  (grep for `NotAuthorizedException` across the crate returns only get_media.rs:45, :152, :183, authorization.rs:11, scaffolded.rs:202 and the generated type in ops/types/get_media_types.rs:62-64 — no construction site, unlike `fn resource_not_found` at get_media.rs:255 or `fn invalid_endpoint` at get_media.rs:266.)

No issue tracks it: `list_existing_issues(query="kinesisvideomedia", status="all")` returns exactly one entry, the already-fixed bootstrap issue, so the "filed as its own gap issue" claim at get_media.rs:46 points at nothing.

Test coverage: `tests/all/get_media.rs:964 malformed_requests_are_refused_with_the_modelled_errors` walks the refusal table and covers `InvalidArgumentException` / `ResourceNotFoundException`; no suite of this target asserts a 401 `NotAuthorizedException`.

## Steps to Reproduce

1. Read the modelled errors of the operation: `smithy_query(query="operation", operation="GetMedia")` lists `NotAuthorizedException` (httpError 401) among the six declared classes, and `smithy_query(query="shape", shape="NotAuthorizedException")` gives its documented trigger.
2. grep the service crate for `NotAuthorizedException`: every hit is a declaration or a prose mention — get_media.rs:183 declares the enum variant, and no code constructs it (compare `fn invalid_endpoint()` at get_media.rs:266, which does construct its class).
3. Read services/.../src/ops/get_media.rs:41-46, which admits the refusal that class carries "is not modelled here and is filed as its own gap issue".
4. Call `list_existing_issues(query="kinesisvideomedia", status="all")`: the only issue is the fixed bootstrap issue, so the admitted gap is tracked nowhere.
