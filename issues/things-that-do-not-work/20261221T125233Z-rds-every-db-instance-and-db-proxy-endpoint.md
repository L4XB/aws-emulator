Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.binlog-retention-hours-configuration-round-trip rds.blue-green-deployment-mysql-green-read-only-and-switchover-renames-blue rds.cloudwatch-logs-export-delivers-only-while-enabled rds.concurrent-sql-increment-loses-no-update rds.copy-from-stdin-bulk-load-rejects-a-malformed-row rds.cross-region-snapshot-copy-kms-restore-round-trip rds.database-connections-metric-tracks-live-sessions rds.db-proxy-mysql-data-plane-round-trip-pinning-and-iam-auth rds.deep-rds-1-rds-engine-truth-mysql-constraint-lock-and-charset-violations-rejected rds.deep-rds-sql-truth-force-ssl-plaintext-login-rejected rds.deep-rds-sql-truth-iam-token-past-expiry-rejected rds.deep-rds-sql-truth-mysql-replica-write-rejected-read-only rds.default-max-connections-follows-instance-class-memory-formula rds.deferred-class-modification-stays-pending-while-instance-serves-sql rds.delete-instance-with-deletion-protection-rejected-rows-still-queryable rds.deploy-db-instance-cfn-connectivity rds.deploy-rds-2-cfn-mysql-param-change-in-place-keeps-instance-and-rows rds.deploy-rds-2-cfn-mysql-sql-then-dbname-change-replaces-instance rds.e2e-parameter-change-affects-runtime-behavior rds.e2e-point-in-time-restore-recovers-data rds.e2e-read-replica-promotion-independent-writes rds.e2e-snapshot-lifecycle rds.engine-dialect-discriminator-query rds.failover-force-failover-rejected-on-a-single-az-instance-moves-no-write-role rds.failover-multi-az-instance-keeps-the-endpoint-writable-and-the-rows rds.iam-db-auth-token-connects-and-maps-to-the-granted-role rds.iam-db-auth-token-minted-for-another-user-is-refused rds.log-file-portion-contains-the-statement-the-engine-executed rds.log-file-tail-read-returns-the-newest-entries-in-write-order rds.mariadb-admin-user-lacks-super-set-global-rejected rds.mariadb-duplicate-primary-key-and-utf8mb4-round-trip rds.mariadb-require-secure-transport-plaintext-login-rejected rds.mariadb-server-version-matches-the-described-engine-version rds.mariadb-wrong-admin-password-login-rejected rds.max-connections-cap-rejects-the-overflow-session rds.modify-master-password-below-policy-rejected-live-credential-unaffected rds.mysql-auto-increment-utf8mb4-and-strict-overflow-rejected rds.mysql-autocommit-off-uncommitted-update-lock-wait-rejected-until-rollback rds.mysql-autocommit-off-update-without-start-transaction-is-undone-by-rollback rds.mysql-control-flow-and-string-functions rds.mysql-duplicate-primary-key-rejects-the-whole-multi-row-insert rds.mysql-enum-column-stores-members-and-rejects-others rds.mysql-iam-db-auth-token-binding-and-validity-enforced rds.mysql-insert-ignore-skips-duplicate-keys rds.mysql-master-user-lacks-super-set-global-rejected rds.mysql-plaintext-login-admitted-by-default-and-tls-session-reports-a-cipher rds.mysql-require-secure-transport-plaintext-login-rejected rds.mysql-select-from-dual rds.mysql-server-version-matches-the-described-engine-version rds.mysql-table-privilege-denied-until-granted rds.mysql-unknown-database-login-rejected rds.mysql-wrong-master-password-login-rejected rds.paramgroup-out-of-range-value-rejected-engine-setting-unchanged rds.pg-dialect-numeric-timestamptz-jsonb-arrays-returning-recursive-cte rds.pg-master-user-not-superuser-alter-system-rejected rds.point-in-time-restore-data-query-round-trip rds.postgres-admin-user-lacks-pg-read-server-files-role rds.postgres-create-extension-restricted-by-allowed-extensions rds.postgres-date-plus-integer-adds-days rds.postgres-default-parameter-group-plaintext-login-rejected rds.postgres-failed-statement-aborts-the-transaction-until-rollback-to-savepoint rds.postgres-gen-random-uuid-column-default rds.postgres-idle-in-transaction-session-timeout-terminates-session rds.postgres-sequence-nextval-advances rds.postgres-serial-column-assigns-increasing-ids rds.postgres-session-identity-matches-master-username-and-db-name rds.postgres-sslmode-prefer-login-negotiates-tls-in-band rds.postgres-table-privilege-denied-until-granted rds.postgres-unknown-database-login-rejected rds.postgres-varchar-and-smallint-limits-rejected rds.proxy-default-endpoint-postgres-session-reaches-target rds.rds-kill-ends-session-with-lost-connection-error rds.rds-sql-connectivity-postgres-mysql rds.read-replica-replication-query-and-promote rds.reboot-severs-open-session-rolls-back-uncommitted-keeps-committed rds.repeatable-read-transaction-sees-a-stable-snapshot rds.replica-session-read-only-override-rejected rds.replica-uncommitted-primary-write-absent-until-commit rds.serializable-write-skew-rejected-repeatable-read-permits rds.snaprestore-final-snapshot-on-delete-restores-rows rds.snaprestore-restore-over-live-instance-rejected rds.snapshot-restore-data-query-round-trip rds.snapshot-restore-different-class-and-port rds.static-parameter-pending-reboot-query-effect rds.stopped-instance-refuses-sql-and-start-keeps-rows rds.time-zone-parameter-changes-now-offset-in-new-session
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.binlog-retention-hours-configuration-round-trip|_dial#3|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], port)
Issue-Key: rds.blue-green-deployment-mysql-green-read-only-and-switchover-renames-blue|run#13|PublishedUrlRejected|src_host_dial, src_port_dial = ctx.endpoint_host(src_host, int(src_port))
Issue-Key: rds.cloudwatch-logs-export-delivers-only-while-enabled|run#23|PublishedUrlRejected|address_dial, port_dial = ctx.endpoint_host(address, int(port))
Issue-Key: rds.concurrent-sql-increment-loses-no-update|run#14|PublishedUrlRejected|addr_dial, port_dial = ctx.endpoint_host(addr, int(port))
Issue-Key: rds.copy-from-stdin-bulk-load-rejects-a-malformed-row|run#12|PublishedUrlRejected|addr_dial, port_dial = ctx.endpoint_host(addr, int(port))
Issue-Key: rds.cross-region-snapshot-copy-kms-restore-round-trip|run#23|PublishedUrlRejected|src_host, src_port = ctx.endpoint_host(src["Endpoint"]["Address"], int(src["Endpoint"]["Port"]))
Issue-Key: rds.database-connections-metric-tracks-live-sessions|run#16|PublishedUrlRejected|address_dial, port_dial = ctx.endpoint_host(address, int(port))
Issue-Key: rds.db-proxy-mysql-data-plane-round-trip-pinning-and-iam-auth|run#15|PublishedUrlRejected|direct_host, direct_port = ctx.endpoint_host(address, port)
Issue-Key: rds.deep-rds-1-rds-engine-truth-mysql-constraint-lock-and-charset-violations-rejected|run#6|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Key: rds.deep-rds-sql-truth-force-ssl-plaintext-login-rejected|run#21|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Key: rds.deep-rds-sql-truth-iam-token-past-expiry-rejected|run#13|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Key: rds.deep-rds-sql-truth-mysql-replica-write-rejected-read-only|run#12|PublishedUrlRejected|src_host_dial, src_port_dial = ctx.endpoint_host(src_host, int(src_port))
Issue-Key: rds.default-max-connections-follows-instance-class-memory-formula|_dial#11|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], port)
Issue-Key: rds.deferred-class-modification-stays-pending-while-instance-serves-sql|_dial#8|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], port)
Issue-Key: rds.delete-instance-with-deletion-protection-rejected-rows-still-queryable|run#9|PublishedUrlRejected|addr, port = ctx.endpoint_host(inst["Endpoint"]["Address"], inst["Endpoint"]["Port"])
Issue-Key: rds.deploy-db-instance-cfn-connectivity|run#13|PublishedUrlRejected|host, port = ctx.endpoint_host(host, port)
Issue-Key: rds.deploy-rds-2-cfn-mysql-param-change-in-place-keeps-instance-and-rows|run#21|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(out_a["EndpointPort"]))
Issue-Key: rds.deploy-rds-2-cfn-mysql-sql-then-dbname-change-replaces-instance|run#25|PublishedUrlRejected|host_a_dial, port_a_dial = ctx.endpoint_host(host_a, int(out_a["EndpointPort"]))
Issue-Key: rds.e2e-parameter-change-affects-runtime-behavior|run#22|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Key: rds.e2e-point-in-time-restore-recovers-data|run#14|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Key: rds.e2e-read-replica-promotion-independent-writes|run#14|PublishedUrlRejected|p_host_dial, p_port_dial = ctx.endpoint_host(p_host, int(p_port))
Issue-Key: rds.e2e-snapshot-lifecycle|run#11|PublishedUrlRejected|src_addr_dial, src_port_dial = ctx.endpoint_host(src_addr, int(src_port))
Issue-Key: rds.engine-dialect-discriminator-query|run#10|PublishedUrlRejected|pg_host_dial, pg_port_dial = ctx.endpoint_host(pg_host, int(pg_port))
Issue-Key: rds.failover-force-failover-rejected-on-a-single-az-instance-moves-no-write-role|run#17|PublishedUrlRejected|endpoint_dial, port_dial = ctx.endpoint_host(endpoint, int(port))
Issue-Key: rds.failover-multi-az-instance-keeps-the-endpoint-writable-and-the-rows|run#19|PublishedUrlRejected|endpoint_dial, port_dial = ctx.endpoint_host(endpoint, int(port))
Issue-Key: rds.iam-db-auth-token-connects-and-maps-to-the-granted-role|run#13|PublishedUrlRejected|addr_dial, port_dial = ctx.endpoint_host(addr, int(port))
Issue-Key: rds.iam-db-auth-token-minted-for-another-user-is-refused|run#18|PublishedUrlRejected|address_dial, port_dial = ctx.endpoint_host(address, int(port))
Issue-Key: rds.log-file-portion-contains-the-statement-the-engine-executed|run#23|PublishedUrlRejected|addr_dial, port_dial = ctx.endpoint_host(addr, int(port))
Issue-Key: rds.log-file-tail-read-returns-the-newest-entries-in-write-order|_connect#9|PublishedUrlRejected|host, port = ctx.endpoint_host(endpoint["Address"], int(endpoint["Port"]))
Issue-Key: rds.mariadb-admin-user-lacks-super-set-global-rejected|_dial#3|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], port)
Issue-Key: rds.mariadb-duplicate-primary-key-and-utf8mb4-round-trip|run#6|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Key: rds.mariadb-require-secure-transport-plaintext-login-rejected|run#11|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.mariadb-server-version-matches-the-described-engine-version|run#7|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.mariadb-wrong-admin-password-login-rejected|run#8|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.max-connections-cap-rejects-the-overflow-session|run#21|PublishedUrlRejected|addr_dial, port_dial = ctx.endpoint_host(addr, int(port))
Issue-Key: rds.modify-master-password-below-policy-rejected-live-credential-unaffected|run#13|PublishedUrlRejected|addr_dial, port_dial = ctx.endpoint_host(addr, int(port))
Issue-Key: rds.mysql-auto-increment-utf8mb4-and-strict-overflow-rejected|_dial#3|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], port)
Issue-Key: rds.mysql-autocommit-off-uncommitted-update-lock-wait-rejected-until-rollback|run#21|PublishedUrlRejected|host, port = ctx.endpoint_host(up["Endpoint"]["Address"], int(up["Endpoint"]["Port"]))
Issue-Key: rds.mysql-autocommit-off-update-without-start-transaction-is-undone-by-rollback|run#23|PublishedUrlRejected|host, port = ctx.endpoint_host(ready["Endpoint"]["Address"], int(ready["Endpoint"]["Port"]))
Issue-Key: rds.mysql-control-flow-and-string-functions|_sql_instance#2|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.mysql-duplicate-primary-key-rejects-the-whole-multi-row-insert|_launch#4|PublishedUrlRejected|return ctx.endpoint_host(live["Endpoint"]["Address"], int(live["Endpoint"]["Port"]))
Issue-Key: rds.mysql-enum-column-stores-members-and-rejects-others|_sql_instance#2|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.mysql-iam-db-auth-token-binding-and-validity-enforced|run#9|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(address, int(port))
Issue-Key: rds.mysql-insert-ignore-skips-duplicate-keys|_sql_instance#2|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.mysql-master-user-lacks-super-set-global-rejected|_dial#3|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], port)
Issue-Key: rds.mysql-plaintext-login-admitted-by-default-and-tls-session-reports-a-cipher|run#6|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.mysql-require-secure-transport-plaintext-login-rejected|run#11|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.mysql-select-from-dual|_sql_instance#2|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.mysql-server-version-matches-the-described-engine-version|run#7|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.mysql-table-privilege-denied-until-granted|_launch#5|PublishedUrlRejected|return ctx.endpoint_host(live["Endpoint"]["Address"], int(live["Endpoint"]["Port"]))
Issue-Key: rds.mysql-unknown-database-login-rejected|run#6|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.mysql-wrong-master-password-login-rejected|run#8|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.paramgroup-out-of-range-value-rejected-engine-setting-unchanged|run#29|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Key: rds.pg-dialect-numeric-timestamptz-jsonb-arrays-returning-recursive-cte|_dial#5|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], port)
Issue-Key: rds.pg-master-user-not-superuser-alter-system-rejected|_dial#3|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], port)
Issue-Key: rds.point-in-time-restore-data-query-round-trip|run#13|PublishedUrlRejected|src_addr_dial, src_port_dial = ctx.endpoint_host(src_addr, int(src["Endpoint"]["Port"]))
Issue-Key: rds.postgres-admin-user-lacks-pg-read-server-files-role|run#11|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.postgres-create-extension-restricted-by-allowed-extensions|run#17|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.postgres-date-plus-integer-adds-days|_sql_instance#2|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.postgres-default-parameter-group-plaintext-login-rejected|run#10|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.postgres-failed-statement-aborts-the-transaction-until-rollback-to-savepoint|_launch#4|PublishedUrlRejected|return ctx.endpoint_host(live["Endpoint"]["Address"], int(live["Endpoint"]["Port"]))
Issue-Key: rds.postgres-gen-random-uuid-column-default|_sql_instance#2|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.postgres-idle-in-transaction-session-timeout-terminates-session|run#17|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.postgres-sequence-nextval-advances|_sql_instance#2|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.postgres-serial-column-assigns-increasing-ids|_sql_instance#2|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.postgres-session-identity-matches-master-username-and-db-name|run#8|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.postgres-sslmode-prefer-login-negotiates-tls-in-band|run#6|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.postgres-table-privilege-denied-until-granted|_launch#5|PublishedUrlRejected|return ctx.endpoint_host(live["Endpoint"]["Address"], int(live["Endpoint"]["Port"]))
Issue-Key: rds.postgres-unknown-database-login-rejected|run#6|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.postgres-varchar-and-smallint-limits-rejected|_sql_instance#2|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.proxy-default-endpoint-postgres-session-reaches-target|run#23|PublishedUrlRejected|inst_host, inst_port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.rds-kill-ends-session-with-lost-connection-error|_dial#4|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], port)
Issue-Key: rds.rds-sql-connectivity-postgres-mysql|run#12|PublishedUrlRejected|addr, port = ctx.endpoint_host(addr, port)
Issue-Key: rds.read-replica-replication-query-and-promote|run#13|PublishedUrlRejected|src_addr_dial, src_port_dial = ctx.endpoint_host(src_addr, int(src_port))
Issue-Key: rds.reboot-severs-open-session-rolls-back-uncommitted-keeps-committed|_dial#4|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], port)
Issue-Key: rds.repeatable-read-transaction-sees-a-stable-snapshot|run#13|PublishedUrlRejected|addr_dial, port_dial = ctx.endpoint_host(addr, int(port))
Issue-Key: rds.replica-session-read-only-override-rejected|run#12|PublishedUrlRejected|src_addr_dial, src_port_dial = ctx.endpoint_host(src_addr, int(src_port))
Issue-Key: rds.replica-uncommitted-primary-write-absent-until-commit|run#12|PublishedUrlRejected|src_addr_dial, src_port_dial = ctx.endpoint_host(src_addr, int(src_port))
Issue-Key: rds.serializable-write-skew-rejected-repeatable-read-permits|run#11|PublishedUrlRejected|addr_dial, port_dial = ctx.endpoint_host(addr, int(port))
Issue-Key: rds.snaprestore-final-snapshot-on-delete-restores-rows|run#12|PublishedUrlRejected|src_addr_dial, src_port_dial = ctx.endpoint_host(src_addr, int(src["Endpoint"]["Port"]))
Issue-Key: rds.snaprestore-restore-over-live-instance-rejected|run#13|PublishedUrlRejected|live_addr_dial, live_port_dial = ctx.endpoint_host(live_addr, int(live_port))
Issue-Key: rds.snapshot-restore-data-query-round-trip|run#12|PublishedUrlRejected|src_addr, src_port = ctx.endpoint_host(src["Endpoint"]["Address"], src["Endpoint"]["Port"])
Issue-Key: rds.snapshot-restore-different-class-and-port|run#14|PublishedUrlRejected|src_host, src_port = ctx.endpoint_host(src["Endpoint"]["Address"], int(src["Endpoint"]["Port"]))
Issue-Key: rds.static-parameter-pending-reboot-query-effect|run#16|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Key: rds.stopped-instance-refuses-sql-and-start-keeps-rows|_dial#5|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], port)
Issue-Key: rds.time-zone-parameter-changes-now-offset-in-new-session|_dial#14|PublishedUrlRejected|return ctx.endpoint_host(inst["Endpoint"]["Address"], port)
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 1982c74dff3c43ed8b541d1e2bcdd9b3dd6b54c8

# rds: every DB-instance (and DB-proxy) Endpoint.Address is published as an unserved *.rds.amazonaws.com host, so no SQL session can be opened and 86 data-plane checks never run

> _Note: this issue was identified against the code base at commit `1982c74dff3c43ed8b541d1e2bcdd9b3dd6b54c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBInstances

## Description
Cause 1 of 1: every endpoint the emulator publishes for an RDS data-plane target — DBInstance.Endpoint.Address, and the DBProxy/proxy-target endpoint built from the same projection — is a synthesized real-AWS hostname of the form `<identifier>.<12-char-label>.<region>.rds.amazonaws.com`, a host the emulator does not serve. The harness refuses the published target before any TCP traffic, so NO database session can be opened against any engine and every behavior that lives behind that session (engine dialect, transactions, isolation, privileges, TLS, IAM auth, logs, snapshot/PITR data round-trips, failover, reboot, parameter effects) is unverifiable. All 86 failing checks listed in trace_ids fail at the same point with the same diagnosis; they are one root cause (the endpoint projection), and the fixer must re-replay the whole list.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json), shape com.amazonaws.rds#Endpoint — member `Address` is documented "Specifies the DNS address of the DB instance", member `Port` "Specifies the port that the database engine is listening on", and the shape's own doc says it "represents the information you need to connect to an Amazon RDS DB instance" and is returned by CreateDBInstance, DescribeDBInstances and DeleteDBInstance. On AWS that Address resolves to the instance's live engine listener and a client that reads Address:Port connects and authenticates as the master user. Recorded behavior: each failing check reads Endpoint.Address/Endpoint.Port out of DescribeDBInstances (or the create response) and opens a MySQL/MariaDB/PostgreSQL/SQL-Server session there, then exercises the behavior under test.

Emulator: mints an AWS-shaped public RDS hostname and publishes it in Endpoint.Address (with the emulator's own ephemeral listener port), instead of naming a host it is actually reached on. The published target is therefore refused:

  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  simparity.published.PublishedUrlRejected: endpoint_host was given <identifier>.<label>.<region>.rds.amazonaws.com:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

The fixed text of that diagnosis is the requirement being violated. The identifier, the random 12-character label, the region and the port in it are per-run values taken from the request and the emulator's state and are NOT part of the requirement; the requirement is only that Endpoint.Address name an address the emulator itself serves and that an engine listener answer there on Endpoint.Port.

Why: a client doing exactly what AWS documents — read Endpoint.Address/Endpoint.Port from a DB instance and connect — is handed an address that does not resolve to the emulator at all (and on a host with public DNS resolves toward real AWS). The control plane reports an available instance with an endpoint, yet nothing is reachable there, so every "create a database and use it" flow breaks after a seemingly successful create.

Fix: the DB-instance endpoint projection in the rds service (the component that mints Endpoint.Address at CreateDBInstance and answers it from DescribeDBInstances/ModifyDBInstance/RebootDBInstance/Delete, plus the same projection used for DBProxy and proxy-target endpoints) must publish an own host of the emulator and the port its engine listener is bound to, and an engine-protocol listener must answer there.

Related open issues, named rather than assumed to cover this: 20261217T020504Z-rds-4-net-new-causes-the-db-instance.md (DB instance endpoint published as 127.0.0.1), 20261221T111018Z-rds-db-instance-endpoint-address-and-endpoint-port.md (the same projection seen from the wire corpus), 20261218T201932Z-rds-an-oracle-db-instance-created-with-a.md and 20261217T130249Z-rds-an-oracle-cdb-instance-and-its-tenant.md (Oracle-only variants). The suite marks none of the 86 checks above as owned, so their replay keys are carried here.

Traces: all 86 check ids in trace_ids, each failing in context.py endpoint_host with PublishedUrlRejected on the published *.rds.amazonaws.com address.

## Evidence
Expected (AWS): DescribeDBInstances returns Endpoint.Address = a DNS name that resolves to the instance's live engine listener and Endpoint.Port = the engine's port; a driver connects to Address:Port, authenticates as the master user, and the check's SQL runs.

Actual (emulator), identical for all 86 checks:

  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))
  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-behav-inst-f4f7757c8784.rx61g5e7x45r.us-west-2.rds.amazonaws.com:36351 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

Same diagnosis on other engines/targets in the same run, e.g. sim2real-behav-rdspx-59dc9cea64f0.wjugri3180nn.us-west-2.rds.amazonaws.com:34531 (DB proxy, rds.db-proxy-mysql-data-plane-round-trip-pinning-and-iam-auth) and sim2real-behav-pxtgt-d34979e806d6.ab4lw3qbor06.us-west-2.rds.amazonaws.com:42919 (proxy target, rds.proxy-default-endpoint-postgres-session-reaches-target).

The instance identifiers, random labels and port numbers above are per-run values, not requirements. The defect is that the published host is not one the emulator serves.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. rds.CreateDBInstance for any engine (e.g. Engine="mysql", DBInstanceClass="db.t3.micro", AllocatedStorage=20, MasterUsername/MasterUserPassword, a DB subnet group over the run's network); wait for DBInstanceStatus "available".
3. Read DBInstance.Endpoint.Address and DBInstance.Endpoint.Port from DescribeDBInstances.
4. Observe Address is <identifier>.<random-label>.<region>.rds.amazonaws.com — not an address the emulator listens on — and Port is the emulator's ephemeral listener port.
5. Attempt a driver connection to Address:Port as the master user: the name does not resolve to the emulator, so no session can be opened.
6. Replay any of the 86 checks in trace_ids (e.g. rds.mysql-select-from-dual, rds.postgres-sequence-nextval-advances, rds.e2e-snapshot-lifecycle) to confirm the PublishedUrlRejected failure in context.py endpoint_host.
