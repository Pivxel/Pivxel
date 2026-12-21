//! On-demand Turbo 2 files published as PivAi GitHub release assets.

use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

struct Asset {
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
    url: &'static str,
}

const ASSETS: &[Asset] = &[
    Asset {
        name: "pivai.onnx",
        bytes: 144_297_087,
        sha256: "d347336a66461c473823afca312ceb18bb4dc121419210130217a5f49ab384af",
        url: "https://github.com/Pivxel/PivAi/releases/download/Turbo2/pivai.onnx",
    },
    Asset {
        name: "words.json",
        bytes: 245_400,
        sha256: "4970c730af2892a033260419a58417fb2f3d9dac033c52f13a516a3f4aa77c2c",
        url: "https://github.com/Pivxel/PivAi/releases/download/Turbo2/words.json",
    },
];

pub fn folder() -> Result<PathBuf, String> {
    crate::project::config_dir()
        .map(|dir| dir.join("models/turbo2"))
        .ok_or_else(|| "Could not find Pivxel's config folder".into())
}

pub fn is_installed(folder: &Path) -> bool {
    ASSETS.iter().all(|asset| {
        std::fs::metadata(folder.join(asset.name))
            .is_ok_and(|meta| meta.len() == asset.bytes)
    })
}

fn matches_asset(path: &Path, asset: &Asset) -> bool {
    if std::fs::metadata(path).map_or(true, |meta| meta.len() != asset.bytes) {
        return false;
    }
    let Ok(mut file) = File::open(path) else { return false; };
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let Ok(count) = file.read(&mut buffer) else { return false; };
        if count == 0 { break; }
        hash.update(&buffer[..count]);
    }
    format!("{:x}", hash.finalize()) == asset.sha256
}

/// Download the model assets, verifying byte count and SHA-256 before install.
pub fn download(mut progress: impl FnMut(u8)) -> Result<PathBuf, String> {
    let folder = folder()?;
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let total: u64 = ASSETS.iter().map(|asset| asset.bytes).sum();
    let mut done = 0u64;
    let mut shown = 0u8;
    for asset in ASSETS {
        let target = folder.join(asset.name);
        if matches_asset(&target, asset) {
            done += asset.bytes;
            continue;
        }
        let part = folder.join(format!("{}.part", asset.name));
        let mut from = ureq::get(asset.url)
            .call()
            .map_err(|_| "Could not download Turbo 2; check your connection and retry".to_string())?
            .into_reader();
        let mut to = File::create(&part).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let mut bytes = 0u64;
        let mut buffer = vec![0u8; 1 << 20];
        loop {
            let count = from.read(&mut buffer).map_err(|_| "Turbo 2 download was interrupted; retry to resume setup".to_string())?;
            if count == 0 { break; }
            bytes += count as u64;
            hash.update(&buffer[..count]);
            to.write_all(&buffer[..count]).map_err(|e| e.to_string())?;
            done += count as u64;
            let now = (done * 100 / total).min(100) as u8;
            if now != shown { shown = now; progress(now); }
        }
        drop(to);
        if bytes != asset.bytes || format!("{:x}", hash.finalize()) != asset.sha256 {
            let _ = std::fs::remove_file(&part);
            return Err(format!("Turbo 2 file {} failed its size or checksum check", asset.name));
        }
        std::fs::rename(part, target).map_err(|e| e.to_string())?;
    }
    progress(100);
    Ok(folder)
}
