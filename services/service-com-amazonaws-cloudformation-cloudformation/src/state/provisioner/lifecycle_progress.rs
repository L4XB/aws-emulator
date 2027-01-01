// SPDX-License-Identifier: CC0-1.0

//! What the OWNING service says about a resource's LIFECYCLE PROGRESS: whether the resource
//! it was asked to create has come up yet, what it publishes for one now that it has, and
//! whether it still holds one it was asked to delete.
//!
//! One concern of [`super`], split out of that file so the dispatch enum and the create,
//! update and delete arms stay inside the line bound this project holds a file to — the same
//! split [`super::reported_configuration`] is.

use super::*;

impl Provisioner {
    /// Whether the resource this provisioner CREATED has reached the state the owning
    /// service reports it ready in — read from that service, never decided here.
    ///
    /// Most creates leave the resource ready, so most types answer [`Readiness::Ready`]
    /// without asking anything: the call that created the resource already said everything
    /// there was to say about it. A type whose create is documented to leave the resource
    /// coming up is the exception, and for such a type this is what CloudFormation holds the
    /// resource's creation open on ([`super::stabilising`]) — asked once where the create
    /// answered, and again by [`super::provisioning::advance_stabilisations`] until that
    /// service reports it ready.
    ///
    /// `Err` is the owning service's own refusal of the READ, which says nothing about the
    /// resource: the caller decides what an unanswered read means.
    ///
    /// `declared` is the properties the resource was declared with, where the caller knows
    /// them: a CHILD resource is read back by its parent and its own name, and the parent is
    /// a property of the declaration rather than part of the physical id (an Amazon EKS
    /// add-on's and node group's cluster). An arm that needs none of them ignores it, and
    /// `None` is a declaration the caller does not hold, which such an arm reports as the
    /// refused read it is.
    pub(crate) async fn readiness(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        physical_resource_id: &str,
        declared: Option<&Value>,
    ) -> Result<Readiness, Refusal> {
        match self {
            // "A certificate enters status PENDING_VALIDATION upon being requested"
            // (`CertificateDetail$Status`) and is usable once ACM has issued it, so the
            // resource's creation is finished when ACM reports it `ISSUED` — and the
            // validation records the declaration names hosted zones for are published while
            // it is still waiting on them, which is why this arm reads the declaration.
            Self::AcmCertificate => {
                certificate_readiness(ctx, region, physical_resource_id, declared).await
            }
            // "Private CA is pending creation" is the status a created CA is reported in
            // (`CertificateAuthorityStatus$CREATING`), and its certificate signing request
            // is not available in it, so the resource's creation is finished once that
            // service reports the CA out of it.
            Self::AcmPcaCertificateAuthority => {
                certificate_authority_readiness(ctx, region, physical_resource_id).await
            }
            // `DomainStatus$Created` is "true if domain creation is complete" and
            // `DomainStatus$Processing` "true if OpenSearch Service is processing
            // configuration changes", so a domain the create has just answered for is still
            // coming up and the resource's creation is finished when that service reports it
            // settled.
            Self::OpenSearchServiceDomain => {
                domain_readiness(ctx, region, physical_resource_id).await
            }
            // "The volume state" a created EBS volume is reported in is `creating`
            // (`Volume$State`), and a volume cannot be attached until it is `available`, so
            // the resource's creation is finished once Amazon EC2 reports it there.
            Self::Ec2Volume => volume_readiness(ctx, region, physical_resource_id).await,
            // `CreateDeliveryStream` "is an asynchronous operation that immediately
            // returns. The initial status of the Firehose stream is CREATING. After the
            // Firehose stream is created, its status is ACTIVE and it now accepts data …
            // Attempts to send data to a delivery stream that is not in the ACTIVE state
            // cause an exception", so a stream the create has just answered for cannot take
            // the data a client writes to it and the resource's creation is finished once
            // that service reports it `ACTIVE`.
            Self::FirehoseDeliveryStream => {
                delivery_stream_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateStream` "is an asynchronous operation. Upon receiving a CreateStream
            // request, Kinesis Data Streams immediately returns and sets the stream status
            // to CREATING. After the stream is created, Kinesis Data Streams sets the stream
            // status to ACTIVE. You should perform read and write operations only on an
            // ACTIVE stream", so a stream the create has just answered for serves no read
            // or write yet and the resource's creation is finished once that service reports
            // it `ACTIVE`.
            Self::KinesisStream => {
                kinesis_stream_readiness(ctx, region, physical_resource_id).await
            }
            // "This operation is asynchronous. The response returns the snapshot ARN with the
            // CREATING status" (`CreateSnapshot`), and the snapshot holds no state until it is
            // `READY` — "the value is 0 until the snapshot status is READY"
            // (`SnapshotInfoDetails$SnapshotSizeInBytes`) — so the resource's creation is
            // finished once that service reports it there. A created APPLICATION is returned
            // `READY`, so its own creation is finished where the create answered.
            Self::KinesisAnalyticsV2Resource(kinesisanalyticsv2_applications::Resource::Snapshot) => {
                Box::pin(kinesisanalyticsv2_snapshot_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // "Upon receiving the request, Amazon Kinesis Data Streams returns immediately with
            // the channel in the CREATING state" (`CreateChannel`), in which the channel
            // delivers nothing, so the resource's creation is finished once that service
            // reports it `ACTIVE`.
            Self::KinesisChannel => {
                Box::pin(kinesis_channel_readiness(ctx, region, physical_resource_id)).await
            }
            // A registered consumer "can't read data while in the CREATING or DELETING states"
            // (`Consumer$ConsumerStatus`), so the resource's creation is finished once that
            // service reports it `ACTIVE`.
            Self::KinesisStreamConsumer => {
                Box::pin(kinesis_stream_consumer_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // "If the status is UPDATING, you cannot update the domain name"
            // (`DomainName$domainNameStatus`), and an edge-optimized domain is served by a
            // CloudFront distribution that is not in place when the create answers, so the
            // resource's creation is finished once API Gateway reports the domain
            // `AVAILABLE`.
            Self::ApiGatewayDomainName => {
                domain_name_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateVpcLink` answers the link `PENDING` — its network interfaces are not
            // attached yet — and no private integration carries traffic through a link that is
            // not `AVAILABLE`, so the resource's creation is finished once API Gateway v2
            // reports it there ([`super::apigatewayv2_vpc_links`]).
            Self::ApiGatewayV2VpcLink => {
                Box::pin(apigatewayv2_vpc_link_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // "A status of `available` means the proxy is ready to handle requests. Other
            // values indicate that you must wait for the proxy to be ready, or take some
            // action to resolve an issue" (`DBProxy$Status`), so a proxy the create has
            // just answered for handles no connection yet and the resource's creation is
            // finished once Amazon RDS reports it `available`.
            Self::RdsDbProxy => db_proxy_readiness(ctx, region, physical_resource_id).await,
            // "When the cluster is in the `creating` state, only cluster-level information
            // is displayed" (`DescribeCacheClusters`) and the cluster serves nothing in it,
            // so the resource's creation is finished once Amazon ElastiCache reports it
            // `available`.
            Self::ElastiCacheCacheCluster => {
                Box::pin(cache_cluster_readiness(ctx, region, physical_resource_id)).await
            }
            // `CreateServerlessCache` answers the cache `creating`, in which it has no
            // endpoint and serves no client, so the resource's creation is finished once
            // Amazon ElastiCache reports it `available`.
            Self::ElastiCacheServerlessCache => {
                Box::pin(serverless_cache_readiness(ctx, region, physical_resource_id)).await
            }
            // `CreateReplicationGroup` answers the group `creating`, in which it publishes no
            // endpoint and serves no client, so the resource's creation is finished once
            // Amazon ElastiCache reports it `available`.
            Self::ElastiCacheReplicationGroup => {
                Box::pin(replication_group_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                    declared,
                ))
                .await
            }
            // `CreateDBInstance` answers the instance `creating`, in which it serves no
            // connection and publishes no endpoint a client can reach, so the resource's
            // creation is finished once Amazon RDS reports it `available` — which is also
            // what the rest of a stack needs before it can use the database.
            Self::RdsDbInstance => {
                Box::pin(db_instance_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                    declared,
                ))
                .await
            }
            // `CreateDBCluster` answers the cluster `creating`, in which it serves no
            // connection and publishes no endpoint a client can reach, so the resource's
            // creation is finished once Amazon RDS reports it `available` — which is also
            // what a member DB instance of the same stack needs before it can join it.
            Self::RdsDbCluster => {
                Box::pin(db_cluster_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                    declared,
                ))
                .await
            }
            // The Amazon Neptune cluster is in exactly that position: its create is the same
            // front door's and answers the cluster `creating`, in which it serves no
            // connection and publishes no endpoint a client can reach — so the resource's
            // creation is finished once that service reports it `available`
            // ([`super::neptune_relational`]).
            Self::NeptuneDbCluster => {
                Box::pin(db_cluster_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                    declared,
                ))
                .await
            }
            // And the Amazon Neptune INSTANCE is in the position the Amazon RDS one is: its
            // create is the same front door's and answers the instance `creating`, in which it
            // serves no connection and publishes no endpoint a client can reach — so the
            // resource's creation is finished once that service reports it `available`, which
            // is also when the cluster it joined reports it as one of its members.
            Self::NeptuneDbInstance => {
                Box::pin(db_instance_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                    declared,
                ))
                .await
            }
            // The Amazon DocumentDB cluster and instance are in exactly that position: their
            // creates are the same front door's, and each answers the resource `creating`, in
            // which it serves no connection and publishes no endpoint a client can reach —
            // so the resource's creation is finished once that service reports it
            // `available` ([`super::docdb_resources`]).
            Self::DocdbDbCluster => {
                Box::pin(db_cluster_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                    declared,
                ))
                .await
            }
            Self::DocdbDbInstance => {
                Box::pin(db_instance_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                    declared,
                ))
                .await
            }
            // Either snapshot create answers the snapshot `creating`, in which "percent
            // progress" is 0 and nothing can be restored from it, so the resource's creation
            // is finished once Amazon RDS reports it `available`.
            Self::RdsDbSnapshot => {
                Box::pin(rds_snapshots::snapshot_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                    rds_snapshots::DB_SNAPSHOT_CALLS,
                ))
                .await
            }
            Self::RdsClusterSnapshot => {
                Box::pin(rds_snapshots::snapshot_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                    rds_snapshots::DB_CLUSTER_SNAPSHOT_CALLS,
                ))
                .await
            }
            // An Amazon Redshift manual snapshot is in exactly that position: its create
            // answers the snapshot `creating`, in which nothing can be restored from it, so
            // the resource's creation is finished once that service reports it `available`
            // ([`redshift_cluster_snapshots`]).
            Self::RedshiftSnapshot => {
                Box::pin(redshift_cluster_snapshots::cluster_snapshot_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // `CreateDBClusterEndpoint` answers the endpoint `creating`, in which it resolves
            // to nothing and serves no connection, so the resource's creation is finished once
            // Amazon RDS reports it `available`.
            Self::RdsDbClusterEndpoint => {
                Box::pin(rds_cluster_endpoints::cluster_endpoint_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // "When you create a new cluster, the Amazon EKS API server endpoint is private
            // to your VPC" only once the control plane is up: a created cluster is reported
            // `CREATING` and "you must wait for the cluster status to become ACTIVE before
            // you can … add nodes" (`CreateCluster` / `Cluster$status`), so the resource's
            // creation is finished once that service reports it `ACTIVE`.
            Self::EksCluster => eks_cluster_readiness(ctx, region, physical_resource_id).await,
            // An add-on is reported `CREATING` while Amazon EKS applies its Kubernetes
            // resources to the cluster and a node group while that service brings its
            // instances up, so in neither does the resource the declaration asked for serve
            // the cluster yet: each is held open until that service reports it `ACTIVE`,
            // read by the cluster the declaration names and the resource's own name.
            Self::EksAddon => {
                let identity = eks_child_identity(EKS_ADDON, declared, physical_resource_id)?;
                eks_addon_readiness(ctx, region, &identity).await
            }
            Self::EksNodegroup => {
                let identity = eks_child_identity(EKS_NODEGROUP, declared, physical_resource_id)?;
                eks_nodegroup_readiness(ctx, region, &identity).await
            }
            // An identity provider configuration is `CREATING` while Amazon EKS carries out
            // the update that associates it, in which the cluster does not trust the issuer
            // yet, so the resource is held open until that service reports it `ACTIVE`, read
            // by the cluster the declaration names and the configuration's own name.
            Self::EksIdentityProviderConfig => {
                let identity = eks_child_identity(
                    eks_identity_provider_config::EKS_IDENTITY_PROVIDER_CONFIG,
                    declared,
                    physical_resource_id,
                )?;
                eks_identity_provider_config_readiness(ctx, region, &identity).await
            }
            // A capability is `CREATING` while Amazon EKS provisions the infrastructure that
            // runs its software, so nothing is reconciling anything in the cluster yet: the
            // resource is held open until that service reports it `ACTIVE`, read by the
            // cluster the declaration names and the capability's own name. A certificate
            // authority is held open on its trust DISTRIBUTION, which is what says the
            // cluster's managed components trust it ([`eks_capabilities`]).
            Self::EksCapability => {
                let identity = eks_capability_identity(
                    eks_capabilities::EKS_CAPABILITY,
                    declared,
                    physical_resource_id,
                )?;
                eks_capability_readiness(ctx, region, &identity).await
            }
            Self::EksCertificateAuthority => {
                let identity = eks_child_identity(
                    eks_capabilities::EKS_CERTIFICATE_AUTHORITY,
                    declared,
                    physical_resource_id,
                )?;
                eks_certificate_authority_readiness(ctx, region, &identity).await
            }
            // `CreateKnowledgeBase` answers 202 with the knowledge base `CREATING` — "the
            // knowledge base is being created", in which it cannot be queried — so the
            // resource's creation is finished once Amazon Bedrock Agent reports it `ACTIVE`.
            Self::BedrockKnowledgeBase => {
                knowledge_base_readiness(ctx, region, physical_resource_id).await
            }
            // The modelled `DataSource$status` documents `AVAILABLE` as the status of a data
            // source that "has been created and is ready for ingestion into the knowledge
            // base", so a data source still `CREATING` serves no ingestion yet and the
            // resource's creation is finished once that service reports it `AVAILABLE`.
            Self::BedrockDataSource => {
                data_source_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateRetrievalInstruction` and `UpdateRetrievalInstruction` each answer 202 with
            // the instruction's `lastTransitionStatus` still `CREATING` or `UPDATING` — "the
            // operation is still running", in which nothing can resolve the instruction's new
            // content and a further update, a version cut and its own delete are all refused —
            // so the resource is held open until Amazon Bedrock Agent reports the content review
            // settled and the instruction `ACTIVE`.
            Self::BedrockRetrievalInstruction => {
                Box::pin(retrieval_instruction_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // `CreateFlow` leaves the flow `NotPrepared` and the preparation this type's
            // create then asks for answers it `Preparing` — in neither can the flow be
            // invoked — so the resource is held open until Amazon Bedrock Agent reports the
            // flow `Prepared`.
            Self::BedrockFlow => flow_readiness(ctx, region, physical_resource_id).await,
            // `CreateDataAutomationProject` answers the project `IN_PROGRESS` — Amazon Bedrock
            // Data Automation is still building it, and an inference run against it in that
            // state has nothing to run — so the resource is held open until that service reports
            // the project `COMPLETED`. A blueprint and a library are complete as their creates
            // answer, which is what that arm says of them.
            Self::BedrockDataAutomation(kind) => {
                bedrock_data_automation_readiness(ctx, region, kind, physical_resource_id).await
            }
            // `CreateDomain` answers the governance domain's `DomainStatus`, which is
            // `CREATING` until Amazon DataZone has stood the domain up — a domain in that
            // state takes none of the resources a stack declares beside it — so a DOMAIN is
            // held open until that service reports it `AVAILABLE`. The three resources a
            // domain HOLDS carry no status at all and are complete as their creates answer,
            // which is what that arm says of them. Boxed, as the arms that reach a service
            // through another of this emulator's own are.
            Self::DataZoneResource(datazone_resources::Resource::Domain) => {
                Box::pin(datazone_domain_readiness(ctx, region, physical_resource_id)).await
            }
            // `ImportHypervisorConfiguration` leaves the hypervisor `PENDING` — the first of
            // the states `HypervisorDetails$State` documents, in which Backup Gateway has not
            // reached the host yet, so no gateway can be associated with it and no metadata
            // sync of it would report anything — so the resource is held open until that
            // service reports the hypervisor `ONLINE`.
            Self::BackupGatewayHypervisor => {
                backup_gateway_hypervisor_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateLogicallyAirGappedBackupVault` answers the vault `CREATING` — "the current
            // state of the vault", in which it holds no recovery point — and `CreateReportPlan`
            // leaves the plan `CREATE_IN_PROGRESS`, in which no report job of it would run, so
            // each of those resources is held open until AWS Backup reports it settled. The
            // other three of that family are complete as their creates answer, which is what
            // that arm says of them.
            Self::BackupResource(resource_kind) => {
                Box::pin(backup_resource_readiness(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                    declared,
                ))
                .await
            }
            // `CreateLegalHold` answers the hold `CREATING`, in which it restrains no recovery
            // point and a cancellation of it is refused, so the resource is held open until AWS
            // Backup reports the hold in force
            // ([`backup_legal_holds::backup_legal_hold_readiness`]).
            Self::BackupLegalHold => {
                Box::pin(backup_legal_hold_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // `CreatePipe` answers the pipe `CREATING` and `UpdatePipe` answers it
            // `UPDATING` — "the state the pipe is in" — and in neither does the pipe carry
            // the configuration the declaration asked for, so the resource is held open
            // until EventBridge Pipes reports it resting ([`event_pipes::readiness`]).
            Self::PipesPipe => event_pipes::readiness(ctx, region, physical_resource_id).await,
            // `CreateEndpoint` answers a global endpoint `CREATING` and `UpdateEndpoint`
            // answers it `UPDATING` — in neither has EventBridge published the address events
            // reach the endpoint at — so the resource is held open until that service reports
            // it `ACTIVE` ([`event_endpoints::readiness`]).
            Self::EventsEndpoint => {
                event_endpoints::readiness(ctx, region, physical_resource_id).await
            }
            // `CreateACL` answers an ACL `creating` and `UpdateACL` answers it `modifying` —
            // in neither does the ACL hold the membership the declaration asked for, since
            // Amazon MemoryDB reports the change as the ACL's `PendingChanges` until it has
            // settled — and `UpdateUser` answers a user `modifying`, in which that service
            // refuses a delete of it and any further update. So either resource is held open
            // until that service reports it `active`
            // ([`memorydb_access::memorydb_access_readiness`]). A CREATED user is answered
            // `active` outright, which is what that arm reports for it without waiting. Boxed,
            // as the arms that reach a service through another of this emulator's own are.
            Self::MemoryDbAccess(access) => {
                Box::pin(memorydb_access_readiness(
                    ctx,
                    region,
                    access,
                    physical_resource_id,
                ))
                .await
            }
            // A created environment is `CREATING` — "the request to create the environment is
            // in progress" — and one whose VPC endpoints the caller owns is `PENDING` until
            // they exist, while an accepted update walks `CREATING_SNAPSHOT` and `UPDATING`;
            // in none of those does the environment carry what the deployment asked for, so
            // the resource is held open until Amazon MWAA reports it `AVAILABLE`.
            Self::MwaaEnvironment => {
                mwaa_environment_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateStream` "is an asynchronous operation" and `CreateSignalingChannel` leaves
            // the channel coming up the same way: a created stream takes no media and a created
            // channel carries no signaling until Amazon Kinesis Video Streams reports it
            // `ACTIVE`, so the resource is held open until it does.
            Self::KinesisVideoResource(kind) => {
                Box::pin(kinesis_video_readiness(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // `CreateFHIRDatastore` answers the data store `CREATING` — "the data store
            // status" a store is in while HealthLake brings it up, in which its FHIR endpoint
            // serves no interaction — so the resource is held open until that service reports
            // it `ACTIVE` ([`healthlake_resources::fhir_datastore_readiness`]). (A data
            // transformation PROFILE needs no arm: its create makes it in DRAFT state, which
            // is readable as that call answers.)
            Self::HealthLakeFhirDatastore => {
                fhir_datastore_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateMonitor` answers the monitor `PENDING` — the state Amazon CloudWatch Internet
            // Monitor reports it in while it builds the monitor, in which it publishes no internet
            // measurement — so the resource is held open until that service reports it settled
            // ([`internetmonitor_monitors::internetmonitor_monitor_readiness`]).
            Self::InternetMonitorMonitor => {
                Box::pin(internetmonitor_monitor_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // `CreateLicenseEndpoint` answers the endpoint `CREATE_IN_PROGRESS` — the status AWS
            // Deadline Cloud reports it in while it stands the endpoint up, in which it serves no
            // licence — so the resource is held open until that service reports it `READY`
            // ([`deadline_resources::license_endpoint_readiness`]). A metered product needs no
            // arm: `PutMeteredProduct` answers once the binding is in force.
            Self::DeadlineResource(deadline_resources::Resource::LicenseEndpoint) => {
                Box::pin(license_endpoint_readiness(ctx, region, physical_resource_id)).await
            }
            // `CreateDatastore` answers a HealthImaging data store `CREATING` — a status in
            // which that service serves no import into the store and refuses its delete — so
            // the resource is held open until it reports the store `ACTIVE`
            // ([`health_imaging_datastores::health_imaging_datastore_readiness`]).
            Self::HealthImagingDatastore => {
                health_imaging_datastore_readiness(ctx, region, physical_resource_id).await
            }
            // A created directory is `Requested` and then `Creating` — its domain controllers
            // are still being built, and it serves no directory traffic in either stage — so
            // the resource is held open until Directory Service reports it `Active`, which is
            // also when the alias and the single sign-on flag the declaration asks for are
            // applied: that service takes either only on a directory that is serving.
            Self::DirectoryServiceDirectory(_) => {
                ds_directory_readiness(ctx, region, physical_resource_id, declared).await
            }
            // `CreateCluster` answers a cluster `CREATE_IN_PROGRESS` — CloudHSM is still placing
            // its hardware, and the cluster takes no HSM and no initialization in that state —
            // so the resource is held open until that service reports the cluster created
            // ([`cloudhsm_clusters::cloudhsm_cluster_readiness`]).
            Self::CloudHsmCluster => {
                cloudhsm_cluster_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateAssetModel` answers an asset model `CREATING` and `UpdateAssetModel`
            // answers it `UPDATING` — IoT SiteWise is still applying the definition, and no
            // asset can be created from a model in the first of those — so the resource is held
            // open until that service reports the model `ACTIVE`, and FAILS on the `FAILED` it
            // settles a definition it could not apply at
            // ([`iotsitewise_asset_models::asset_model_readiness`]).
            Self::IotSiteWiseAssetModel => {
                asset_model_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateCluster` answers a cluster `creating`, in which it serves no connection
            // and publishes no endpoint at all, so the resource's creation is finished once
            // Amazon Redshift reports it `available`.
            Self::RedshiftCluster => {
                Box::pin(redshift_cluster_readiness(ctx, region, physical_resource_id)).await
            }
            // `CreateNotebookInstance` answers the instance `Pending` — SageMaker creates
            // its network interface and launches the ML compute instance after the create
            // has answered, and the instance serves no Jupyter session and mints no
            // presigned URL until it is `InService` — so the resource is held open until
            // that service reports it there
            // ([`sagemaker_resources::notebook_instance_readiness`]).
            Self::SageMakerNotebookInstance => {
                notebook_instance_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateEndpoint` answers the endpoint `Creating` — SageMaker launches the ML
            // compute instances of its production variants after the create has answered, and
            // the endpoint serves no inference and takes no inference component until it is
            // `InService` — so the resource is held open until that service reports it there
            // ([`sagemaker_resources::sagemaker_endpoint_readiness`]).
            Self::SageMakerEndpoint => {
                sagemaker_endpoint_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateDocument` answers a document `Creating` — "the document is being
            // created" — and Systems Manager reports it `Active` once it is in place, so the
            // resource is held open until that service resolves the document by the name the
            // stack publishes ([`ssm_documents::ssm_document_readiness`]).
            Self::SsmDocument => {
                ssm_document_readiness(ctx, region, physical_resource_id).await
            }
            // A changed task definition, network configuration or load balancer starts a NEW
            // deployment of the service — "when you update any of these parameters, Amazon ECS
            // starts new tasks with the new configuration" (`UpdateService`) — which REPLACES
            // the task set it inherited rather than taking over as the call answers, so the
            // resource is held open while that service still reports the deployment being
            // replaced ([`ecs_services::ecs_service_readiness`]). A service this resource
            // CREATES replaces nothing, so that read ends the wait at once. Boxed, as the arms
            // that reach another of this emulator's own services are.
            Self::EcsService => {
                Box::pin(ecs_service_readiness(ctx, region, physical_resource_id)).await
            }
            // `CreateCapacityProvider` answers a provider whose capacity Amazon ECS has to
            // stand up `PROVISIONING` — "Only capacity providers in an ACTIVE state can be
            // used in a cluster" — so the resource is held open until that service reports it
            // there ([`ecs_capacity_providers::ecs_capacity_provider_readiness`]). A provider
            // over an Auto Scaling group the caller already has is answered `ACTIVE`, so that
            // read ends the wait at once.
            Self::EcsCapacityProvider => {
                ecs_capacity_provider_readiness(ctx, region, physical_resource_id).await
            }
            // `PutClusterCapacityProviders` leaves the cluster's attachments
            // `UPDATE_IN_PROGRESS` — "the available capacity or capacity providers are
            // updating", the state a second association of the same cluster is refused in —
            // so the resource is held open until Amazon ECS reports the update finished
            // ([`ecs_cluster_capacity_providers::cluster_capacity_providers_readiness`]).
            Self::EcsClusterCapacityProviderAssociations => {
                cluster_capacity_providers_readiness(ctx, region, physical_resource_id).await
            }
            // A cluster whose own declaration associates capacity providers starts that very
            // same update: `CreateCluster` takes `capacityProviders` and
            // `defaultCapacityProviderStrategy` ([`application_services::ECS_CLUSTER_MEMBERS`]),
            // and "when using a capacity provider with a cluster, the capacity provider and
            // associated resources are returned as cluster attachments" — so the create leaves
            // the cluster's attachments `UPDATE_IN_PROGRESS`, the state in which Amazon ECS
            // refuses every further mutation of that cluster, its own `DeleteCluster` included
            // ("cluster attachments must be in UPDATE_COMPLETE or UPDATE_FAILED state before
            // they can be updated"). The resource is therefore held open until that service
            // reports the update finished, exactly as the association resource is — the same
            // read, because it is the same update
            // ([`ecs_cluster_capacity_providers::cluster_capacity_providers_readiness`]). A
            // cluster declared with no capacity providers has no such update to wait for and
            // reports no attachments status at all, which that read answers ready without a
            // wait.
            Self::EcsCluster => {
                cluster_capacity_providers_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateGraph` answers the graph `CREATING` — a graph serves no query and
            // publishes no endpoint in it — and `CreateGraphSnapshot` answers the snapshot
            // `CREATING`, in which there is nothing to restore from, so each resource is held
            // open until Neptune Analytics reports it `AVAILABLE`.
            Self::NeptuneGraphGraph => {
                neptune_graph_readiness(ctx, region, physical_resource_id).await
            }
            Self::NeptuneGraphGraphSnapshot => {
                graph_snapshot_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateWorkgroup` answers the workgroup `CREATING` — in which it serves no
            // connection and publishes no reachable endpoint — and `CreateSnapshot` answers the
            // snapshot `CREATING`, in which there is nothing to restore from, so each resource
            // is held open until Amazon Redshift Serverless reports it `AVAILABLE`. (A
            // NAMESPACE is answered `AVAILABLE` by its own create, so it needs no arm.)
            Self::RedshiftServerlessWorkgroup => {
                workgroup_readiness(ctx, region, physical_resource_id).await
            }
            Self::RedshiftServerlessSnapshot => {
                redshift_serverless_snapshot_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateCollection` answers the collection `CREATING` — in which it publishes
            // no reachable endpoint and takes no index — so the resource's creation is
            // finished once OpenSearch Serverless reports it `ACTIVE`, which is also what
            // the rest of a stack needs before it can use the collection.
            Self::OpenSearchServerlessCollection => {
                collection_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateVpcEndpoint` answers the endpoint `PENDING` — a "Pending VPCEndpoint
            // resource", through which no client reaches a collection yet — and OpenSearch
            // Serverless reports it `ACTIVE` once it "is ready to use", so the resource's
            // creation is finished once that service reports it there.
            Self::OpenSearchServerlessVpcEndpoint => {
                vpc_endpoint_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateApplication` answers the application `CREATING` — Application Insights is
            // still onboarding the resources of the group it was created over, and the
            // components a configuration is applied to are not there in it — so the resource is
            // held open until that service reports the onboarding finished.
            Self::ApplicationInsightsApplication => {
                application_readiness(ctx, region, physical_resource_id, declared).await
            }
            // `AuthorizeClientVpnIngress` answers the rule `authorizing` — in which it grants
            // no client access to the network yet — and Amazon EC2 reports it `active` once
            // it does, so the resource's creation is finished once that service reports it
            // there ([`client_vpn::client_vpn_authorization_rule_readiness`]).
            Self::Ec2ClientVpnAuthorizationRule => {
                client_vpn_authorization_rule_readiness(ctx, region, declared).await
            }
            // `CreateInstanceConnectEndpoint` answers the endpoint `create-in-progress` — in
            // which no client can connect through it — and Amazon EC2 reports it
            // `create-complete` once one can, so the resource's creation is finished once that
            // service reports it there
            // ([`ec2_instance_connect_endpoints::instance_connect_endpoint_readiness`]).
            Self::Ec2InstanceConnectEndpoint => {
                Box::pin(instance_connect_endpoint_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // Each of these Amazon Bedrock AgentCore creates answers `202 Accepted` with the
            // resource in the transient status its own family documents — a runtime, a
            // gateway and a target `CREATING`, a memory `CREATING` on its way to `ACTIVE` —
            // and in none of them does the resource serve anything, so each is held open
            // until that control plane reports it up. (The two SANDBOX types are not here:
            // either create answers the sandbox `READY`.)
            Self::BedrockAgentCoreRuntime => {
                agentcore_runtime_readiness(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreMemory => {
                agentcore_memory_readiness(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreGateway => {
                agentcore_gateway_readiness(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreGatewayTarget => {
                agentcore_gateway_target_readiness(ctx, region, physical_resource_id).await
            }
            // Most of the rest of that estate is in the same position: a dataset, an
            // evaluator, a consent portal, a policy engine, a policy, a gateway rate limit, a
            // gateway rule, an online evaluation config and a runtime endpoint are each
            // answered in the transient status their own family documents and serve nothing
            // in it, so each is held open until that control plane reports it up. The types
            // whose creates report no status at all answer ready without asking anything
            // ([`bedrock_agentcore_estate`] decides that per type).
            Self::BedrockAgentCoreEstate(resource_kind) => {
                agentcore_estate_readiness(ctx, region, resource_kind, physical_resource_id)
                    .await
            }
            // `CreateDirectConnectGateway` answers the gateway `pending` — "the initial state
            // after calling CreateDirectConnectGateway", in which it passes no traffic — and
            // `CreateResiliencyGroup` answers the group `pending` the same way, so each
            // resource is held open until AWS Direct Connect reports it `available`
            // ([`directconnect_resources`]).
            Self::DirectConnectGateway => {
                direct_connect_gateway_readiness(ctx, region, physical_resource_id).await
            }
            Self::DirectConnectResiliencyGroup => {
                resiliency_group_readiness(ctx, region, physical_resource_id).await
            }
            // "Creating a dataset takes a while to complete. Use DescribeDataset to check the
            // current status. The dataset created successfully if the value of Status is
            // CREATE_COMPLETE", so a dataset the create has just answered for holds nothing a
            // model could train on yet and the resource's creation is finished once Amazon
            // Rekognition reports it `CREATE_COMPLETE` ([`rekognition_resources`]).
            Self::RekognitionDataset => {
                rekognition_dataset_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateConfigurationManager` answers the manager with its deployment still
            // walking the phases Quick Setup publishes for one (`INITIALIZING`, `DEPLOYING`,
            // `SUCCEEDED`) — a configuration manager IS the deployment of its definitions, and
            // no configuration of it is in place until that work has succeeded — so the
            // resource's creation is finished once that service reports the deployment
            // `SUCCEEDED` ([`ssm_quicksetup_configuration_managers`]).
            Self::SsmQuickSetupConfigurationManager => {
                configuration_manager_readiness(ctx, region, physical_resource_id).await
            }
            // `CreateEnvironment` "launches an environment for the specified application"
            // and answers while that launch is still running, so the environment it answers
            // for is `Launching` — not yet "available to have an action performed on it,
            // such as update or terminate" — and the resource's creation is finished once
            // Elastic Beanstalk reports it `Ready` ([`eb_environment_readiness`]).
            Self::ElasticBeanstalkEnvironment => {
                eb_environment_readiness(ctx, region, physical_resource_id).await
            }
            // "The canary is created in the `CREATING` state" and runs nothing in it, so the
            // resource's creation is finished once Synthetics reports the canary out of that
            // state — and a declared `StartCanaryAfterCreation` is the `StartCanary` call the
            // provider makes then, which is why this arm reads the declaration
            // ([`synthetics_resources::canary_readiness`]).
            Self::SyntheticsCanary => {
                canary_readiness(ctx, region, physical_resource_id, declared).await
            }
            // "The initial state of the builder is PENDING. When it is ready, the state is
            // RUNNING" — an image builder produces no image while its instance is still
            // coming up, so that resource is held open until Amazon AppStream 2.0 reports it
            // `RUNNING`. The other three types of that family answer ready with nothing asked
            // of that service: a fleet is created stopped, and a stack and an association are
            // complete the moment their call answers
            // ([`appstream_resources::appstream_readiness`]).
            Self::AppStreamResource(resource_kind) => {
                Box::pin(appstream_readiness(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // `CreateCluster` and `CreateClusterV2` each answer the cluster `CREATING`, and a
            // cluster in that state has no brokers: Amazon MSK refuses `GetBootstrapBrokers`,
            // `CreateTopic` and `BatchAssociateScramSecret` on it, so a client told the stack
            // is complete would be refused the very calls it deploys a cluster to make. Both
            // types are therefore held open until that service reports the cluster `ACTIVE`
            // ([`msk_cluster_readiness`], which reads the v2 surface that serves either kind).
            Self::MskCluster | Self::MskServerlessCluster => {
                msk_cluster_readiness(ctx, region, physical_resource_id).await
            }
            // Every one of the four Amazon VPC Lattice RESOURCE-ACCESS creates answers the
            // resource `CREATE_IN_PROGRESS`, and in that status nothing reaches it: no
            // resource is reached through a gateway still being opened, and no client of a
            // service network reaches a configuration whose association is still being made.
            // So each is held open until that service reports the resource `ACTIVE`
            // ([`vpc_lattice_resources::vpc_lattice_resource_readiness`]).
            Self::VpcLatticeResource(kind) => {
                vpc_lattice_resources::vpc_lattice_resource_readiness(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                )
                .await
            }
            // `CreateWorkspace` answers the workspace `CREATING` — "Workspace is being created.
            // Deletion is disallowed until status is ACTIVE" — and Amazon Managed Service for
            // Prometheus refuses a rule groups namespace, an alert manager definition, a logging
            // configuration and a workspace configuration while the workspace is not `ACTIVE`, so
            // the workspace is held open until it reports it there; that is also the one moment
            // the sub-resources the declaration asks for can be written, which is why this arm
            // reads the declaration ([`aps_resources::aps_workspace_readiness`]).
            Self::ApsWorkspace => {
                Box::pin(aps_workspace_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                    declared,
                ))
                .await
            }
            // A detector, a policy and a namespace are each answered in a transient status by
            // their own create — a detector and a namespace `CREATING`, a policy `CREATING`
            // ("Update/Deletion is disallowed until Resource-based Policy is ACTIVE and Workspace
            // is ACTIVE") — and in it the detector evaluates nothing, the namespace's rules are
            // not loaded and the grant is not in force, so each is held open until that service
            // reports it `ACTIVE`. Boxed, as the arms that reach a service through another of
            // this emulator's own are.
            Self::ApsAnomalyDetector => {
                Box::pin(aps_anomaly_detector_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::ApsResourcePolicy => {
                Box::pin(aps_resource_policy_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::ApsRuleGroupsNamespace => {
                Box::pin(aps_rule_groups_namespace_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // `CreateWorkspace` answers `202 Accepted` with the workspace `CREATING`
            // ("Workspace is being created"), in which Amazon Managed Grafana serves no Grafana
            // API for it and takes no change to it, so the resource's creation is held open
            // until that service reports the workspace `ACTIVE`
            // ([`databases_and_networks::grafana_workspace_readiness`]). Boxed, as the arms that
            // reach a service through another of this emulator's own are.
            Self::GrafanaWorkspace => {
                Box::pin(grafana_workspace_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // The Agent Registry control plane's creates are both asynchronous: a created
            // registry is `CREATING`, in which that service refuses to create a record in it, and
            // a created record is `CREATING` while its descriptors are processed. So each
            // resource is held open until that service reports it settled
            // ([`agent_registry_resources`]). Boxed, as the arms that reach a service through
            // another of this emulator's own are.
            Self::AgentRegistryRegistry => {
                Box::pin(agent_registry_readiness(ctx, region, physical_resource_id)).await
            }
            Self::AgentRegistryRegistryRecord => {
                Box::pin(agent_registry_record_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A DevOps Agent PRIVATE CONNECTION's creation is asynchronous: "The creation is
            // asynchronous and returns CREATE_IN_PROGRESS status", so the resource is held open
            // until that service reports the connection `ACTIVE`. An ASSOCIATION is a different
            // case: its create resolves every role the configuration names before storing it and
            // the validation that follows sets its status, so what is asked here is whether that
            // service reports it VALIDATED ([`devops_agent_resources`]). An AGENT SPACE is
            // reported in no transient status at all and answers ready through the fallback
            // below. Boxed, as the arms that reach a service through another of this emulator's
            // own are.
            Self::DevOpsAgentPrivateConnection => {
                Box::pin(devops_agent_private_connection_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::DevOpsAgentAssociation => {
                Box::pin(devops_agent_association_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // `CreateWorkflow` and `CreateWorkflowVersion` each answer the resource `CREATING`,
            // in which no run can be started from it, so a workflow's and a version's creation
            // is finished once AWS HealthOmics reports it `ACTIVE`; the two STORES and the run
            // cache are usable as soon as their creates answer, which that arm reports ready
            // without asking. Boxed, as the arms that reach a service through another of this
            // emulator's own are.
            Self::OmicsResource(resource_kind) => {
                Box::pin(omics_resource_readiness(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // `CreateScalingPlan` leaves the plan in `CreationInProgress` — "the scaling plan is
            // being created" — in which AWS Auto Scaling has not yet installed the target
            // tracking scaling policies the instructions ask for, so the resource's creation is
            // finished once that service reports the plan active
            // ([`super::autoscaling_plans`]).
            Self::AutoScalingPlansScalingPlan => {
                Box::pin(autoscaling_plans::autoscaling_plans_scaling_plan_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // `CreateBroker` "is asynchronous": it answers with the broker still
            // `CREATION_IN_PROGRESS`, serving no client and publishing no `BrokerInstances`, so
            // the resource's creation is finished once Amazon MQ reports the broker up
            // ([`super::mq_brokers`]). Boxed, as the arms that reach a service through another
            // of this emulator's own are.
            Self::MqBroker => {
                Box::pin(mq_broker_readiness(ctx, region, physical_resource_id)).await
            }
            // A custom vocabulary and a medical custom vocabulary are PENDING when their
            // create answers — "the processing state of your custom vocabulary. If the state
            // is READY, you can use the custom vocabulary in a `StartTranscriptionJob`
            // request" — so the resource's creation is finished once Amazon Transcribe reports
            // the build READY ([`super::transcribe_resources`]). Its vocabulary FILTER and its
            // Call Analytics CATEGORY report no state at all and are ready as their create
            // answers, which that arm answers without asking anything. Boxed, as the arms that
            // reach a service through another of this emulator's own are.
            Self::TranscribeResource(kind) => {
                Box::pin(transcribe_resource_readiness(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // `CreateParallelData` answers the resource `CREATING` — "when the parallel data is
            // ready for you to use, the status is `ACTIVE`" — so its creation is finished once
            // Amazon Translate reports it ACTIVE ([`super::translate_resources`]). A custom
            // terminology reports no state at all and is ready as its import answers, which
            // that arm answers without asking anything. Boxed, as the arms that reach a service
            // through another of this emulator's own are.
            Self::TranslateResource(kind) => {
                Box::pin(translate_resource_readiness(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // `CreateDocumentClassifier` answers a classifier that is still being trained — "if
            // the status is `TRAINED` the classifier is ready to use" — so its creation is
            // finished once Amazon Comprehend reports the model trained
            // ([`super::comprehend_document_classifier`]). Boxed, as the arms that reach a
            // service through another of this emulator's own are.
            Self::ComprehendDocumentClassifier => {
                Box::pin(comprehend_document_classifier_readiness(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // `CreateIndex` answers the index `CREATING` — "Resource Explorer is creating the
            // index" — and a promotion to `AGGREGATOR` answers it `UPDATING`, so the resource is
            // held open until that service reports it `ACTIVE`
            // ([`super::resource_explorer::resource_explorer_readiness`]). A view and a
            // default-view association report no state at all and are usable as their calls
            // answer, which that arm answers without asking anything. Boxed, as the arms that
            // reach a service through another of this emulator's own are.
            Self::ResourceExplorer(kind) => {
                Box::pin(resource_explorer_readiness(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            _ => Ok(Readiness::Ready),
        }
    }

    /// The attributes the owning service publishes for the resource this provisioner created
    /// now that it reports the resource UP — the ones its create answer could not carry,
    /// because the resource did not have them yet.
    ///
    /// Only a type whose create leaves the resource coming up has any ([`Self::readiness`]),
    /// and only where that type publishes an attribute the owning service fills in when the
    /// resource is running; every other type answers nothing, so its records stay exactly
    /// what its create reported.
    ///
    /// `Err` is the owning service's own refusal of the READ: the caller decides what an
    /// unanswered read means, exactly as it does for [`Self::readiness`].
    ///
    /// `declared` is the resource's own property document, for the types whose read is
    /// addressed by a PARENT the declaration names beside the resource's own identifier — a
    /// child of a cluster, say — exactly as [`Self::readiness`] is given it. `None` is a
    /// declaration the caller does not know, which is the same refusal that read gets there.
    pub(crate) async fn ready_attributes(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        resource_type: &str,
        physical_resource_id: &str,
        declared: Option<&Value>,
    ) -> Result<BTreeMap<String, String>, Refusal> {
        match self {
            // A capability's `Status` is not the one its create answered once Amazon EKS has
            // brought it up, and the `Version` of the software that service installed is its
            // own to report, so the type's attributes are read off the capability again when
            // it reports it `ACTIVE` — which is what a stack output reading one publishes.
            // Read by the cluster the declaration names and the capability's own name, exactly
            // as its readiness is.
            Self::EksCapability => {
                let identity = eks_capability_identity(
                    eks_capabilities::EKS_CAPABILITY,
                    declared,
                    physical_resource_id,
                )?;
                Box::pin(eks_capability_ready_attributes(ctx, region, &identity)).await
            }
            // `DomainStatus$Endpoint` is "the domain-specific endpoint used to submit index,
            // search, and data upload requests", and a domain still being provisioned has no
            // such endpoint — nor the dual-stack or VPC hosts beside it — so the create's
            // answer carries none of them and the type's endpoint attributes are read off the
            // domain once that service reports it settled.
            Self::OpenSearchServiceDomain => {
                domain_ready_attributes(ctx, region, resource_type, physical_resource_id).await
            }
            // "Nothing of the control plane itself exists yet" while Amazon EKS reports a
            // cluster `CREATING`: its API server endpoint, the certificate authority a
            // client verifies that endpoint with, the OIDC issuer of its identity provider
            // and the security group it makes for the control plane are all values that
            // service fills in as it provisions the control plane, so they are read off the
            // cluster once it reports it ready.
            Self::EksCluster => {
                Ok(read_eks_cluster(ctx, region, physical_resource_id)
                    .await?
                    .map(|cluster| eks_cluster_attributes(&cluster))
                    .unwrap_or_default())
            }
            // A knowledge base's `Status` and `UpdatedAt` are not the ones its create
            // answered with once that service has brought it up, so the type's attributes
            // are read off the knowledge base again when it reports it `ACTIVE`.
            Self::BedrockKnowledgeBase => {
                knowledge_base_ready_attributes(ctx, region, physical_resource_id).await
            }
            // A data source's `DataSourceStatus` and `UpdatedAt` are not the ones its create
            // answered with once that service has settled it, so the type's attributes are
            // read off the data source again when it reports it `AVAILABLE`.
            Self::BedrockDataSource => {
                data_source_ready_attributes(ctx, region, physical_resource_id).await
            }
            // A retrieval instruction's `Status`, `LastTransitionStatus` and `UpdatedAt` are not
            // the ones its create answered with once that service has finished the content
            // review, so the type's attributes are read off the instruction again when it
            // reports it `ACTIVE`.
            Self::BedrockRetrievalInstruction => {
                Box::pin(retrieval_instruction_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A flow's `Status` and `UpdatedAt` are not the ones its create answered with once
            // that service has prepared it, so the type's attributes are read off the flow
            // again when it reports it `Prepared`.
            Self::BedrockFlow => flow_ready_attributes(ctx, region, physical_resource_id).await,
            // A channel's `ChannelStatus` and a consumer's `ConsumerStatus` are not the ones
            // their creates answered once that service has brought the resource up, so each
            // type's attributes are read off the resource again when it reports it `ACTIVE` —
            // which is what a stack output reading one publishes.
            Self::KinesisChannel => {
                Box::pin(kinesis_channel_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::KinesisStreamConsumer => {
                Box::pin(kinesis_stream_consumer_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A project's `status` and the instants Amazon Bedrock Data Automation records for it
            // are not the ones its create answered once that service has built it, so the type's
            // attributes are read off the project again when it reports it `COMPLETED`.
            Self::BedrockDataAutomation(kind) => {
                bedrock_data_automation_ready_attributes(ctx, region, kind, physical_resource_id)
                    .await
            }
            // The values Amazon DataZone publishes for a domain it now reports up: the ARN it
            // built around the identifier it minted and that identifier itself, read off its
            // own report of the domain. Boxed, as the arms that reach a service through another
            // of this emulator's own are.
            Self::DataZoneResource(datazone_resources::Resource::Domain) => {
                Box::pin(datazone_domain_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A pipe's `CurrentState`, its `StateReason` and the instant it was last
            // modified are not the ones its create answered with once that service has
            // brought it up, so the type's attributes are read off the pipe again when it
            // reports it resting.
            Self::PipesPipe => {
                event_pipes::ready_attributes(ctx, region, physical_resource_id).await
            }
            // A global endpoint's `EndpointId`, its `EndpointUrl` and its `State` are not
            // values its create could answer — EventBridge publishes the endpoint's address
            // only once it is serving — so the type's attributes are read off the endpoint
            // again when that service reports it `ACTIVE`.
            Self::EventsEndpoint => {
                event_endpoints::ready_attributes(ctx, region, physical_resource_id).await
            }
            // A user's and an ACL's `Status` is not the one its create or its update answered
            // with once Amazon MemoryDB has settled it, so the type's attributes are read off
            // the resource again when that service reports it `active`. Boxed for the reason
            // the other heavy arms of this match are.
            Self::MemoryDbAccess(access) => {
                Box::pin(memorydb_access_ready_attributes(
                    ctx,
                    region,
                    access,
                    resource_type,
                    physical_resource_id,
                ))
                .await
            }
            // An environment's web server host, the queue of its Celery Executor, its two VPC
            // endpoint services and the log group of each enabled Apache Airflow log type are
            // values Amazon MWAA fills in as it brings the environment up, so the type's
            // attributes are read off the environment again once it reports it `AVAILABLE`.
            Self::MwaaEnvironment => {
                mwaa_environment_ready_attributes(ctx, region, physical_resource_id).await
            }
            // A data store's `DatastoreStatus` is `CREATING` when its create answers, and the
            // FHIR endpoint HealthLake serves it at is that service's to decide, so the
            // type's attributes are read off the store again once it reports it `ACTIVE`.
            Self::HealthLakeFhirDatastore => {
                fhir_datastore_ready_attributes(ctx, region, physical_resource_id).await
            }
            // A monitor's processing state is `COLLECTING_DATA` while that service builds it and
            // its `ModifiedAt` moves with every change it makes to it, so the type's attributes are
            // read off the monitor again once it reports it settled.
            Self::InternetMonitorMonitor => {
                Box::pin(internetmonitor_monitor_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A licence endpoint's `Status` is the one its create answered
            // (`CREATE_IN_PROGRESS`) and the DNS name it is announced at is that service's to
            // decide, so the type's attributes are read off the endpoint again once it reports
            // it `READY`.
            Self::DeadlineResource(deadline_resources::Resource::LicenseEndpoint) => {
                Box::pin(license_endpoint_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A HealthImaging data store's status is `CREATING` when its create answers, and
            // that create answers neither the store's ARN nor either instant of that service's
            // clock, so the type's attributes are read off the store again once it reports it
            // `ACTIVE`.
            Self::HealthImagingDatastore => {
                health_imaging_datastore_ready_attributes(ctx, region, physical_resource_id)
                    .await
            }
            // A directory's `Alias` is the directory id itself until an alias is assigned, and
            // its DNS servers hold no address until its controllers are up, so the type's
            // attributes are read off the directory again once that service reports it
            // `Active`.
            Self::DirectoryServiceDirectory(kind) => {
                ds_directory_ready_attributes(ctx, region, kind, physical_resource_id).await
            }
            // A cluster's `State` is the one its create answered (`CREATE_IN_PROGRESS`) until
            // CloudHSM has placed it, so the type's attributes are read off the cluster again
            // once that service reports it created.
            Self::CloudHsmCluster => {
                cloudhsm_cluster_ready_attributes(ctx, region, physical_resource_id).await
            }
            // A graph has no endpoint while it is `CREATING`: the address a client reaches it
            // at is one Neptune Analytics publishes once the graph is serving, so the type's
            // attributes are read off the graph again once it reports it `AVAILABLE`. (A
            // snapshot publishes no attribute at all, so it needs no arm.)
            Self::NeptuneGraphGraph => {
                neptune_graph_ready_attributes(ctx, region, physical_resource_id).await
            }
            // A workgroup still `CREATING` has no endpoint a client can reach — that address is
            // what Amazon Redshift Serverless publishes once the workgroup is serving — and a
            // snapshot still `CREATING` carries none of the sizes that service measures, so
            // each type's attributes are read off the resource again once it reports it
            // `AVAILABLE`.
            Self::RedshiftServerlessWorkgroup => {
                workgroup_ready_attributes(ctx, region, physical_resource_id).await
            }
            Self::RedshiftServerlessSnapshot => {
                redshift_serverless_snapshot_ready_attributes(ctx, region, physical_resource_id)
                    .await
            }
            // A manual snapshot of a provisioned cluster is in exactly that position: the create
            // answers a snapshot still `creating`, whose status, elapsed time and transferred
            // size are each true for an instant only, so what that service decided about the
            // snapshot is read off it again once it reports it `available`
            // ([`redshift_cluster_snapshots::cluster_snapshot_ready_attributes`]).
            Self::RedshiftSnapshot => {
                Box::pin(redshift_cluster_snapshots::cluster_snapshot_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A cache cluster has no endpoint while it is `creating`: the address a client
            // connects to is one Amazon ElastiCache fills in as it provisions the cluster,
            // so the type's endpoint attributes are read off the cluster once it reports it
            // `available`.
            Self::ElastiCacheCacheCluster => {
                Box::pin(cache_cluster_ready_attributes(ctx, region, physical_resource_id)).await
            }
            // A serverless cache has neither of its endpoints while it is `creating`, and
            // neither the full engine version ElastiCache settles on for the declared major
            // version nor the time it created the cache is known before that service has: the
            // type's attributes are read off the cache once it reports it `available`.
            Self::ElastiCacheServerlessCache => {
                Box::pin(serverless_cache_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A replication group publishes none of its endpoints while it is `creating`: the
            // addresses a client writes to and reads from are ones Amazon ElastiCache fills in
            // as it provisions the group's shards, so the type's endpoint attributes are read
            // off the group once it reports it `available`.
            Self::ElastiCacheReplicationGroup => {
                Box::pin(replication_group_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A Redshift cluster has no connection endpoint while it is `creating`: the
            // address and the port a client connects to are what Amazon Redshift publishes
            // once the cluster is serving, so the type's endpoint attributes are read off the
            // cluster when it reports it `available`.
            Self::RedshiftCluster => {
                Box::pin(redshift_cluster_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A DB cluster and a DB instance are both `creating` when their create answers,
            // and a resource that is still coming up publishes no endpoint: the address and
            // the port a client connects to are what Amazon RDS publishes once it serves, so
            // the endpoint attributes either type publishes are read off the resource when
            // that service reports it `available`.
            Self::RdsDbCluster => {
                Box::pin(rds_published_endpoints::db_cluster_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::RdsDbInstance => {
                Box::pin(rds_published_endpoints::db_instance_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // The Amazon Neptune cluster publishes its endpoints the same way, under the FLAT
            // names its own type's return values carry
            // ([`super::neptune_relational::NEPTUNE_DB_CLUSTER_ATTRIBUTES`]): a client that
            // reads one out of a stack output connects to the address the service that owns
            // the cluster answers its graph wire at, which only that service can report.
            Self::NeptuneDbCluster => {
                Box::pin(
                    rds_published_endpoints::flat_db_cluster_endpoint_attributes(
                        ctx,
                        region,
                        physical_resource_id,
                    ),
                )
                .await
            }
            // A member instance publishes its own endpoint the same way, under the FLAT names
            // its type's return values carry
            // ([`super::neptune_relational::NEPTUNE_DB_INSTANCE_ATTRIBUTES`]).
            Self::NeptuneDbInstance => {
                Box::pin(neptune_relational::db_instance_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // The Amazon DocumentDB cluster and instance publish their endpoints the same
            // way, under the FLAT names their own types' return values carry
            // ([`super::docdb_resources`]): a client that reads one out of a stack output
            // connects to the address the service that owns the resource answers its
            // document wire at, which only that service can report.
            Self::DocdbDbCluster => {
                Box::pin(docdb_resources::db_cluster_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::DocdbDbInstance => {
                Box::pin(docdb_resources::db_instance_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A canary's `Status.State` is `CREATING` when its create answers, so the state
            // the type publishes is read off the canary again once Synthetics reports it up —
            // which is what a stack output reading it publishes.
            Self::SyntheticsCanary => {
                canary_ready_attributes(ctx, region, physical_resource_id).await
            }
            // An air-gapped backup vault publishes three values its create could not carry: the
            // key AWS Backup encrypts it with, the kind of vault it is, and the state it ends up
            // in — the create having answered the transient one. All three are read off the
            // vault once that service reports it available
            // ([`backup_resources::backup_resource_ready_attributes`]); every other resource of
            // that family publishes only what its create answered.
            Self::BackupResource(resource_kind) => {
                Box::pin(backup_resource_ready_attributes(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // A legal hold publishes the three read-only values AWS Backup decides for it: its
            // identity, the ARN built around it and the state it is in — the create having
            // answered the transient state — so all three are read off the hold once that
            // service reports it in force
            // ([`backup_legal_holds::backup_legal_hold_ready_attributes`]).
            Self::BackupLegalHold => {
                Box::pin(backup_legal_hold_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // Each of the rest of the Amazon Bedrock AgentCore estate whose create answers a
            // transient status publishes a value that create could not carry: the status the
            // control plane ends up reporting the resource in, and — for a runtime endpoint —
            // the `id` only `GetAgentRuntimeEndpoint` reports. Both are read off the resource
            // once that service reports it up ([`agentcore_estate_ready_attributes`]).
            Self::BedrockAgentCoreEstate(resource_kind) => {
                Box::pin(agentcore_estate_ready_attributes(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // A service-network/VPC association publishes the instant Amazon VPC Lattice
            // recorded it at and the status it reports it in, and the create's answer carries
            // neither as the resource publishes them — it answers no instant at all, and the
            // status it answers is the one the association was still coming up in — so both
            // are read off that service's own report of the association once it reports it
            // `ACTIVE`. The other three of the family publish their identity and nothing
            // else, which their creates already answered.
            Self::VpcLatticeResource(kind) => {
                vpc_lattice_resources::vpc_lattice_resource_ready_attributes(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                )
                .await
            }
            // An environment publishes no `EndpointURL` while its initial deployment is
            // running — the address of what answers its traffic is one Elastic Beanstalk
            // provisions with the environment — so the one attribute the type publishes is
            // read off the environment again once that service reports it `Ready`
            // ([`eb_environment_ready_attributes`]).
            Self::ElasticBeanstalkEnvironment => {
                Box::pin(eb_environment_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A workspace publishes the Prometheus endpoint that service serves it at, which no
            // create answers — the endpoint is that service's own address for the workspace — so
            // the type's attributes are read off the workspace once it reports it `ACTIVE`
            // ([`aps_resources::aps_workspace_ready_attributes`]).
            Self::ApsWorkspace => {
                Box::pin(aps_workspace_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // Each Agent Registry resource publishes the STATUS its own asynchronous creation
            // settles at and the instant of the last change — a registry the create answered for
            // is `CREATING` and a record `CREATING` — so each type's attributes are read off that
            // service's own report of the resource once it reports it settled
            // ([`agent_registry_resources`]).
            Self::AgentRegistryRegistry => {
                Box::pin(agent_registry_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::AgentRegistryRegistryRecord => {
                Box::pin(agent_registry_record_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A DevOps Agent private connection's `Status` is not the one its create answered
            // once that service has brought it up, and an association's status is set by the
            // validation that follows its create, so each type's attributes are read off that
            // service's own report of the resource once it reports it settled. An agent space's
            // are read off its own report too, the two instants of that service's clock being
            // values the resource carries rather than ones computed here.
            Self::DevOpsAgentAgentSpace => {
                Box::pin(devops_agent_space_attributes(ctx, region, physical_resource_id)).await
            }
            Self::DevOpsAgentAssociation => {
                Box::pin(devops_agent_association_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::DevOpsAgentPrivateConnection => {
                Box::pin(devops_agent_private_connection_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A workflow's and a version's `Status` is not the one its create answered once AWS
            // HealthOmics has brought it up, and the instant beside it is that service's own, so
            // the type's attributes are read off the resource again when it reports it `ACTIVE`
            // — which is what a stack output reading one publishes. Boxed for the reason the
            // readiness arm is.
            Self::OmicsResource(resource_kind) => {
                Box::pin(omics_ready_attributes(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Every return value of an `AWS::AmazonMQ::Broker` except its ARN is Amazon MQ's own
            // report of a broker that is UP — the wire endpoints of each instance, the addresses
            // of their network interfaces and the configuration in force — so they are read off
            // that service once it reports the broker running
            // ([`super::mq_brokers::mq_broker_ready_attributes`]).
            Self::MqBroker => {
                Box::pin(mq_broker_ready_attributes(ctx, region, physical_resource_id)).await
            }
            // An endpoint's `State` is not the one its create answered once Amazon EC2 has
            // brought it up, and the DNS names and network placement beside it are that
            // service's own, so the type's attributes are read off the endpoint again when it
            // reports it `create-complete`.
            Self::Ec2InstanceConnectEndpoint => {
                Box::pin(instance_connect_endpoint_ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // The `VocabularyState` a custom vocabulary publishes is Amazon Transcribe's own
            // report of a build that has finished, which the create — answering the vocabulary
            // PENDING — could not carry, so it is read off that service once it reports the
            // build READY ([`super::transcribe_resources::transcribe_ready_attributes`]). Its
            // ARN is built from the declared name rather than reported, so it is not read
            // again. Boxed, as the arms that reach a service through another of this
            // emulator's own are.
            Self::TranscribeResource(kind) => {
                Box::pin(transcribe_ready_attributes(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // The `Status` a parallel data resource publishes is Amazon Translate's own report
            // of an import that has finished, which the create — answering the resource
            // CREATING — could not carry, so it and the languages beside it are read off that
            // service once it reports the import ACTIVE
            // ([`super::translate_resources::translate_ready_attributes`]). Boxed, as the arms
            // that reach a service through another of this emulator's own are.
            Self::TranslateResource(kind) => {
                Box::pin(translate_ready_attributes(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // The `IndexState` an index publishes is the one its create answered (`CREATING`) or
            // a promotion answered (`UPDATING`) until that service has finished the work behind
            // it, so the attribute is read off its own report of the index once it reports the
            // index settled ([`super::resource_explorer::resource_explorer_ready_attributes`]).
            // Boxed, as the arms that reach a service through another of this emulator's own
            // are.
            Self::ResourceExplorer(kind) => {
                Box::pin(resource_explorer_ready_attributes(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            _ => Ok(BTreeMap::new()),
        }
    }

    /// Whether the service that owns the resource this provisioner DELETED has finished
    /// removing it — read from that service, never decided here.
    ///
    /// The mirror of [`Self::readiness`], and stated per type for the same reason: most
    /// deletes take the resource away, so most types answer [`Removal::Gone`] without asking
    /// anything, while a type whose delete its own service documents as asynchronous leaves
    /// the resource in a state it is still being removed from. For such a type this is what
    /// CloudFormation holds the stack operation open on ([`super::stabilising`]) — asked once
    /// where the delete answered, and again by
    /// [`super::provisioning::advance_stabilisations`] until that service no longer holds the
    /// resource — so no operation is reported complete while a resource it deleted is still
    /// there.
    ///
    /// `Err` is the owning service's own refusal of the READ, which says nothing about the
    /// resource: the caller decides what an unanswered read means.
    ///
    /// `declared` is the properties the resource was declared with, read for the same reason
    /// [`Self::readiness`] reads them: a CHILD resource is read back by its parent and its own
    /// name, and the parent is a property of the declaration rather than part of the physical
    /// id (an Amazon EKS add-on's and node group's cluster). An arm that needs none of them
    /// ignores it, and `None` is a declaration the caller does not hold, which such an arm
    /// reports as the refused read it is.
    pub(crate) async fn removal(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        physical_resource_id: &str,
        declared: Option<&Value>,
    ) -> Result<Removal, Refusal> {
        match self {
            // "DeleteDeliveryStream is an asynchronous API. When an API request to
            // DeleteDeliveryStream succeeds, the Firehose stream is marked for deletion, and
            // it goes into the DELETING state … Removal of a Firehose stream that is in the
            // DELETING state is a low priority operation for the service", so the stream is
            // still there when the delete answers and the deletion is finished once Amazon
            // Data Firehose no longer holds it.
            Self::FirehoseDeliveryStream => {
                delivery_stream_removal(ctx, region, physical_resource_id).await
            }
            // "DeleteStream is an asynchronous operation … After a DeleteStream request, the
            // specified stream is in the DELETING state until Kinesis Data Streams completes
            // the deletion", so the stream is still there when the delete answers and the
            // deletion is finished once that service no longer holds it.
            Self::KinesisStream => {
                kinesis_stream_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteApplication` "halts application execution and deletes the application" and
            // `DeleteSnapshot` leaves the snapshot `DELETING`, so either resource can still be
            // there when its delete answers and the deletion is finished once that service no
            // longer holds it.
            Self::KinesisAnalyticsV2Resource(kind) => {
                Box::pin(kinesisanalyticsv2_removal(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // `DeleteKnowledgeBase` answers 202 with the knowledge base `DELETING` — "the
            // knowledge base is being deleted" — so it is still there when the delete
            // answers and the deletion is finished once that service no longer holds it.
            Self::BedrockKnowledgeBase => {
                knowledge_base_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteDataSource` answers 202 with the data source `DELETING` — "the data
            // source is being deleted" — so it is still there when the delete answers and the
            // deletion is finished once that service no longer holds it.
            Self::BedrockDataSource => {
                data_source_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteDataAutomationLibrary` ACCEPTS the delete and answers the library
            // `DELETING` — that service still holds it, and a library it holds still occupies
            // the `libraryName` the declaration asked for — so the deletion is finished once it
            // no longer answers for the library. A blueprint and a project are gone as their
            // deletes answer, which is what that arm says of them.
            Self::BedrockDataAutomation(kind) => {
                bedrock_data_automation_removal(ctx, region, kind, physical_resource_id).await
            }
            // `DeleteDomain` ACCEPTS the delete and answers the `DomainStatus` the governance
            // domain now carries, so the domain is still there when the delete answers and the
            // deletion is finished once Amazon DataZone reports it `DELETED` or no longer
            // serves it at all. The three resources a domain HOLDS are gone as their own
            // deletes answer, which is what the arm below this one says of them. Boxed, as the
            // arms that reach a service through another of this emulator's own are.
            Self::DataZoneResource(datazone_resources::Resource::Domain) => {
                Box::pin(datazone_domain_removal(ctx, region, physical_resource_id)).await
            }
            // `DeleteEnvironment` leaves the environment `DELETING` — "the request to delete
            // the environment is in progress" — so it is still there when the delete answers
            // and the deletion is finished once Amazon MWAA no longer holds it.
            Self::MwaaEnvironment => {
                mwaa_environment_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteStream` "marks the stream for deletion" and leaves it `DELETING`, so the
            // stream is still there when the delete answers and the deletion is finished once
            // Amazon Kinesis Video Streams no longer holds it; a signaling channel is gone as
            // its own delete answers, which the same arm reports.
            Self::KinesisVideoResource(kind) => {
                Box::pin(kinesis_video_removal(ctx, region, kind, physical_resource_id)).await
            }
            // `DeleteFHIRDatastore` leaves the data store `DELETING` and HealthLake goes on
            // reporting it in that status while it takes the store away, so it is still there
            // when the delete answers and the deletion is finished once that service reports
            // it `DELETED` ([`healthlake_resources::fhir_datastore_removal`]). (A PROFILE
            // needs no arm: the call that deletes one takes it away as it answers.)
            Self::HealthLakeFhirDatastore => {
                fhir_datastore_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteDatastore` leaves a HealthImaging data store `DELETING` and that service
            // goes on reporting it — `DELETING`, then `DELETED` — while it takes the store
            // away, so the deletion is finished once its own read of the store answers nothing
            // at all ([`health_imaging_datastores::health_imaging_datastore_removal`]).
            Self::HealthImagingDatastore => {
                health_imaging_datastore_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteVirtualCluster` leaves a virtual cluster `TERMINATING` — the state in which
            // "the virtual cluster is being deleted" — and Amazon EMR on EKS goes on answering
            // for the id until it reports it `TERMINATED`, the terminal state of a deleted one,
            // so the deletion is finished once that service reports it there
            // ([`emr_containers_virtual_clusters::emr_containers_virtual_cluster_removal`]).
            Self::EmrContainersVirtualCluster => {
                emr_containers_virtual_cluster_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteDirectory` leaves the directory `Deleting` — the modelled stage it is
            // reported in while its servers are decommissioned — so it is still there when the
            // delete answers and the deletion is finished once Directory Service no longer
            // holds it.
            Self::DirectoryServiceDirectory(_) => {
                ds_directory_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteCluster` leaves the cluster `DELETE_IN_PROGRESS` — the modelled state it is
            // reported in while CloudHSM takes its hardware away — so it is still being removed
            // when the delete answers, and the deletion is finished once that service reports it
            // `DELETED` ([`cloudhsm_clusters::cloudhsm_cluster_removal`]). Which is what keeps a
            // stack from deleting the subnets the cluster is still placed in.
            Self::CloudHsmCluster => {
                cloudhsm_cluster_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteAssetModel` answers the model `DELETING`, so the deletion is finished once
            // IoT SiteWise no longer reports the model at all — which is what keeps a stack
            // from deleting a model this one's hierarchies still point at while this one is
            // still being taken away
            // ([`iotsitewise_asset_models::asset_model_removal`]).
            Self::IotSiteWiseAssetModel => {
                asset_model_removal(ctx, region, physical_resource_id).await
            }
            // "The `DeleteCacheCluster` operation deletes a previously provisioned cluster"
            // and leaves it `deleting` while it does, so the cluster is still there when the
            // delete answers and the deletion is finished once Amazon ElastiCache no longer
            // holds it — which is what keeps a stack from deleting the subnet group the
            // cluster still sits in.
            Self::ElastiCacheCacheCluster => {
                Box::pin(cache_cluster_removal(ctx, region, physical_resource_id)).await
            }
            // `DeleteServerlessCache` leaves the cache `deleting` while Amazon ElastiCache
            // takes it away, so it is still there when the delete answers and the deletion is
            // finished once that service no longer holds it — which is what keeps a stack from
            // deleting the subnets and the security groups the cache still sits in.
            Self::ElastiCacheServerlessCache => {
                Box::pin(serverless_cache_removal(ctx, region, physical_resource_id)).await
            }
            // `DeleteReplicationGroup` leaves the group `deleting` while Amazon ElastiCache
            // takes it and its member clusters away, so it is still there when the delete
            // answers and the deletion is finished once that service no longer holds it —
            // which is what keeps a stack from deleting the subnet group those clusters still
            // sit in.
            Self::ElastiCacheReplicationGroup => {
                Box::pin(replication_group_removal(ctx, region, physical_resource_id)).await
            }
            // `DeleteDBCluster` leaves the cluster `deleting` until the deletion completes,
            // so it is still there when the delete answers and the deletion is finished once
            // Amazon RDS no longer holds it — which is what keeps a stack from deleting the
            // DB subnet group the cluster still sits in.
            Self::RdsDbCluster => {
                Box::pin(db_cluster_removal(ctx, region, physical_resource_id)).await
            }
            // The Amazon Neptune cluster's delete is that same call, so it is in exactly that
            // position too: the deletion is finished once the owning service no longer holds
            // the cluster, which is what keeps a stack from deleting the DB subnet group the
            // cluster still sits in.
            Self::NeptuneDbCluster => {
                Box::pin(db_cluster_removal(ctx, region, physical_resource_id)).await
            }
            // The Amazon DocumentDB cluster's delete is that same call, so it is in exactly
            // that position: the deletion is finished once the owning service no longer holds
            // the cluster, which is what keeps a stack from deleting the subnet group the
            // cluster still sits in.
            Self::DocdbDbCluster => {
                Box::pin(db_cluster_removal(ctx, region, physical_resource_id)).await
            }
            // "Before you can delete a notebook instance, you must call the
            // StopNotebookInstance API", so the delete stopped the instance and the
            // deletion is finished once SageMaker no longer holds it
            // ([`sagemaker_resources::notebook_instance_removal`]).
            Self::SageMakerNotebookInstance => {
                notebook_instance_removal(ctx, region, physical_resource_id).await
            }
            // "SageMaker frees up all of the resources that were deployed when the endpoint
            // was created" (`DeleteEndpoint`) after that call has answered, so the deletion is
            // finished once SageMaker no longer holds the endpoint
            // ([`sagemaker_resources::sagemaker_endpoint_removal`]) — which is what keeps a
            // stack from deleting the endpoint configuration it is still deployed from.
            Self::SageMakerEndpoint => {
                sagemaker_endpoint_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteApplication` "deletes the specified application along with all
            // associated versions and configurations" and answers before it has — the
            // application is still described while the deletion runs — so it is still there
            // when the delete answers and the deletion is finished once Elastic Beanstalk no
            // longer holds it. (Its ENVIRONMENT needs no arm here: that delete waits for the
            // termination itself, because the application this stack deletes next cannot go
            // while the environment still runs; and an application VERSION is removed by the
            // call that deletes it.)
            Self::ElasticBeanstalkApplication => {
                eb_application_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteService` only STARTS the removal: the service drains, and the tasks it
            // was holding keep the subnet, the security groups and the address they were
            // placed with until Amazon ECS has detached their interfaces — so the stack's
            // deletion is held open until that service holds neither the service nor a task
            // of it that is still stopping ([`ecs_services::ecs_service_removal`]). Which is
            // what keeps a stack from deleting the network it deployed the service into
            // while the service's tasks are still in it.
            Self::EcsService => {
                Box::pin(ecs_service_removal(ctx, region, physical_resource_id)).await
            }
            // `DeleteCapacityProvider` answers a provider whose capacity Amazon ECS has to
            // take down again `DEPROVISIONING`, so the stack's deletion is held open until
            // that service reports it deleted
            // ([`ecs_capacity_providers::ecs_capacity_provider_removal`]).
            Self::EcsCapacityProvider => {
                ecs_capacity_provider_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteGraph` answers the graph `DELETING` and `DeleteGraphSnapshot` answers the
            // snapshot `DELETING`, so each is still there when its delete answers and the
            // deletion is finished once Neptune Analytics no longer holds it.
            Self::NeptuneGraphGraph => {
                neptune_graph_removal(ctx, region, physical_resource_id).await
            }
            Self::NeptuneGraphGraphSnapshot => {
                graph_snapshot_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteWorkgroup` answers the workgroup it removed, and the endpoint network
            // interfaces it had placed in the stack's own subnets go back with it — so the
            // deletion is finished once Amazon Redshift Serverless no longer holds the
            // workgroup, which is what keeps a stack from deleting those subnets while the
            // workgroup is still in them. A SNAPSHOT is read back the same way.
            Self::RedshiftServerlessWorkgroup => {
                workgroup_removal(ctx, region, physical_resource_id).await
            }
            Self::RedshiftServerlessSnapshot => {
                redshift_serverless_snapshot_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteAutoScalingGroup` with `ForceDelete` terminates the instances the group
            // was holding as it answers, and a termination is not instant: each of those
            // instances holds the subnet it was placed in and the security groups it ran with
            // until Amazon EC2 reports it `terminated`, so the resource is still being removed
            // while any of them is left — which is what keeps a stack from deleting the network
            // it launched them into while they are still in it
            // ([`compute_fleet::auto_scaling_group_removal`]).
            Self::AutoScalingGroup => {
                auto_scaling_group_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteConfiguration` answers the configuration `DELETING` — Amazon MSK takes a
            // deleted configuration away asynchronously, so its own reads still resolve the
            // ARN while they do — and the deletion is finished once that service no longer
            // holds it.
            Self::MskConfiguration => {
                msk_configuration_removal(ctx, region, physical_resource_id).await
            }
            // Every Amazon Bedrock AgentCore delete answers `202 Accepted` with the resource
            // in a `DELETING` status — that control plane takes a deleted resource away
            // asynchronously, so its own reads still resolve the identifier while it does —
            // and the deletion is finished once it no longer holds the resource. Which is
            // what keeps a stack from deleting the gateway a target it just deleted is still
            // served by.
            Self::BedrockAgentCoreRuntime => {
                agentcore_runtime_removal(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreMemory => {
                agentcore_memory_removal(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreGateway => {
                agentcore_gateway_removal(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreGatewayTarget => {
                agentcore_gateway_target_removal(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreSandbox(sandbox) => {
                agentcore_sandbox_removal(ctx, region, sandbox, physical_resource_id).await
            }
            // And the rest of that estate the same way: the resource is still reported while
            // that control plane takes it away, and the deletion is finished once it no
            // longer holds it — which is what keeps a stack from deleting the gateway a rate
            // limit it just deleted still belongs to.
            Self::BedrockAgentCoreEstate(resource_kind) => {
                agentcore_estate_removal(ctx, region, resource_kind, physical_resource_id)
                    .await
            }
            // Either AWS Direct Connect delete leaves the resource `deleting` — "the initial
            // state after calling DeleteDirectConnectGateway" — so the resource is still
            // reported when the delete answers, and the deletion is finished once that
            // service reports the terminal `deleted` ([`directconnect_resources`]).
            Self::DirectConnectGateway => {
                direct_connect_gateway_removal(ctx, region, physical_resource_id).await
            }
            Self::DirectConnectResiliencyGroup => {
                resiliency_group_removal(ctx, region, physical_resource_id).await
            }
            // Both Rekognition deletes are asynchronous: "the project is deleted when the
            // project no longer appears in the DescribeProjects response" and a deleted
            // dataset answers `ResourceNotFoundException` only once it is gone, so each
            // resource's deletion is finished on that service's own report
            // ([`rekognition_resources`]). A project is addressed by the NAME it was created
            // under, which is its physical id, and a dataset by the ARN that service minted.
            Self::RekognitionProject => {
                rekognition_project_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteConfigurationManager` leaves the manager reported while Quick Setup tears
            // the configurations it deployed down — its deployment summary moves to `DELETING`
            // — so it is still there when the delete answers and the deletion is finished once
            // that service no longer holds it
            // ([`ssm_quicksetup_configuration_managers`]).
            Self::SsmQuickSetupConfigurationManager => {
                configuration_manager_removal(ctx, region, physical_resource_id).await
            }
            Self::RekognitionDataset => {
                rekognition_dataset_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteCluster` answers with the cluster `DELETING` and Amazon EKS goes on
            // serving reads of it in that status until the control plane is torn down, so the
            // cluster is still there when the delete answers and the deletion is finished
            // once that service no longer holds it
            // ([`compute_and_developer_tools::eks_cluster_removal`]).
            Self::EksCluster => eks_cluster_removal(ctx, region, physical_resource_id).await,
            // The CHILDREN of a cluster whose delete that service carries out asynchronously
            // too: each answers with the resource in its own `DELETING` status and goes on
            // reporting it until the removal is through, so none is gone when the delete
            // answers and each is held open on Amazon EKS's own read of it
            // ([`eks_cluster_workloads::eks_nodegroup_removal`] and its siblings). That is
            // what keeps a teardown from deleting the CLUSTER one of them is still attached
            // to — a delete that service refuses while it holds a node group — and the node
            // role and subnets a group's instances are still running in. Each is read by the
            // cluster the declaration names and the resource's own name, exactly as its
            // readiness is.
            Self::EksNodegroup => {
                let identity = eks_child_identity(EKS_NODEGROUP, declared, physical_resource_id)?;
                eks_nodegroup_removal(ctx, region, &identity).await
            }
            Self::EksAddon => {
                let identity = eks_child_identity(EKS_ADDON, declared, physical_resource_id)?;
                eks_addon_removal(ctx, region, &identity).await
            }
            Self::EksIdentityProviderConfig => {
                let identity = eks_child_identity(
                    eks_identity_provider_config::EKS_IDENTITY_PROVIDER_CONFIG,
                    declared,
                    physical_resource_id,
                )?;
                eks_identity_provider_config_removal(ctx, region, &identity).await
            }
            // The capability and the certificate authority are two more children of a cluster
            // whose removal that service carries out asynchronously: the capability is
            // reported `DELETING` while the infrastructure that ran it is torn down, and the
            // authority goes on being reported while its trust is withdrawn from the cluster's
            // managed components, so neither is gone when the delete answers and each is held
            // open on Amazon EKS's own read of it ([`eks_capabilities`]).
            Self::EksCapability => {
                let identity = eks_capability_identity(
                    eks_capabilities::EKS_CAPABILITY,
                    declared,
                    physical_resource_id,
                )?;
                eks_capability_removal(ctx, region, &identity).await
            }
            Self::EksCertificateAuthority => {
                let identity = eks_child_identity(
                    eks_capabilities::EKS_CERTIFICATE_AUTHORITY,
                    declared,
                    physical_resource_id,
                )?;
                eks_certificate_authority_removal(ctx, region, &identity).await
            }
            // The association's delete is the same `PutClusterCapacityProviders` its create is,
            // with nothing associated, so it leaves the cluster's attachments
            // `UPDATE_IN_PROGRESS` — "the available capacity providers for the cluster are
            // updating" — exactly as the create does, and Amazon ECS takes no further mutation
            // of that cluster while it is in that state. So the resource is still being removed
            // until that service reports the update finished
            // ([`ecs_cluster_capacity_providers::cluster_capacity_providers_removal`]), which is
            // what keeps the teardown from deleting the CLUSTER the association configures while
            // the disassociation is still being applied.
            Self::EcsClusterCapacityProviderAssociations => {
                cluster_capacity_providers_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteMultiRegionEndpoint` answers the endpoint `DELETING` and that service
            // goes on reporting it while the endpoint is torn down, so it is still there when
            // the delete answers and the deletion is finished once that service no longer
            // holds it ([`ses_v2_resources::multi_region_endpoint_removal`]). Boxed, as the
            // arms that reach a service through another of this emulator's own are.
            Self::SesV2Resource(ses_v2_resources::Resource::MultiRegionEndpoint) => {
                Box::pin(multi_region_endpoint_removal(ctx, region, physical_resource_id))
                    .await
            }
            // `DeletePermission` answers with the managed permission still reported, in the
            // status it is being deleted in — that call's own `permissionStatus` is what it
            // answers — so the permission is still there when the delete answers and the
            // deletion is finished once RAM reports it out of that status
            // ([`ram_resource_sharing::ram_permission_removal`]). The share beside it is not
            // one of these: `DeleteResourceShare` leaves the share reported as deleted
            // straight away.
            Self::RamPermission => {
                ram_permission_removal(ctx, region, physical_resource_id).await
            }
            // `DeleteClientVpnEndpoint` leaves the endpoint `deleting` — a state of its own in
            // `ClientVpnEndpointStatusCode` — and Amazon EC2 goes on reporting the endpoint in
            // it until the take-down is through, so the endpoint is still there when the delete
            // answers and the deletion is finished once that service reports it `deleted` or no
            // longer holds it ([`client_vpn::client_vpn_endpoint_removal`]). Which is what keeps
            // a teardown from deleting the VPC the endpoint is still placed in. (An AUTHORIZATION
            // RULE needs no arm: `RevokeClientVpnIngress` takes the grant off as it answers.)
            Self::Ec2ClientVpnEndpoint => {
                Box::pin(client_vpn_endpoint_removal(ctx, region, physical_resource_id)).await
            }
            // `DeleteInstanceConnectEndpoint` leaves the endpoint `delete-in-progress` — a state
            // of its own in `Ec2InstanceConnectEndpointState` — and Amazon EC2 goes on reporting
            // the endpoint in it until the take-down is through, so the deletion is finished
            // once that service reports it `delete-complete` or no longer holds it
            // ([`ec2_instance_connect_endpoints::instance_connect_endpoint_removal`]). Which is
            // what keeps a teardown from deleting the subnet the endpoint still sits in.
            Self::Ec2InstanceConnectEndpoint => {
                Box::pin(instance_connect_endpoint_removal(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // `DeleteScheduleGroup` leaves the group `DELETING` — "when you delete a group, it
            // remains in a DELETING state until all of its associated schedules are deleted …
            // This operation is eventually consistent" — so the group is still there when the
            // delete answers and the deletion is finished once EventBridge Scheduler no longer
            // holds it ([`network_and_delivery::schedule_group_removal`]). Which is what keeps a
            // stack from reporting a group deleted while a client reading it still gets one. (A
            // SCHEDULE needs no arm: `DeleteSchedule` takes it away as it answers, and its
            // `ScheduleState` models no deleting value at all.)
            Self::SchedulerScheduleGroup => {
                Box::pin(schedule_group_removal(ctx, region, physical_resource_id)).await
            }
            // Every delete of the Amazon Managed Service for Prometheus family leaves the resource
            // `DELETING` — "Workspace is being deleted. Deletions are allowed only when status is
            // ACTIVE", and the namespace, the detector and the policy each carry that same status
            // of their own — so the resource is still there when the delete answers and the
            // deletion is finished once that service no longer holds it. Which is what keeps a
            // teardown from deleting the WORKSPACE while a child of it is still being removed.
            Self::ApsWorkspace => {
                Box::pin(aps_workspace_removal(ctx, region, physical_resource_id)).await
            }
            Self::ApsAnomalyDetector => {
                Box::pin(aps_anomaly_detector_removal(ctx, region, physical_resource_id)).await
            }
            Self::ApsResourcePolicy => {
                Box::pin(aps_resource_policy_removal(ctx, region, physical_resource_id)).await
            }
            Self::ApsRuleGroupsNamespace => {
                Box::pin(aps_rule_groups_namespace_removal(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // `DeleteWorkspace` answers `202 Accepted` with the workspace `DELETING`
            // ("Workspace is being deleted") — the deletion is ACCEPTED, not finished — and
            // Amazon Managed Grafana goes on serving reads and updates of the id while it takes
            // the workspace away, so it is still there when the delete answers and the deletion
            // is finished once that service no longer holds it
            // ([`databases_and_networks::grafana_workspace_removal`]). Which is what keeps a
            // stack from reporting a workspace deleted while a client reading the id it
            // published still gets a live, mutable record.
            Self::GrafanaWorkspace => {
                Box::pin(grafana_workspace_removal(ctx, region, physical_resource_id)).await
            }
            // `DeleteRegistry` answers the registry `DELETING` and that service removes it after,
            // so the deletion is finished once it no longer holds the registry. (A record's
            // delete takes the record away when it answers, so that type answers `Gone` through
            // the fallback below.)
            Self::AgentRegistryRegistry => {
                Box::pin(agent_registry_removal(ctx, region, physical_resource_id)).await
            }
            // `DeleteLicenseEndpoint` answers the endpoint `DELETE_IN_PROGRESS` and AWS Deadline
            // Cloud takes it away after, so the deletion is finished once it no longer holds the
            // endpoint — which is what keeps a teardown from deleting the VPC and the subnets the
            // endpoint is still placed in. (A metered product's unbinding is in force when its
            // delete answers, so that type answers `Gone` through the fallback below.)
            Self::DeadlineResource(deadline_resources::Resource::LicenseEndpoint) => {
                Box::pin(license_endpoint_removal(ctx, region, physical_resource_id)).await
            }
            // `DeletePrivateConnection` answers the connection `DELETE_IN_PROGRESS` and that
            // service removes it after, so the deletion is finished once it no longer holds the
            // connection. (An agent space's and an association's deletes take the resource away
            // when they answer, so both answer `Gone` through the fallback below.)
            Self::DevOpsAgentPrivateConnection => {
                Box::pin(devops_agent_private_connection_removal(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // `DeleteDocumentClassifier` "is an asynchronous action that puts the classifier into
            // a DELETING state, and it is then removed by a background job", so the classifier is
            // still there when the delete answers and the deletion is finished once Amazon
            // Comprehend no longer holds it ([`super::comprehend_document_classifier`]).
            Self::ComprehendDocumentClassifier => {
                Box::pin(comprehend_document_classifier_removal(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            _ => Ok(Removal::Gone),
        }
    }
}

/// What a provider of this catalogue reports for a resource that DID NOT STABILIZE: the
/// resource type it was asked for, the identifier it was asked about, and — where the owning
/// service said WHY the resource is in the state it settled in — that sentence after it.
///
/// A provider holds a resource open until the service that owns it reports the resource in a
/// state it serves from ([`Provisioner::readiness`]), and gives up on one that service settled
/// ELSEWHERE with this report. Written ONCE, here, beside the wait it ends: the arms that give
/// up this way — the `AWS::Pipes::Pipe`'s ([`super::event_pipes`]), the
/// `AWS::Events::Endpoint`'s ([`super::event_endpoints`]) and the `AWS::DynamoDB::Table`'s,
/// for a setting of the table DynamoDB settled where it never comes into force
/// ([`crate::state::provisioning::dynamodb_table::readiness`]) — differ only in the type and
/// the identifier they name, so the wording cannot drift between them.
///
/// A resource whose owning service states no reason leaves the join nothing to state, and is
/// given no invented one.
pub(in crate::state) fn unstabilised_reason(
    resource_type: &str,
    identifier: &str,
    state_reason: Option<&str>,
) -> String {
    let did_not_stabilise = format!(
        "Resource of type '{resource_type}' with identifier '{identifier}' did not stabilize."
    );
    match state_reason.filter(|reason| !reason.is_empty()) {
        Some(reason) => format!("{did_not_stabilise} Status Reason is {reason}"),
        None => did_not_stabilise,
    }
}
