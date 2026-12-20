Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 4950a2e4d0dc5ed8a5b496d5dd15c3f9bdb1e746

# ListPermissions refuses an SsoId outside the documented form in nextToken but accepts one in userId/groupId

_Filed: 2026-12-20T10:33:13Z_
_Operation: ListPermissions | Class: validation_

> _Note: this issue was identified against the code base at commit `4950a2e4d0dc5ed8a5b496d5dd15c3f9bdb1e746`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListPermissionsRequest$userId` and `$groupId` both target `SsoId`, the same shape `User$id` targets, and `User$id`'s own documentation states the FORM an identity id has. The crate hand-enforces that form (the model puts it in the member's prose, not in a `@pattern` trait, so the request boundary admits any string inside `@length(min: 1, max: 47)`): `crate::state::permissions::SSO_ID_PATTERN` is declared as "the one statement of the form in this crate" and `is_sso_id` decides by it.

Two of the three readings of an `SsoId` in this crate run that helper, and the third does not:

* `UpdatePermissions` refuses a batch naming an id outside the form (`identity_outside_pattern`).
* `ListPermissions` ITSELF refuses a `nextToken` whose id half is outside the form — `PermissionHolder::from_token` returns `None` for it and the handler answers the modelled `ValidationException` through `not_a_pagination_token`.
* `ListPermissions` passes `userId` / `groupId` straight into `PermissionFilter` with no `is_sso_id` check at all.

So within ONE operation the same ill-formed `SsoId` is answered two different ways: `?nextToken=SSO_USER-not-a-uuid` is refused HTTP 400 `ValidationException`, while `?userId=not-a-uuid` is answered HTTP 200 with an empty `permissions` list — an id IAM Identity Center could not have issued is silently treated as "an identity that simply holds no role". The helper the refusal would use already exists and is already called from the other two readings; only this path skips it.

## Evidence

The model states the form in the member's own documentation — `smithy_query(query="doc", shape="User", member="id")`:

> "The ID of the user or group.\n\nPattern: `^([0-9a-fA-F]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$`"

and `ListPermissionsRequest.userId` / `.groupId` target that same `SsoId` (`smithy_query(query="operation", operation="ListPermissions")`): `"userId": {"target": "SsoId", "httpQuery": "userId", "length": {"min": 1, "max": 47}}` — length only, no `@pattern`.

The crate's single statement of the form, `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state/permissions.rs:251-257`:

> "The model states that form in the MEMBER'S DOCUMENTATION and the target shape `SsoId` carries no `@pattern` trait, so the request boundary has no constraint to check and admits any string inside `@length(min: 1, max: 47)`. This constant is the one statement of the form in this crate: it is what [`is_sso_id`] decides by and what the refusal for a value outside it quotes."

```rust
pub const SSO_ID_PATTERN: &str = "^([0-9a-fA-F]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}\
                                 -[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$";
```

Side A — the SAME operation already refuses an ill-formed `SsoId` that arrives in `nextToken`. `src/state/permissions.rs:135-139`:

```rust
pub fn from_token(token: &str) -> Option<Self> {
    let (user_type, id) = token.split_once(TOKEN_SEPARATOR)?;
    if !USER_TYPE_VALUES.contains(&user_type) || !is_sso_id(id) {
        return None;
    }
```

and `src/ops/list_permissions.rs:210-221` turns that `None` into the modelled refusal:

```rust
        let resume_at = match input.next_token.as_deref() {
            None => None,
            Some(token) => {
                let Some(holder) = crate::state::PermissionHolder::from_token(token) else {
                    return Err(ListPermissionsErrorModeled::ValidationException(
                        crate::state::not_a_pagination_token(Self::NAME, token),
                    )
                    .into());
                };
```

This is pinned by the crate's own suite, `tests/all/permission_identity_pattern.rs:617-620`:

> "RULE, one step on: a `ListPermissions` `nextToken` names the identity a page resumes at, so a token carrying an id outside the documented form is one no listing can have handed out — only an identity of that form is ever stored — and is refused with the modelled `ValidationException`"

Side B — the same operation's `userId` / `groupId` run no such check. `src/ops/list_permissions.rs:239-248`:

```rust
        let (permissions, next_token) = crate::state::permission_page(
            &workspace.permissions,
            &crate::state::PermissionFilter {
                user_type: input.user_type.as_deref(),
                user_id: input.user_id.as_deref(),
                group_id: input.group_id.as_deref(),
            },
            resume_at.as_ref(),
            page_size,
        );
```

The sibling writer of the same records does run the helper, `src/ops/update_permissions.rs:166-178`:

> "`User$id` targets `SsoId`, which the model constrains by LENGTH only: the form of an identity's id ... is stated in the member's documentation, so the boundary validator has no constraint to check and admits any string inside that length. The form is enforced here instead, as this service's other prose-documented constraints are"

```rust
        if let Some(refusal) =
            crate::state::identity_outside_pattern(&input.update_instruction_batch)
        {
            return Err(UpdatePermissionsErrorModeled::ValidationException(refusal).into());
        }
```

Test coverage: `tests/all/permission_identity_pattern.rs` covers the form for `UpdatePermissions` (lines 337-606) and for `ListPermissions`' `nextToken` (lines 617+); no case in that suite, or in `tests/all/state_roundtrip/permissions.rs`, sends an ill-formed `userId` or `groupId` to `ListPermissions`, so nothing pins the current 200.

## Steps to Reproduce

1. Create a workspace and wait for it to report ACTIVE.
2. Grant a role to a well-formed identity: PATCH /workspaces/{workspaceId}/permissions with {"updateInstructionBatch":[{"action":"ADD","role":"ADMIN","users":[{"id":"12345678-1234-1234-1234-123456789012","type":"SSO_USER"}]}]} — accepted.
3. Call GET /workspaces/{workspaceId}/permissions?nextToken=SSO_USER-not-a-uuid — observe HTTP 400 ValidationException with reason FIELD_VALIDATION_FAILED, the refusal the crate states for an SsoId outside the documented form.
4. Call GET /workspaces/{workspaceId}/permissions?userId=not-a-uuid (and again with ?groupId=not-a-uuid) — observe HTTP 200 with "permissions": [] instead of the same modelled ValidationException, even though the value is the same shape (SsoId) outside the same documented form.
5. Confirm the handler never consults the helper: grep for is_sso_id / identity_outside_pattern in src/ops/list_permissions.rs returns nothing, while src/ops/update_permissions.rs:174 and src/state/permissions.rs:137 both call it.
