Issue-Source: trace-sweep-divergence
Issue-Trace: domain-upgrade-eligibility-check-history
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: domain-upgrade-eligibility-check-history opensearch-domain-tls-policy-change-and-upgrade-eligibility
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|DescribeDomain|2xx->2xx|$.DomainStatus.CatalogOptions
Issue-Key: es|DescribeDomain|2xx->2xx|$.DomainStatus.ChangeProgressDetails.LastUpdatedTime
Issue-Key: es|DescribeDomain|2xx->2xx|$.DomainStatus.ChangeProgressDetails.StartTime
Issue-Key: es|DescribeDomain|2xx->2xx|$.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours
Issue-Key: es|DescribeDomains|2xx->2xx|$.DomainStatusList[*].CatalogOptions
Issue-Key: es|DescribeDomains|2xx->2xx|$.DomainStatusList[*].ChangeProgressDetails.LastUpdatedTime
Issue-Key: es|DescribeDomains|2xx->2xx|$.DomainStatusList[*].ChangeProgressDetails.StartTime
Issue-Key: es|DescribeDomains|2xx->2xx|$.DomainStatusList[*].OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.AIMLOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.AIMLOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.AccessPolicies.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.AccessPolicies.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.AdvancedOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.AdvancedOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.AdvancedSecurityOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.AdvancedSecurityOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.AutoTuneOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.AutoTuneOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.AutomatedSnapshotPauseOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.AutomatedSnapshotPauseOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.CatalogOptions
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.ChangeProgressDetails.ConfigChangeStatus
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.ChangeProgressDetails.LastUpdatedTime
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.ChangeProgressDetails.StartTime
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.ClusterConfig.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.ClusterConfig.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.CognitoOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.CognitoOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.DeploymentStrategyOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.DeploymentStrategyOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.DomainEndpointOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.DomainEndpointOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.EBSOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.EBSOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.EncryptionAtRestOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.EncryptionAtRestOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.EngineMode.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.EngineMode.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.EngineVersion.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.EngineVersion.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.IPAddressType.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.IPAddressType.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.IdentityCenterOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.IdentityCenterOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.LogPublishingOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.LogPublishingOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.NodeToNodeEncryptionOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.NodeToNodeEncryptionOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.OffPeakWindowOptions.Options.OffPeakWindow.WindowStartTime.Hours
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.OffPeakWindowOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.OffPeakWindowOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.SnapshotOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.SnapshotOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.SoftwareUpdateOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.SoftwareUpdateOptions.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.UseCase.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.UseCase.Status.UpdateDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.VPCOptions.Status.CreationDate
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.VPCOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.AIMLOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.AIMLOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.AccessPolicies.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.AccessPolicies.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.AdvancedOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.AdvancedOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.AdvancedSecurityOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.AdvancedSecurityOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.AutoTuneOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.AutoTuneOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.AutomatedSnapshotPauseOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.AutomatedSnapshotPauseOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.CatalogOptions
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.ChangeProgressDetails.LastUpdatedTime
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.ChangeProgressDetails.StartTime
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.ClusterConfig.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.ClusterConfig.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.CognitoOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.CognitoOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.DeploymentStrategyOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.DeploymentStrategyOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.DomainEndpointOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.DomainEndpointOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.EBSOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.EBSOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.EncryptionAtRestOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.EncryptionAtRestOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.EngineMode.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.EngineMode.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.EngineVersion.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.EngineVersion.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.IPAddressType.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.IPAddressType.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.IdentityCenterOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.IdentityCenterOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.LogPublishingOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.LogPublishingOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.NodeToNodeEncryptionOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.NodeToNodeEncryptionOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.OffPeakWindowOptions.Options.OffPeakWindow.WindowStartTime.Hours
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.OffPeakWindowOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.OffPeakWindowOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.SnapshotOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.SnapshotOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.SoftwareUpdateOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.SoftwareUpdateOptions.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.UseCase.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.UseCase.Status.UpdateDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.VPCOptions.Status.CreationDate
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.VPCOptions.Status.UpdateDate
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# es: domain reads omit CatalogOptions and report the wrong off-peak window hour

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Four domain read/write responses omit the modeled CatalogOptions block and misreport the off-peak maintenance window hour; one of them additionally reports the wrong config-change status. 4 causes.

AWS (common): Smithy: CatalogOptions is a structure {Enabled (@required boolean), Catalog} describing the domain's data-catalog integration, and it is a member of DomainStatus and (wrapped in a status container) of DomainConfig. AWS serializes it on every domain read, defaulted to {"Enabled": false, "Catalog": null} on a domain that has never enabled it. OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours is the hour AWS assigns the domain's default off-peak window; the recorded value for a default window is 6 (recorded behavior only — the model does not state the default).
Emulator (common): omits CatalogOptions entirely and assigns hour 5. The same responses also carry the microsecond-precision timestamp defect filed separately.
Why: CatalogOptions absent means a client cannot read the domain's catalog-integration state at all — a configuration-drift check that diffs DescribeDomainConfig against its desired state sees a member it cannot account for, and a client that reads Enabled without a null guard faults. The wrong window hour means a client that schedules around the reported window schedules against the wrong hour, so its own maintenance collides with the service's.
Fix: the DomainStatus/DomainConfig projection in the es crate's domain state and serializer (default CatalogOptions, correct default off-peak hour).

Cause 1 of 4 — DescribeDomain.DomainStatus: CatalogOptions absent, Hours 5 instead of 6. Traces: domain-upgrade-eligibility-check-history#task#2 (cluster also covers #task#7).
Cause 2 of 4 — DescribeDomains.DomainStatusList[]: the same two defects on the plural read. Traces: opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#2.
Cause 3 of 4 — UpdateDomainConfig.DomainConfig: CatalogOptions absent (AWS returns it wrapped with Status {State 'Active', PendingDeletion false, UpdateVersion <n>}), OffPeakWindowOptions hour wrong, AND ChangeProgressDetails.ConfigChangeStatus reported as 'ApplyingChanges' where AWS reports 'Pending' immediately after the update call. The premature 'ApplyingChanges' makes a client that waits for the change to leave Pending believe the rollout has already started. Traces: opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#3.
Cause 4 of 4 — DescribeDomainConfig.DomainConfig: CatalogOptions absent and OffPeakWindowOptions hour wrong on the read-back. Traces: opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#5.

## Evidence
Cause 1: $.DomainStatus.CatalogOptions: missing (expected {'Catalog': None, 'Enabled': False}, got None); $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours: expected 6, got 5.
Cause 2: $.DomainStatusList[0].CatalogOptions missing (same expected value); $.DomainStatusList[0].OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours expected 6, got 5.
Cause 3: $.DomainConfig.CatalogOptions missing (expected {'Options': {'Catalog': None, 'Enabled': False}, 'Status': {'State': 'Active', 'PendingDeletion': False, 'UpdateVersion': <n>, ...}}, got None); $.DomainConfig.ChangeProgressDetails.ConfigChangeStatus expected 'Pending', got 'ApplyingChanges'; $.DomainConfig.OffPeakWindowOptions.Options.OffPeakWindow.WindowStartTime.Hours diverges.
Cause 4: $.DomainConfig.CatalogOptions missing (expected {'Options': {'Catalog': None, 'Enabled': False}, 'Status': {...'UpdateVersion': <n>}}, got None); OffPeakWindowOptions hour diverges.

## Steps to Reproduce
On a freshly created domain:
1. DescribeDomain — check DomainStatus.CatalogOptions and OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours (domain-upgrade-eligibility-check-history#task#2).
2. DescribeDomains with that domain name — same two members under DomainStatusList[0] (opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#2).
3. UpdateDomainConfig (e.g. a TLS security-policy change) — check DomainConfig.CatalogOptions and ChangeProgressDetails.ConfigChangeStatus in the immediate response (#task#3).
4. DescribeDomainConfig — check DomainConfig.CatalogOptions (#task#5).
