Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-single-node-inventory-and-two-domain-comparison
Issue-Step: task#5
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-single-node-inventory-and-two-domain-comparison
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|DescribeDomainNodes|2xx->2xx|$.DomainNodesStatusList[*].StorageType
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.alerting_monitors.Truncated
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.aliases.Truncated
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.cluster_settings.Truncated
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.component_templates.Truncated
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.ingest_pipelines.Truncated
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.ism_policies.Truncated
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_action_groups.InSync
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_action_groups.Items.Diverged
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_action_groups.Items.SourceOnly
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_action_groups.Items.TargetOnly
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_action_groups.Status
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_action_groups.Truncated
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_internal_users.Items.Diverged
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_internal_users.Items.SourceOnly
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_internal_users.Items.TargetOnly
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_internal_users.Status
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_internal_users.Truncated
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_role_mappings.Items.Diverged
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_role_mappings.Items.SourceOnly
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_role_mappings.Items.TargetOnly
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_role_mappings.Status
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_role_mappings.Truncated
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_roles.Items.Diverged
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_roles.Items.SourceOnly
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_roles.Items.TargetOnly
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_roles.Status
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.security_roles.Truncated
Issue-Key: es|CompareDomainConfiguration|2xx->2xx|$.Categories.templates.Truncated
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# es: node inventory and configuration-comparison reads use non-AWS casing and extra members

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomainNodes

## Description
Two read paths publish values in the emulator's own vocabulary rather than AWS's. 2 causes.

Cause 1 of 2 — DescribeDomainNodes reports StorageType in lower case.
AWS: Smithy: DomainNodesStatus.StorageType targets StorageTypeName and is documented as "Indicates if the node has EBS or instance storage"; AWS reports the upper-case token "EBS" (recorded behavior for the casing — StorageTypeName is an unconstrained string, so the value itself is the contract). Note the sibling member StorageVolumeType targets the VolumeType enum whose values ARE lower case [standard, gp2, io1, gp3] — the two members use different casing by design.
Emulator: reports "ebs".
Why: StorageType is a discriminator a client switches on. A case-sensitive comparison against "EBS" (the value AWS publishes, and the one the enum-like sibling makes look deliberate) falls through, so an EBS-backed node is classified as neither EBS nor instance storage.
Fix: the DescribeDomainNodes projection in the es crate — emit the service's own casing for StorageType.
Traces: opensearch-single-node-inventory-and-two-domain-comparison#task#5.

Cause 2 of 2 — CompareDomainConfiguration reports comparison results for categories AWS reports as errors, and sends empty containers AWS omits.
AWS: for a comparison between two domains, the security categories AWS cannot read report Status 'error' with Items and the per-category counters absent (null), and Truncated is omitted rather than sent as false. The recorded response reports security_role_mappings, security_internal_users, security_roles and security_action_groups with Status 'error', InSync 0 and Items null, and no Truncated member on any category.
Emulator: reports those categories with Status 'compared', InSync 17 on security_action_groups, Items.{Diverged,SourceOnly,TargetOnly} as empty lists, and Truncated false on every category.
Why: 'error' tells the caller the category was not compared and the result must not be trusted; 'compared' with empty diff lists asserts the two domains agree on security configuration the emulator never examined. A client gating a migration on "no security drift" passes a check that was never run.
Fix: the CompareDomainConfiguration category evaluation and serializer — report 'error' for a category it cannot read, omit the per-category Items/counters in that case, and omit Truncated when it is not set.
Traces: opensearch-single-node-inventory-and-two-domain-comparison#task#6 (the same Truncated defect is also reachable on the opensearch token, filed under that service).

## Evidence
Cause 1: $.DomainNodesStatusList[0].StorageType: expected 'EBS', got 'ebs'.
Cause 2: $.Categories.security_role_mappings.Status expected 'error', got 'compared' (likewise security_internal_users, security_roles, security_action_groups); $.Categories.security_action_groups.InSync expected 0, got 17; $.Categories.<category>.Items.{Diverged,SourceOnly,TargetOnly} type_mismatch (expected None, got []); $.Categories.<category>.Truncated type_mismatch (expected None, got False) on cluster_settings, aliases, alerting_monitors, templates, component_templates, ingest_pipelines, ism_policies and every security category.

## Steps to Reproduce
1. DescribeDomainNodes on a single-node domain and read DomainNodesStatusList[0].StorageType (opensearch-single-node-inventory-and-two-domain-comparison#task#5).
2. CompareDomainConfiguration between two domains and read Categories.security_roles.Status / .Items, Categories.security_action_groups.InSync, and Categories.<any>.Truncated (#task#6).
