Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 69d9db06ae0575dfe5327f57bce73d250b912407

# The resume/page-cut/next-token loop is written out three times across this crate's listings

_Filed: 2026-12-21T05:16:28Z_
_Operation: ListPermissions | Class: maintainability_

> _Note: this issue was identified against the code base at commit `69d9db06ae0575dfe5327f57bce73d250b912407`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every paginated read of this service cuts its page by the same rule: walk the stored records in their total order, skip every record BEFORE the resume point the `nextToken` named, stop once `page_size` records have been pushed and hand back the id of the first unserved record as the next token (and no token when none is left). The crate has already hoisted the two neighbouring halves of that rule into one place each — `crate::state::page_size` resolves the cut and `crate::state::decimal_id_resume` resolves the token — but the LOOP itself still exists in three copies that differ only in how an entry's id is ordered and rendered:

* `crate::state::decimal_id_page` (ordered by `decimal_id_order`, id rendered with `to_string`), used by `ListWorkspaceServiceAccounts` and `ListWorkspaceServiceAccountTokens`;
* `crate::state::permissions::page` (ordered by `PermissionHolder`'s `Ord`, id rendered by `PermissionHolder::token`, plus a `PermissionFilter` test), used by `ListPermissions`;
* an inline copy in `ops/list_workspaces.rs` (ordered by the workspace id's byte order, id rendered by `clone`).

The copies can drift: a change to the resume semantics ("at or after the token", which every copy's own comment promises so a deleted record does not cut a listing short) or to the "token only when a record is left" rule has to be made three times, and a listing that is missed keeps the old behaviour silently. The crate's own history shows the same shape of duplication being removed twice already (the `maxResults` rule, four copies; the decimal-id rule, two copies), and these three are the residue of that same rule. A single helper parameterised on (order key, token rendering, summary projection) leaves every response byte and every existing pagination test unchanged.

## Evidence

Copy 1 — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state.rs:1435-1456:
```
pub fn decimal_id_page<Record: DecimalIdRecord>(
    records: &[Record],
    resume_at: Option<u64>,
    page_size: usize,
) -> (Vec<Record::Summary>, Option<String>) {
    let mut page = Vec::with_capacity(page_size.min(records.len()));
    let mut next_token = None;
    for record in records {
        let id = record.page_id();
        let before_token = resume_at
            .is_some_and(|start| decimal_id_order(id).is_some_and(|order| order < start));
        if before_token {
            continue;
        }
        if page.len() == page_size {
            next_token = Some(id.to_string());
            break;
        }
        page.push(record.to_page_summary());
    }
    (page, next_token)
}
```

Copy 2 — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state/permissions.rs:193-215:
```
pub fn page(
    permissions: &BTreeMap<PermissionHolder, String>,
    filter: &PermissionFilter<'_>,
    resume_at: Option<&PermissionHolder>,
    page_size: usize,
) -> (Vec<PermissionEntry>, Option<String>) {
    let mut entries = Vec::new();
    let mut next_token = None;
    for (holder, role) in permissions {
        if resume_at.is_some_and(|start| holder < start) {
            continue;
        }
        if !filter.admits(holder) {
            continue;
        }
        if entries.len() == page_size {
            next_token = Some(holder.token());
            break;
        }
        entries.push(holder.to_entry(role));
    }
    (entries, next_token)
}
```

Copy 3 — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/list_workspaces.rs:202-219:
```
        let mut workspaces = Vec::with_capacity(page_size);
        let mut next_token = None;
        for (id, workspace) in &store.workspaces {
            // Resume at the first id at or after the token, so a page is still
            // served when the workspace the token named was deleted meanwhile.
            if input
                .next_token
                .as_deref()
                .is_some_and(|token| id.as_str() < token)
            {
                continue;
            }
            if workspaces.len() == page_size {
                next_token = Some(id.clone());
                break;
            }
            workspaces.push(workspace.to_summary(&authority));
        }
```

Each copy's own doc claims to be the single home of the rule for its own records — state.rs:1431-1434 ("Every listing of this service that pages over decimal-id records computes its page this one way, so the rule lives here ONCE instead of once per handler") and permissions.rs:187-192 ("One page of the entries `filter` admits, and the token that resumes after it ... the first stored identity at or after it") — while `ListWorkspaces` holds a third statement of it in a handler.

Test coverage that pins the behaviour these copies must keep: tests/all/workspace_lifecycle/shared_decimal_id_pagination.rs, tests/all/workspace_lifecycle/shared_page_size_rule.rs, tests/all/state_roundtrip/permissions.rs, tests/all/list_workspace_service_accounts.rs, tests/all/service_account_tokens.rs and tests/all/workspace_refusal_messages/pagination_token_refusals.rs all drive these listings end to end over HTTP, so a consolidation that changes any page or token fails them.

## Steps to Reproduce

1. Open services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state.rs and read `decimal_id_page` at lines 1435-1456.
2. Open src/state/permissions.rs and read `page` at lines 193-215: the same skip-before-token / cut-at-page_size / token-of-first-unserved loop, with the holder's own ordering and token rendering.
3. Open src/ops/list_workspaces.rs lines 202-219: the same loop a third time, inline in the handler.
4. Note that the two neighbouring halves of the same rule (`page_size`, `decimal_id_resume`) are each held in exactly one place in state.rs, so the loop is the only part of this service's pagination rule still duplicated.
