Issue-Source: trace-sweep-divergence
Issue-Trace: es-create-domain-autotune-desired-state-enum
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-create-domain-autotune-desired-state-enum
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|DescribeElasticsearchDomainConfig|2xx->2xx|$.DomainConfig.EBSOptions.Options.Iops
Issue-Key: es|DescribeElasticsearchDomainConfig|2xx->2xx|$.DomainConfig.EBSOptions.Options.Throughput
Issue-Commit: 3af908dbdabb8d6365f130de9a8c9dcadd634cc4

# es DescribeElasticsearchDomainConfig omits the gp3 EBS Iops and Throughput values

> _Note: this issue was identified against the code base at commit `3af908dbdabb8d6365f130de9a8c9dcadd634cc4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeElasticsearchDomainConfig

## Description
One net-new divergence in the es domain-config read.

Cause 1 of 1: DescribeElasticsearchDomainConfig does not report the EBS volume's Iops and Throughput for a gp3-backed domain (fixture es-create-domain-autotune-desired-state-enum, step task#4).
AWS: Smithy: DescribeElasticsearchDomainConfig returns ElasticsearchDomainConfig whose EBSOptions.Options is the EBSOptions structure; its Iops member is documented "Specifies the IOPS for Provisioned IOPS And GP3 EBS volume (SSD)" and its Throughput member "Specifies the Throughput for GP3 EBS volume (SSD)". Recorded behavior: after a domain is created with gp3 EBS storage and no explicit Iops/Throughput, the 200 config read reports both members populated with the service-assigned baseline for a gp3 volume (the recording shows Iops 3000 and Throughput 125 — those are the gp3 baseline values the service fills in, not values the request carried). The members are part of the stored configuration, so every later read of that domain's config reports them.
Emulator: answers 200 with $.DomainConfig.EBSOptions.Options present but $.DomainConfig.EBSOptions.Options.Iops and $.DomainConfig.EBSOptions.Options.Throughput absent (serialized as null/omitted) for the same gp3 domain.
Why: a client that reads the live configuration to learn the volume's provisioned IOPS and throughput — to render it, to compare it against a desired state, or to round-trip it into UpdateElasticsearchDomainConfig — sees the fields as unset. Round-tripping an EBSOptions block read back from the emulator therefore drops the volume's performance settings, and drift/idempotency checks on a gp3 domain report a difference that does not exist on AWS.
Fix: the es domain state must record the gp3 volume's Iops and Throughput when a domain is created or updated with a gp3 EBS volume (defaulting them to the service baseline when the request omits them), and DescribeElasticsearchDomainConfig's serializer must emit both members of EBSOptions.Options.
Traces: es-create-domain-autotune-desired-state-enum#task#4.

No open issue owns this step: the replay reported it with an empty owned_by and no blocking stub. The other open es issues cover timestamp precision, the published package catalog and package version metadata, not the EBS options of a domain's configuration.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true).

es-create-domain-autotune-desired-state-enum#task#4, DescribeElasticsearchDomainConfig, status 200 expected and 200 actual:
  $.DomainConfig.EBSOptions.Options.Iops: missing (expected 3000, got None)
  $.DomainConfig.EBSOptions.Options.Throughput: missing (expected 125, got None)

The recorded 3000/125 are the gp3 baseline the service assigns; the requirement is that both members are reported for a gp3 volume, not those literal numbers for an arbitrary volume.

Model evidence (services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json): EBSOptions.Iops doc "Specifies the IOPS for Provisioned IOPS And GP3 EBS volume (SSD)"; EBSOptions.Throughput doc "Specifies the Throughput for GP3 EBS volume (SSD)"; DescribeElasticsearchDomainConfig output DomainConfig is required (ElasticsearchDomainConfig).

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it.
2. Create an Elasticsearch domain with EBSOptions using the gp3 volume type and no explicit Iops/Throughput (as fixture es-create-domain-autotune-desired-state-enum does in its earlier steps).
3. GET /2015-01-01/es/domain/{DomainName}/config (DescribeElasticsearchDomainConfig) — step task#4 of that fixture.
4. Observe $.DomainConfig.EBSOptions.Options contains no Iops and no Throughput, where AWS reports both for a gp3 volume.
