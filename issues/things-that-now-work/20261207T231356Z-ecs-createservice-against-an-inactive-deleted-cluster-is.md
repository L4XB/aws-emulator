Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.cluster-delete-with-active-service-fails ecs.deleted-cluster-name-recreates-an-empty-active-cluster ecs.e2e-service-deploy-scale-drain-teardown ecs.task-definition-register-deregister-lifecycle
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|CreateService|ClientException
Issue-Key: ecs.deleted-cluster-name-recreates-an-empty-active-cluster|run#18|AssertionError|assert got == expected, f"CreateService on the deleted ({status}) cluster: {got!r}, expected {expected!r}"
Issue-Key: ecs.task-definition-register-deregister-lifecycle|run#35|AssertionError|assert got == ("ClusterNotFoundException", expected_message), (
Issue-Commit: dba3df56ff8e11733abf24111e2349f44d8bc6cf

# ecs: CreateService against an INACTIVE (deleted) cluster is refused with ClientException "Cluster was not ACTIVE." instead of ClusterNotFoundException "The referenced cluster was inactive."

> _Note: this issue was identified against the code base at commit `dba3df56ff8e11733abf24111e2349f44d8bc6cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
1 net-new root cause in the ECS CreateService cluster-resolution path.

Cause 1 of 1: CreateService on a cluster that exists but is INACTIVE (i.e. the cluster was deleted and ECS kept its tombstone) is refused with the wrong modeled error shape and the wrong message.

AWS: CreateService models both ClientException and ClusterNotFoundException (Smithy: CreateService errors = AccessDeniedException(403), ClientException(400), ClusterNotFoundException(400), InvalidParameterException(400), NamespaceNotFoundException(400), PlatformTaskDefinitionIncompatibilityException(400), PlatformUnknownException(400), ServerException(500), UnsupportedFeatureException(400)). The cluster-resolution failure class is ClusterNotFoundException — modeled as "The specified cluster wasn't found. You can view your available clusters with ListClusters. Amazon ECS clusters are Region specific." — not ClientException, which the model scopes to "errors ... usually caused by a client action ... using an action or resource on behalf of a user that doesn't have permissions ... Or ... specifying an identifier that isn't valid." Recorded behavior: AWS answers HTTP 400 with error code `ClusterNotFoundException` and the message `The referenced cluster was inactive.` when the named cluster resolves to a tombstoned/INACTIVE cluster, and `Cluster not found.` when no record of the name exists at all (the deleted-cluster check branches on exactly those two sentences). Both messages are FIXED text in their entirety: they carry no request- or state-derived variable part — no cluster name, arn, account or region is interpolated. The distinction that is required is which sentence goes with which state of the named cluster (INACTIVE tombstone -> "The referenced cluster was inactive."; no such cluster -> "Cluster not found."), and the code `ClusterNotFoundException` in both.

Emulator: the call is refused, but with error code `ClientException` and the message `Cluster was not ACTIVE.` — a sentence AWS does not emit for this (or any) ECS error class, under an error shape whose documented meaning is permissions/invalid-identifier, not cluster resolution. Replay evidence is identical across four independent checks, so the emulator takes this single branch wherever CreateService resolves its cluster.

Why: a client that catches ClusterNotFoundException to detect "my cluster is gone, re-create it" (the exact shape of the recreate-and-redeploy workflow, and of every teardown-then-verify step) sees an uncaught ClientException escape instead, and a client that inspects the message cannot tell an inactive-tombstone cluster from a never-existed one, because the emulator collapses both AWS sentences into one non-AWS sentence. Retry/idempotency logic keyed on the modeled error shape therefore mis-routes a recoverable condition as a generic client fault.

Fix: the cluster-resolution/validation step of the CreateService handler (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/ops/create_service.rs) must classify a resolved-but-not-ACTIVE cluster as ClusterNotFoundException with AWS's "The referenced cluster was inactive." sentence, and an unresolvable cluster name as ClusterNotFoundException with "Cluster not found.", instead of emitting ClientException with its own "Cluster was not ACTIVE." prose. Note that the inverse of this same resolution gate is already filed from the read side as open issue 20261125T070016Z-cloudwatch-ecs-logs-listtasks-refuses-a-live-never.md (ListTasks refusing a LIVE cluster with ClusterNotFoundException "The referenced cluster was inactive."); that issue covers ListTasks and does NOT cover this CreateService classification, so the two must be closed independently.

Traces: ecs.cluster-delete-with-active-service-fails (final "gone beat 3" CreateService on the deleted cluster), ecs.deleted-cluster-name-recreates-an-empty-active-cluster (CreateService on the INACTIVE cluster before re-creation), ecs.e2e-service-deploy-scale-drain-teardown ("Cluster gone beat 3" CreateService with launchType FARGATE), ecs.task-definition-register-deregister-lifecycle ("CreateService on the INACTIVE cluster").

## Evidence
Expected (AWS): HTTP 400, Error.Code = "ClusterNotFoundException", Error.Message = "The referenced cluster was inactive." for a CreateService naming a cluster whose DescribeClusters status is INACTIVE (and Error.Message = "Cluster not found." when the cluster name resolves to nothing at all). Both sentences are entirely fixed text.

Actual (emulator): HTTP 400, Error.Code = "ClientException", Error.Message = "Cluster was not ACTIVE."

Verbatim replay assertions:
- ecs.deleted-cluster-name-recreates-an-empty-active-cluster: AssertionError: CreateService on the deleted (INACTIVE) cluster: ('ClientException', 'Cluster was not ACTIVE.'), expected ('ClusterNotFoundException', 'The referenced cluster was inactive.')
- ecs.task-definition-register-deregister-lifecycle: AssertionError: CreateService on the INACTIVE cluster: got ('ClientException', 'Cluster was not ACTIVE.')
- ecs.cluster-delete-with-active-service-fails: AssertionError: expected error code in ('ClusterNotFoundException',), got 'ClientException': 'Cluster was not ACTIVE.'
- ecs.e2e-service-deploy-scale-drain-teardown: AssertionError: expected error code in ('ClusterNotFoundException',), got 'ClientException': 'Cluster was not ACTIVE.'

Note the earlier DeleteCluster refusal in ecs.cluster-delete-with-active-service-fails (ClusterContainsServicesException / "The Cluster cannot be deleted while Services are active.") passed, so the divergence is isolated to CreateService's cluster-state classification, not to the delete gate.

## Steps to Reproduce
1. ecs.CreateCluster(clusterName=<name>) -> cluster is ACTIVE.
2. ecs.RegisterTaskDefinition(family=<family>, networkMode=bridge, containerDefinitions=[one essential container]).
3. ecs.CreateService(cluster=<name>, serviceName=<svc>, taskDefinition=<arn>, desiredCount=0, launchType=EC2), then ecs.DeleteService(cluster=<name>, service=<svc>, force=true) and poll DescribeServices until the service reads INACTIVE/absent.
4. ecs.DeleteCluster(cluster=<name>); confirm DescribeClusters reports the cluster with status INACTIVE (the tombstone).
5. Call ecs.CreateService(cluster=<name>, serviceName=<svc2>, taskDefinition=<arn>, desiredCount=0) again against that INACTIVE cluster.
   Expected: ClientError with HTTP 400, Code "ClusterNotFoundException", Message "The referenced cluster was inactive."
   Actual: ClientError with HTTP 400, Code "ClientException", Message "Cluster was not ACTIVE."
6. For the sibling branch, repeat step 5 naming a cluster that was never created: AWS answers ClusterNotFoundException with "Cluster not found."
