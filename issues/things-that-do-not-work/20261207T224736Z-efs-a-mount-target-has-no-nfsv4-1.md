Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: efs.efs-nfs-two-node-posix-coherence-and-a-nonempty-rmdir-is-rejected
Issue-Shape-Id: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Key: efs.efs-nfs-two-node-posix-coherence-and-a-nonempty-rmdir-is-rejected|run#35|AssertionError|assert result["fstype"] == "nfs4", (
Issue-Commit: dba3df56ff8e11733abf24111e2349f44d8bc6cf

# efs: a mount target has no NFSv4.1 data plane — mounting fs-<id>.efs.<region>.amazonaws.com:/ does not produce an nfs4 mount, so no POSIX/multi-client semantics are observable

> _Note: this issue was identified against the code base at commit `dba3df56ff8e11733abf24111e2349f44d8bc6cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMountTarget

## Description
One net-new root cause.

Cause 1 of 1: an EFS file system with two available mount targets exposes no NFSv4.1 data plane, so a client that mounts it does not end up with an nfs4 filesystem at the mount point. Failing check: efs.efs-nfs-two-node-posix-coherence-and-a-nonempty-rmdir-is-rejected.

AWS: recorded behavior only — the Smithy model describes only the control plane (CreateMountTarget -> MountTargetDescription with MountTargetId ^fsmt-[0-9a-f]{8,40}$, LifeCycleState, IpAddress, NetworkInterfaceId, AvailabilityZoneName, VpcId; DescribeMountTargets paginates MountTargetDescriptions; errors AvailabilityZonesMismatch/BadRequest/FileSystemNotFound/IncorrectFileSystemLifeCycleState/IpAddressInUse/MountTargetConflict/NoFreeAddressesInSubnet/SecurityGroupNotFound/SubnetNotFound), and says nothing about the NFS service itself. The recording shows that once a mount target is 'available', the file system is reachable over NFSv4.1 at the regional file-system DNS name <file-system-id>.efs.<region>.amazonaws.com:/ from a host in the mount target's subnet, and that `mount -t nfs4 -o nfsvers=4.1,rsize=1048576,wsize=1048576,hard,timeo=600,retrans=2,noresvport <fs-id>.efs.<region>.amazonaws.com:/ <dir>` yields a mount that /proc/mounts reports with fstype `nfs4`, whose statfs f_type is the NFS magic, and whose statvfs f_bsize is EFS's 1 MiB (1048576). On that mount the recording further shows ordinary POSIX multi-client semantics: lossless single-writer O_APPEND, untorn concurrent 512-byte appends from two clients, close-to-open consistency across clients, hard links sharing one inode with st_nlink 2 then 1 after one name is unlinked, atomic rename observed from the other client, and rmdir of a non-empty directory refused with ENOTEMPTY while leaving the directory and its occupant intact.

Emulator: the control plane is green — the file system is 'available' and reports two mount targets — but the mount point is not an NFS mount. The node reports fstype '' for /mnt/sim2real-efs (the mount point does not appear as an nfs4 entry at all), so the check fails at its first data-plane guard: "node A mounted /mnt/sim2real-efs as '', not 'nfs4' -- a tmpfs or a bind mount would satisfy every later assertion for the wrong reason". Nothing is served at <fs-id>.efs.<region>.amazonaws.com on the NFS port, so no statfs magic, no 1048576 f_bsize, and none of the POSIX coherence or the ENOTEMPTY refusal above is observable.

Why: a client that provisions EFS against the emulator gets a control plane that claims a usable, mounted-and-available file system while every workload that actually reads or writes through the mount fails or, worse, silently lands on some other local filesystem. Any test of shared storage — cross-node coherence, append-only logs, hard links, atomic rename-into-place, ENOTEMPTY-guarded cleanup — cannot run, and a passing run against a non-NFS mount would validate the wrong thing. The NFS semantics (ENOTEMPTY, atomicity, close-to-open) are exactly what the application depends on and what no object store substitute provides.

Fix: the EFS mount-target data plane — the component that should stand up an NFSv4.1 endpoint for an available mount target and resolve/serve the file-system DNS name <fs-id>.efs.<region>.amazonaws.com from within the mount target's subnet, backed by the EFS file-system state (directories, inodes, link counts) with POSIX semantics. The CreateMountTarget handler must bind that endpoint when it transitions a mount target to 'available', and DeleteMountTarget must tear it down; the control-plane shapes themselves are already correct.

Traces: efs.efs-nfs-two-node-posix-coherence-and-a-nonempty-rmdir-is-rejected (fails at the fstype guard; every later POSIX/ENOTEMPTY assertion in that check is downstream of the same cause).

## Evidence
Check efs.efs-nfs-two-node-posix-coherence-and-a-nonempty-rmdir-is-rejected, [mismatch]:

  File "check_efs_efs_nfs_two_node_posix_coherence_and_a_nonempty_rmdir_is_rejected.py", line 561, in run
    assert result["fstype"] == "nfs4", (
  AssertionError: node A mounted /mnt/sim2real-efs as '', not 'nfs4' -- a tmpfs or a bind mount would satisfy every later assertion for the wrong reason

Expected (AWS, recorded): after `mount -t nfs4 -o nfsvers=4.1,rsize=1048576,wsize=1048576,hard,timeo=600,retrans=2,noresvport <fs-id>.efs.<region>.amazonaws.com:/ /mnt/sim2real-efs` on a host in the mount target's subnet:
  fstype == 'nfs4', statfs magic == 'nfs', statvfs f_bsize == 1048576,
and then on that mount: single-writer O_APPEND loses nothing; two-client concurrent 512-byte appends are never torn (length a multiple of the record size, every embedded sha256 valid, both clients' tags present); the second client's first open() of a file the first client fsync'd and closed reads that content; hard links share st_ino with st_nlink (2, 2) and the survivor keeps its content with st_nlink 1 after one name is unlinked; a rename over a live target never exposes it as absent and afterwards reads the renamed-in content; rmdir of a directory holding one file reports ENOTEMPTY and leaves both the directory and its 'occupant' file unchanged; rmdir of the same directory succeeds once emptied.

Actual (emulator): fstype '' — the mount point is not an NFS mount; nothing is served for the file system's NFS endpoint. Control plane meanwhile reports the file system LifeCycleState 'available' with NumberOfMountTargets 2, i.e. it advertises a mountable file system that cannot be mounted. The file-system and mount-target ids, the DNS name, the region and the account in the recording are per-run values and are not part of the requirement; the requirement is that the available mount target serve NFSv4.1 for its file system at the file-system DNS name.

## Steps to Reproduce
1. CreateFileSystem; wait for LifeCycleState 'available'.
2. CreateMountTarget in two subnets in different availability zones of one VPC, with a security group allowing TCP 2049; wait for both to reach LifeCycleState 'available' (DescribeMountTargets).
3. From a host in one of those subnets: `mkdir -p /mnt/sim2real-efs && mount -t nfs4 -o nfsvers=4.1,rsize=1048576,wsize=1048576,hard,timeo=600,retrans=2,noresvport <fs-id>.efs.<region>.amazonaws.com:/ /mnt/sim2real-efs`.
4. Read the mount's fstype from /proc/mounts and its statfs/statvfs: AWS reports fstype 'nfs4', NFS statfs magic and f_bsize 1048576; the emulator reports fstype '' (no NFS mount present).
5. With two such hosts mounted, exercise: single-writer O_APPEND, concurrent 512-byte appends from both, close-to-open read of a fsync'd file from the other host, hard links (st_ino/st_nlink), rename over a live file, and rmdir of a non-empty directory (must fail ENOTEMPTY and change nothing). None of these is reachable against the emulator because step 3 produces no NFS mount.

Replay: run_behavioral_suite and re-run efs.efs-nfs-two-node-posix-coherence-and-a-nonempty-rmdir-is-rejected.
