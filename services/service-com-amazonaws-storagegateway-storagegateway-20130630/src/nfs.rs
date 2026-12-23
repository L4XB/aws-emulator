// SPDX-License-Identifier: CC0-1.0

//! A deliberately small in-process NFSv3 file share for embedded guests.
//! One session per (appliance, peer). RFC 1813 payloads use RPC record
//! marking, AUTH_SYS, and only the single-component operations below.
//! No socket, disk, host mount, cache, asynchronous upload, role assumption
//! or external endpoint. The embedded S3 service is the source of file bytes.

use super::state::{self, FileShare};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};
use std::net::Ipv4Addr;

const NOENT: u32 = 2;
const IO: u32 = 5;
const ACCES: u32 = 13;
const EXIST: u32 = 17;
const INVAL: u32 = 22;
const ROFS: u32 = 30;
const STALE: u32 = 70;
const LIMIT: usize = 65536;
const MOUNT: u32 = 100005;
const NFS: u32 = 100003;

struct Xdr<'a>(&'a [u8]);

impl<'a> Xdr<'a> {
    fn word(&mut self) -> Option<u32> {
        let (word, rest) = self.0.split_at_checked(4)?;
        self.0 = rest;
        Some(u32::from_be_bytes(word.try_into().ok()?))
    }

    fn opaque(&mut self, max: usize) -> Option<&'a [u8]> {
        let n = self.word()? as usize;
        if n > max {
            return None;
        }
        let (v, rest) = self.0.split_at_checked(n.next_multiple_of(4))?;
        self.0 = rest;
        v.get(..n)
    }
}

fn words(out: &mut Vec<u8>, values: &[u32]) {
    out.extend(values.iter().flat_map(|x| x.to_be_bytes()));
}

fn included(peer: Ipv4Addr, cidr: &str) -> bool {
    let (address, width) = cidr.split_once('/').unwrap_or((cidr, "32"));
    let (Ok(address), Ok(n)) = (address.parse::<Ipv4Addr>(), width.parse::<u32>()) else {
        return false;
    };
    n <= 32 && (u32::from(address) ^ u32::from(peer)).leading_zeros() >= n
}

#[derive(Clone, Copy)]
struct Attributes {
    uid: u32,
    gid: u32,
    mode: u32,
}

impl Attributes {
    fn permits(self, (uid, gid): (u32, u32), need: u32) -> bool {
        let shift = if uid == self.uid {
            6
        } else if gid == self.gid {
            3
        } else {
            0
        };
        uid == 0 || (self.mode >> shift) & need == need
    }

    fn encode(self, out: &mut Vec<u8>, id: u32, size: u32, dir: bool) {
        words(
            out,
            &[
                if dir { 2 } else { 1 },
                self.mode,
                1,
                self.uid,
                self.gid,
                0,
                size,
                0,
                size,
                0,
                0,
                0,
                1,
                0,
                id,
                0,
                0,
                0,
                0,
                0,
                0,
            ],
        );
    }

    fn discovery(share: &FileShare, dir: bool) -> Option<Self> {
        let d = &share.nfs_defaults;
        let mode = if dir { &d.directory_mode } else { &d.file_mode };
        Some(Self {
            uid: d.owner_id?.try_into().ok()?,
            gid: d.group_id?.try_into().ok()?,
            mode: u32::from_str_radix(mode.as_ref()?, 8).ok()?,
        })
    }
}

fn identity(share: &FileShare, uid: u32, gid: u32) -> Option<(u32, u32)> {
    match share.squash.as_str() {
        "AllSquash" => Some((65534, 65534)),
        "RootSquash" if uid == 0 => Some((65534, 65534)),
        "RootSquash" | "NoSquash" => Some((uid, gid)),
        _ => None,
    }
}

fn component(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

struct Object {
    attributes: Attributes,
    bytes: Vec<u8>,
}

async fn object(
    router: &MultiServiceRouter,
    share: &FileShare,
    name: &str,
    put: Option<(&Object, bool)>,
) -> Result<Object, u32> {
    let location = share
        .location_arn
        .strip_prefix("arn:aws:s3:::")
        .ok_or(INVAL)?;
    let (bucket, prefix) = location.split_once('/').unwrap_or((location, ""));
    let region = share.bucket_region.as_deref().ok_or(INVAL)?;
    if !service_common::s3_bucket_name::is_well_formed(bucket)
        || !component(name)
        || (!prefix.is_empty()
            && (!prefix.ends_with('/') || !prefix.trim_end_matches('/').split('/').all(component)))
        || service_common::arn::region_label(region).is_none()
    {
        return Err(INVAL);
    }
    let mut req = http::Request::builder()
        .uri(format!("https://127.0.0.1:15861/{bucket}/{prefix}{name}"))
        .header("host", "127.0.0.1:15861");
    let payload = if let Some((file, exclusive)) = put {
        if share.read_only {
            return Err(ROFS);
        }
        let tier = match share.default_storage_class.as_str() {
            "S3_STANDARD" => "STANDARD",
            "S3_STANDARD_IA" => "STANDARD_IA",
            _ => return Err(INVAL),
        };
        req = req
            .method("PUT")
            .header("x-amz-storage-class", tier)
            .header("x-amz-meta-uid", file.attributes.uid)
            .header("x-amz-meta-gid", file.attributes.gid)
            .header("x-amz-meta-mode", format!("{:04o}", file.attributes.mode));
        if exclusive {
            req = req.header("if-none-match", "*");
        }
        if share.kms_encrypted {
            if share.encryption_type.as_deref() == Some("DsseKms") {
                return Err(INVAL);
            }
            req = req
                .header("x-amz-server-side-encryption", "aws:kms")
                .header(
                    "x-amz-server-side-encryption-aws-kms-key-id",
                    share.kms_key.as_deref().ok_or(INVAL)?,
                );
        }
        file.bytes.clone()
    } else {
        req = req.method("GET");
        Vec::new()
    };
    let mut request = req.body(payload).map_err(|_| INVAL)?;
    let local = EmbeddedEmulator::from_router(router.clone());
    service_common::in_process_sigv4::sign_callback_request(&mut request, "s3", region, &local)
        .await
        .map_err(|_| IO)?;
    let response = router.dispatch(request.map(bytes::Bytes::from)).await;
    match response.status().as_u16() {
        200..=299 => (),
        404 => return Err(NOENT),
        412 => return Err(EXIST),
        403 => return Err(ACCES),
        _ => return Err(IO),
    }
    let mut attributes = Attributes::discovery(share, false).ok_or(INVAL)?;
    for (field, v, base) in [
        ("uid", &mut attributes.uid, 10),
        ("gid", &mut attributes.gid, 10),
        ("mode", &mut attributes.mode, 8),
    ] {
        if let Some(value) = response.headers().get(format!("x-amz-meta-{field}")) {
            *v = u32::from_str_radix(value.to_str().map_err(|_| IO)?, base).map_err(|_| IO)?;
        }
    }
    if response.body().len() > LIMIT {
        return Err(IO);
    }
    Ok(Object {
        attributes,
        bytes: response.into_body().to_vec(),
    })
}

enum Action<'a> {
    Mount(&'a str),
    Stat(u32),
    Lookup(u32, &'a str),
    Create(u32, &'a str, u32),
    Read(u32, u32, u32),
    Write(u32, u32, &'a [u8]),
}

fn action<'a>(input: &mut Xdr<'a>, program: u32, procedure: u32) -> Option<Action<'a>> {
    if program == MOUNT && procedure == 1 {
        return Some(Action::Mount(
            std::str::from_utf8(input.opaque(1024)?).ok()?,
        ));
    }
    if program != NFS {
        return None;
    }
    let id = u32::from_be_bytes(input.opaque(64)?.try_into().ok()?);
    match procedure {
        1 => Some(Action::Stat(id)),
        3 | 8 => {
            let name = std::str::from_utf8(input.opaque(255)?).ok()?;
            if !component(name) {
                return None;
            }
            if procedure == 3 {
                return Some(Action::Lookup(id, name));
            }
            // GUARDED create, explicit mode only.
            if input.word()? != 1 || input.word()? != 1 {
                return None;
            }
            let mode = input.word()?;
            if mode > 0o777 {
                return None;
            }
            for _ in 0..5 {
                if input.word()? != 0 {
                    return None;
                }
            }
            Some(Action::Create(id, name, mode))
        }
        6 | 7 => {
            if input.word()? != 0 {
                return None;
            }
            let off = input.word()?;
            let n = input.word()?;
            if procedure == 6 {
                return Some(Action::Read(id, off, n));
            }
            if input.word()? != 2 {
                return None;
            } // FILE_SYNC
            let data = input.opaque(LIMIT)?;
            (n as usize == data.len()).then_some(Action::Write(id, off, data))
        }
        _ => None,
    }
}

/// A private embedded guest peer. Handles belong to this session only.
pub struct NfsSession {
    gateway: String,
    peer: Ipv4Addr,
    handles: Vec<(String, String)>,
}

impl NfsSession {
    /// Establish the guest's simulated network placement outside its RPC messages.
    pub fn new(gateway: String, peer: Ipv4Addr) -> Self {
        Self {
            gateway,
            peer,
            handles: Vec::new(),
        }
    }

    fn handle(&mut self, share: &FileShare, name: &str) -> Result<u32, u32> {
        let key = (share.arn.clone(), name.to_owned());
        if let Some(idx) = self.handles.iter().position(|v| v == &key) {
            return Ok(idx as u32 + 1);
        }
        if self.handles.len() >= 1024 {
            return Err(IO);
        }
        self.handles.push(key);
        Ok(self.handles.len() as u32)
    }

    fn export(
        &self,
        engine: &engine::InMemoryEngine,
        action: &Action<'_>,
    ) -> Result<(FileShare, String), u32> {
        let state = state::service_state(engine).ok_or(IO)?;
        let mut store = state.lock();
        store.settle_file_shares(std::time::SystemTime::now());
        let gateway = store.gateways.get(&self.gateway).ok_or(NOENT)?;
        if gateway.gateway_state != state::GATEWAY_STATE_RUNNING {
            return Err(IO);
        }
        let (share, name) = match action {
            Action::Mount(path) => {
                let target = path
                    .strip_prefix('/')
                    .filter(|v| component(v))
                    .ok_or(INVAL)?;
                let mut found = store.file_shares.values().filter(|s| {
                    s.gateway_arn == self.gateway && s.file_share_name.as_deref() == Some(target)
                });
                let share = found.next().ok_or(NOENT)?;
                if found.next().is_some() {
                    return Err(INVAL);
                }
                (share, String::new())
            }
            Action::Stat(id)
            | Action::Create(id, ..)
            | Action::Lookup(id, ..)
            | Action::Read(id, ..)
            | Action::Write(id, ..) => {
                let (arn, name) = self
                    .handles
                    .get(id.checked_sub(1).ok_or(STALE)? as usize)
                    .ok_or(STALE)?;
                (store.file_shares.get(arn).ok_or(STALE)?, name.clone())
            }
        };
        if share.status != state::FILE_SHARE_STATUS_AVAILABLE
            || share.gateway_arn != self.gateway
            || !share
                .client_list
                .iter()
                .any(|cidr| included(self.peer, cidr))
        {
            return Err(ACCES);
        }
        Ok((share.clone(), name))
    }

    async fn execute(
        &mut self,
        engine: &engine::InMemoryEngine,
        router: &MultiServiceRouter,
        uid: u32,
        gid: u32,
        op: Action<'_>,
    ) -> Result<Vec<u8>, u32> {
        let (share, name) = self.export(engine, &op)?;
        let actor = identity(&share, uid, gid).ok_or(ACCES)?;
        let directory = Attributes::discovery(&share, true).ok_or(INVAL)?;
        let mut out = Vec::new();
        match op {
            Action::Mount(_) => words(&mut out, &[4, self.handle(&share, "")?, 1, 1]),
            Action::Stat(id) => {
                if name.is_empty() {
                    directory.encode(&mut out, id, 0, true);
                } else {
                    let file = object(router, &share, &name, None).await?;
                    file.attributes
                        .encode(&mut out, id, file.bytes.len() as u32, false);
                }
            }
            Action::Lookup(_, child) => {
                if !name.is_empty() {
                    return Err(INVAL);
                }
                if !directory.permits(actor, 1) {
                    return Err(ACCES);
                }
                let file = object(router, &share, child, None).await?;
                let id = self.handle(&share, child)?;
                words(&mut out, &[4, id, 1]);
                file.attributes
                    .encode(&mut out, id, file.bytes.len() as u32, false);
                words(&mut out, &[0]);
            }
            Action::Create(_, child, mode) => {
                if !name.is_empty() {
                    return Err(INVAL);
                }
                if share.read_only {
                    return Err(ROFS);
                }
                if !directory.permits(actor, 3) {
                    return Err(ACCES);
                }
                let file = Object {
                    attributes: Attributes {
                        uid: actor.0,
                        gid: actor.1,
                        mode,
                    },
                    bytes: Vec::new(),
                };
                object(router, &share, child, Some((&file, true))).await?;
                let id = self.handle(&share, child)?;
                words(&mut out, &[1, 4, id, 1]);
                file.attributes.encode(&mut out, id, 0, false);
                words(&mut out, &[0, 0]);
            }
            Action::Read(_, offset, count) => {
                let file = object(router, &share, &name, None).await?;
                if !file.attributes.permits(actor, 4) {
                    return Err(ACCES);
                }
                let start = (offset as usize).min(file.bytes.len());
                let end = (start + count as usize).min(file.bytes.len());
                let n = (end - start) as u32;
                words(&mut out, &[0, n, u32::from(end == file.bytes.len()), n]);
                out.extend_from_slice(&file.bytes[start..end]);
                out.resize(out.len().next_multiple_of(4), 0);
            }
            Action::Write(_, offset, bytes) => {
                if share.read_only {
                    return Err(ROFS);
                }
                let mut file = object(router, &share, &name, None).await?;
                if !file.attributes.permits(actor, 2) {
                    return Err(ACCES);
                }
                let start = offset as usize;
                let end = start + bytes.len();
                if end > LIMIT {
                    return Err(INVAL);
                }
                if !bytes.is_empty() {
                    file.bytes.resize(end.max(file.bytes.len()), 0);
                    file.bytes[start..end].copy_from_slice(bytes);
                    object(router, &share, &name, Some((&file, false))).await?;
                }
                words(&mut out, &[0, 0, bytes.len() as u32, 2, 0, 1]);
            }
        }
        Ok(out)
    }

    /// Process one complete ONC RPC record. Unsupported shapes return no record.
    /// No state is changed until the entire request is consumed.
    pub async fn record(
        &mut self,
        engine: &engine::InMemoryEngine,
        router: &MultiServiceRouter,
        bytes: &[u8],
    ) -> Option<Vec<u8>> {
        let mut req = Xdr(bytes);
        if bytes.len() > LIMIT + 2048 || req.word()? != (0x80000000 | req.0.len() as u32) {
            return None;
        }
        let xid = req.word()?;
        if req.word()? != 0 || req.word()? != 2 {
            return None;
        }
        let program = req.word()?;
        if req.word()? != 3 {
            return None;
        }
        let procedure = req.word()?;
        if req.word()? != 1 {
            return None;
        }
        let mut auth = Xdr(req.opaque(400)?);
        auth.word()?;
        auth.opaque(255)?;
        let (uid, gid) = (auth.word()?, auth.word()?);
        if auth.word()? != 0 || !auth.0.is_empty() || req.word()? != 0 || req.word()? != 0 {
            return None;
        }
        let op = action(&mut req, program, procedure)?;
        if !req.0.is_empty() {
            return None;
        }
        let mut reply = Vec::new();
        words(&mut reply, &[0, xid, 1, 0, 0, 0, 0]);
        match self.execute(engine, router, uid, gid, op).await {
            Ok(data) => {
                words(&mut reply, &[0]);
                reply.extend(data);
            }
            Err(code) => {
                words(&mut reply, &[code]);
                if program == NFS {
                    match procedure {
                        3 | 6 => words(&mut reply, &[0]),
                        7 | 8 => words(&mut reply, &[0, 0]),
                        _ => (),
                    }
                }
            }
        }
        let length = 0x80000000 | (reply.len() as u32 - 4);
        reply[..4].copy_from_slice(&length.to_be_bytes());
        Some(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn client_network_and_metadata() {
        let peer = Ipv4Addr::new(192, 0, 2, 22);
        assert!(included(peer, "192.0.2.0/24"));
        assert!(!included(peer, "192.0.3.0/24"));
        assert!(!included(peer, "192.0.2.22/33"));
        let attr = Attributes {
            uid: 42,
            gid: 84,
            mode: 0o640,
        };
        assert!(attr.permits((42, 1), 6));
        assert!(attr.permits((2, 84), 4));
        assert!(!attr.permits((2, 84), 2));
        assert!(!attr.permits((65534, 65534), 4));
    }
    #[test]
    fn only_a_single_leaf_is_supported() {
        assert!(!component("../a"));
        assert!(!component(".."));
        assert!(!component("folder/name"));
        assert!(component("memo-42.txt"));
        assert!(action(&mut Xdr(&[0, 0, 0, 4]), NFS, 1).is_none());
    }
}
