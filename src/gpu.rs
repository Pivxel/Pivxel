//! Optional CUDA 12 and cuDNN 9 runtime files for Turbo 2.
//!
//! Downloads the same checksum-pinned NVIDIA wheels as PivAi, then loads their
//! shared libraries globally before ONNX Runtime initializes its CUDA provider.

use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

struct Package {
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
    url: &'static str,
}

const PACKAGES: &[Package] = &[
    Package {
        name: "nvidia-cublas-cu12",
        bytes: 581217458,
        sha256: "d7d51055f161b317c7105ddaae90e71eda059026074ffef93cf7cde2886bfe72",
        url: "https://files.pythonhosted.org/packages/7b/ea/9b6c36aef90766eebb4763aded157039e797ae9789c9c216e960d1d3cd47/nvidia_cublas_cu12-12.9.3.13-py3-none-manylinux_2_27_x86_64.whl",
    },
    Package {
        name: "nvidia-cuda-nvrtc-cu12",
        bytes: 89568129,
        sha256: "210cf05005a447e29214e9ce50851e83fc5f4358df8b453155d5e1918094dcb4",
        url: "https://files.pythonhosted.org/packages/b8/85/e4af82cc9202023862090bfca4ea827d533329e925c758f0cde964cb54b7/nvidia_cuda_nvrtc_cu12-12.9.86-py3-none-manylinux2010_x86_64.manylinux_2_12_x86_64.whl",
    },
    Package {
        name: "nvidia-cuda-runtime-cu12",
        bytes: 3493179,
        sha256: "25bba2dfb01d48a9b59ca474a1ac43c6ebf7011f1b0b8cc44f54eb6ac48a96c3",
        url: "https://files.pythonhosted.org/packages/bc/46/a92db19b8309581092a3add7e6fceb4c301a3fd233969856a8cbf042cd3c/nvidia_cuda_runtime_cu12-12.9.79-py3-none-manylinux2014_x86_64.manylinux_2_17_x86_64.whl",
    },
    Package {
        name: "nvidia-cudnn-cu12",
        bytes: 722408951,
        sha256: "d9b9184290e7f9997bcd7ccaef4e992f7f736e0717755bbd6002afac611e97aa",
        url: "https://files.pythonhosted.org/packages/b0/d4/61e0dbc4673928440c8be78293ae2eb8c485889d29e71b09cc3041934c59/nvidia_cudnn_cu12-9.29.0.40-py3-none-manylinux_2_27_x86_64.whl",
    },
    Package {
        name: "nvidia-cufft-cu12",
        bytes: 200877592,
        sha256: "c67884f2a7d276b4b80eb56a79322a95df592ae5e765cf1243693365ccab4e28",
        url: "https://files.pythonhosted.org/packages/95/f4/61e6996dd20481ee834f57a8e9dca28b1869366a135e0d42e2aa8493bdd4/nvidia_cufft_cu12-11.4.1.4-py3-none-manylinux2014_x86_64.manylinux_2_17_x86_64.whl",
    },
    Package {
        name: "nvidia-curand-cu12",
        bytes: 68295626,
        sha256: "49b274db4780d421bd2ccd362e1415c13887c53c214f0d4b761752b8f9f6aa1e",
        url: "https://files.pythonhosted.org/packages/31/44/193a0e171750ca9f8320626e8a1f2381e4077a65e69e2fb9708bd479e34a/nvidia_curand_cu12-10.3.10.19-py3-none-manylinux_2_27_x86_64.whl",
    },
    Package {
        name: "nvidia-nvjitlink-cu12",
        bytes: 39748338,
        sha256: "e3f1171dbdc83c5932a45f0f4c99180a70de9bd2718c1ab77d14104f6d7147f9",
        url: "https://files.pythonhosted.org/packages/46/0c/c75bbfb967457a0b7670b8ad267bfc4fffdf341c074e0a80db06c24ccfd4/nvidia_nvjitlink_cu12-12.9.86-py3-none-manylinux2010_x86_64.manylinux_2_12_x86_64.whl",
    },
];

fn folder() -> Result<PathBuf, String> {
    let base = crate::project::config_dir().ok_or("Could not find Pivxel's config folder")?;
    let folder = base.join("gpu");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    Ok(folder)
}

pub fn is_complete() -> bool {
    folder().is_ok_and(|dir| dir.join("complete").is_file())
}

pub fn download_available() -> bool {
    cfg!(target_os = "linux") && Path::new("/proc/driver/nvidia/version").exists()
}

/// Download and checksum the CUDA dependencies, reporting aggregate progress.
pub fn download(mut progress: impl FnMut(u8)) -> Result<(), String> {
    let folder = folder()?;
    let total: u64 = PACKAGES.iter().map(|p| p.bytes).sum();
    let (mut done, mut shown) = (0u64, 0u64);
    for package in PACKAGES {
        let finished = folder.join(format!("{}.done", package.name));
        if finished.exists() {
            done += package.bytes;
            continue;
        }
        let wheel = folder.join(format!("{}.part", package.name));
        let failed = |e: &dyn std::fmt::Display| format!("{}: {e}", package.name);
        let mut from = ureq::get(package.url)
            .call()
            .map_err(|_| "Download failed; check connection and retry".to_string())?
            .into_reader();
        let mut to = File::create(&wheel).map_err(|e| failed(&e))?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0u8; 1 << 16];
        loop {
            let n = from.read(&mut buffer).map_err(|e| failed(&e))?;
            if n == 0 { break; }
            hash.update(&buffer[..n]);
            to.write_all(&buffer[..n]).map_err(|e| failed(&e))?;
            done += n as u64;
            let now = done * 100 / total;
            if now != shown {
                shown = now;
                progress(now as u8);
            }
        }
        if format!("{:x}", hash.finalize()) != package.sha256 {
            return Err(failed(&"download checksum did not match"));
        }
        unpack(&wheel, &folder).map_err(|e| failed(&e))?;
        std::fs::remove_file(&wheel).map_err(|e| failed(&e))?;
        std::fs::write(&finished, "").map_err(|e| failed(&e))?;
    }
    std::fs::write(folder.join("complete"), "").map_err(|e| e.to_string())
}

fn unpack(wheel: &Path, folder: &Path) -> Result<(), String> {
    let file = File::open(wheel).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let inside = entry.name().to_string();
        let Some(name) = Path::new(&inside).file_name().and_then(|n| n.to_str()) else { continue; };
        if entry.is_file() && inside.contains("/lib/") && name.contains(".so") {
            let mut out = File::create(folder.join(name)).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Load downloaded libraries into the process before ONNX Runtime opens CUDA.
#[cfg(unix)]
pub fn load() {
    use libloading::os::unix::{Library, RTLD_GLOBAL, RTLD_NOW};
    use std::sync::OnceLock;
    static LOADED: OnceLock<()> = OnceLock::new();
    if !is_complete() { return; }
    LOADED.get_or_init(|| {
        let Ok(folder) = folder() else { return; };
        let Ok(entries) = std::fs::read_dir(folder) else { return; };
        let mut waiting: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.to_string_lossy().contains(".so"))
            .collect();
        loop {
            let before = waiting.len();
            waiting.retain(|path| match unsafe { Library::open(Some(path), RTLD_NOW | RTLD_GLOBAL) } {
                Ok(library) => { std::mem::forget(library); false }
                Err(_) => true,
            });
            if waiting.len() == before { break; }
        }
    });
}

#[cfg(not(unix))]
pub fn load() {}
