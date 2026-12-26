use std::cmp::Ordering;

use ed25519_dalek::Signature;
use prompthub_core::{identity, services::updater::parse_version};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Failure, Result, TARGET, Updater};

pub(super) const MAX_METADATA: u64 = 16 * 1024;
const MAX_PACKAGE: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Preview,
}

impl Channel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Preview => "preview",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Part {
    pub role: String,
    version: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    app: String,
    pub version: String,
    pub channel: Channel,
    os: String,
    arch: String,
    package: String,
    protocol: u32,
    pub size: u64,
    pub sha256: String,
    pub parts: [Part; 3],
}

pub(super) fn valid_hash(raw: &str) -> bool {
    raw.len() == 64
        && raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Manifest {
    fn validate(&self) -> Result<()> {
        let version = parse_version(&self.version).map_err(|_| Failure::Metadata)?;
        if self.version.len() > 96
            || version.to_string() != self.version
            || !version.build.is_empty()
            || (self.channel == Channel::Stable && !version.pre.is_empty())
            || self.app != identity::APPLICATION_ID
            || self.os != "windows"
            || self.arch != "x86_64"
            || self.package != TARGET
            || self.protocol != 1
            || !valid_hash(&self.sha256)
            || self.size > MAX_PACKAGE
        {
            return Err(Failure::Metadata);
        }
        for (part, role) in self.parts.iter().zip(["desktop", "helper", "launcher"]) {
            if part.role != role
                || part.version != self.version
                || !valid_hash(&part.sha256)
                || !(1..=MAX_PACKAGE).contains(&part.size)
                || (role == "launcher" && part.size > 1024 * 1024)
            {
                return Err(Failure::Metadata);
            }
        }
        if self.parts.iter().map(|p| p.size).sum::<u64>() != self.size {
            return Err(Failure::Metadata);
        }
        Ok(())
    }
}

/// Only produced after verifying the exact bytes, before deserializing any field.
pub struct Release {
    pub(super) manifest: Manifest,
    pub(super) envelope: Vec<u8>,
}

impl Release {
    pub fn version(&self) -> &str {
        &self.manifest.version
    }

    pub fn size(&self) -> u64 {
        self.manifest.size
    }

    pub(super) fn id(&self) -> String {
        hex::encode(Sha256::digest(&self.envelope))
    }

    pub(super) fn compare(&self, current: &str) -> Result<Ordering> {
        let parse = |v| parse_version(v).map_err(|_| Failure::Metadata);
        Ok(parse(self.version())?.cmp_precedence(&parse(current)?))
    }
}

impl Updater {
    pub(super) fn verify(&self, envelope: Vec<u8>) -> Result<Release> {
        let (raw, body) = envelope.split_at_checked(64).ok_or(Failure::Signature)?;
        let signature = Signature::from_slice(raw).map_err(|_| Failure::Signature)?;
        self.key
            .verify_strict(body, &signature)
            .map_err(|_| Failure::Signature)?;
        let manifest: Manifest = serde_json::from_slice(body).map_err(|_| Failure::Metadata)?;
        manifest.validate()?;
        Ok(Release { manifest, envelope })
    }

    pub fn check(&self, channel: Channel) -> Result<Option<Release>> {
        let mut bytes = Vec::new();
        self.fetch(&format!("{}.phs", channel.name()), MAX_METADATA, |data| {
            bytes.extend_from_slice(data);
            Ok(())
        })?;
        let release = self.verify(bytes)?;
        if release.manifest.channel != channel {
            return Err(Failure::Metadata);
        }
        match release.compare(identity::VERSION)? {
            Ordering::Greater => Ok(Some(release)),
            Ordering::Equal => Ok(None),
            Ordering::Less => Err(Failure::Metadata),
        }
    }
}
