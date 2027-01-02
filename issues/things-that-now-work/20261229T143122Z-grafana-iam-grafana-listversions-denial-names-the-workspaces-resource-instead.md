Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: grafana__iam.explicit-deny-list-versions-overrides-allow-denied grafana__iam.permissions-boundary-without-list-versions-denied
Issue-Key: grafana__iam.explicit-deny-list-versions-overrides-allow-denied|run#21|AssertionError|assert message == expected, f"expected {expected!r}, got {message!r}"
Issue-Key: grafana__iam.permissions-boundary-without-list-versions-denied|run#24|AssertionError|assert message == expected, f"expected {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.grafana#AWSGrafanaControlPlane com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# Grafana ListVersions denial names the /workspaces resource instead of /versions

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListVersions

## Description
Cause 1 of 1: the AccessDeniedException for grafana:ListVersions names the wrong resource path, so both the explicit-deny and the permissions-boundary refusals carry a message AWS does not emit.

AWS: recorded behavior only for the message text. The refusal reads 'User: <caller-arn> is not authorized to perform: grafana:ListVersions on resource: arn:aws:grafana:<region>:<account>:/versions <reason>' where <reason> is the fixed clause AWS chooses for the failing evaluation — 'with an explicit deny in an identity-based policy' for an explicit Deny and 'because no permissions boundary allows the grafana:ListVersions action' when a boundary withholds it. The resource path is the action's own resource (/versions), derived from the operation, not the workspaces collection.

Emulator: both refusals name 'arn:aws:grafana:<region>:<account>:/workspaces'. The code and the reason clause are correct; only the resource is wrong.

Why: a client parsing the denial to learn which resource was refused, or matching AWS's documented wording, gets the wrong resource — and a policy author debugging a Deny is pointed at the wrong ARN.

Fix: the resource ARN the grafana handlers put into the authorization request for ListVersions (and therefore into the denial message).

Traces: grafana__iam.explicit-deny-list-versions-overrides-allow-denied, grafana__iam.permissions-boundary-without-list-versions-denied.

## Evidence
Expected '... on resource: arn:aws:grafana:us-west-2:<account>:/versions with an explicit deny in an identity-based policy'; got '... on resource: arn:aws:grafana:us-west-2:<account>:/workspaces with an explicit deny in an identity-based policy'. Same substitution in the permissions-boundary variant.

## Steps to Reproduce
1. Assume a role with an explicit Deny on grafana:ListVersions (and separately, one whose permissions boundary omits it).
2. Call ListVersions and read the AccessDeniedException message — it names /workspaces.
