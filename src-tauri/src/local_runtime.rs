//! Managed local AI asset installer.
//! Only pinned HTTPS assets are accepted. Downloads resume into .part files,
//! are SHA-256 verified, and are atomically promoted before use.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Mutex, OnceLock, atomic::{AtomicBool, Ordering}},
    time::Duration,
};
use zip::ZipArchive;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeAsset {
    pub version: &'static str,
    pub platform: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size_bytes: u64,
    pub executable: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelAsset {
    pub id: &'static str,
    pub display_name: &'static str,
    pub repository: &'static str,
    pub revision: &'static str,
    pub filename: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size_bytes: u64,
    pub minimum_recommended_ram_gb: u8,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeManifest {
    pub provider: &'static str,
    pub api_base_url: &'static str,
    pub runtime: RuntimeAsset,
    pub default_text_model: ModelAsset,
    pub download_required: bool,
    pub payment_enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallStatus {
    pub runtime_installed: bool,
    pub model_installed: bool,
    pub runtime_path: String,
    pub model_path: String,
    pub model_size_bytes: u64,
    pub installing: bool,
    pub runtime_download_bytes: u64,
    pub runtime_download_total_bytes: u64,
    pub model_download_bytes: u64,
    pub model_download_total_bytes: u64,
}

pub fn recommended_manifest() -> RuntimeManifest {
    RuntimeManifest {
        provider: "llama.cpp",
        api_base_url: "http://127.0.0.1:11435",
        runtime: RuntimeAsset {
            version: "b13593",
            platform: "windows-x64-cpu",
            url: "https://github.com/ggml-org/llama.cpp/releases/download/b13593/llama-b13593-bin-win-cpu-x64.zip",
            sha256: "0008a14e5491e444933cb4867b6f4323d2ef9abfbd91938335bac2dd2d243c4b",
            size_bytes: 27_749_849,
            executable: "llama-server.exe",
        },
        default_text_model: ModelAsset {
            id: "qwen3-4b-q4km",
            display_name: "Qwen3 4B Q4_K_M",
            repository: "Qwen/Qwen3-4B-GGUF",
            revision: "bc640142c66e1fdd12af0bd68f40445458f3869b",
            filename: "Qwen3-4B-Q4_K_M.gguf",
            url: "https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/bc640142c66e1fdd12af0bd68f40445458f3869b/Qwen3-4B-Q4_K_M.gguf",
            sha256: "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5",
            size_bytes: 2_500_000_000,
            minimum_recommended_ram_gb: 8,
        },
        download_required: true,
        payment_enabled: false,
    }
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("Cannot open downloaded asset: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 1024 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|e| format!("Cannot hash asset: {e}"))?;
        if count == 0 { break; }
        hasher.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn download_resumable(url: &str, target: &Path, expected_sha256: &str, max_bytes: u64) -> Result<(), String> {
    if !url.starts_with("https://") || expected_sha256.len() != 64 {
        return Err("Asset manifest failed URL or digest validation.".into());
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Cannot create asset directory: {e}"))?;
    }
    if target.exists() {
        if sha256_file(target)?.eq_ignore_ascii_case(expected_sha256) {
            return Ok(());
        }
        fs::remove_file(target).map_err(|e| format!("Cannot remove invalid existing asset: {e}"))?;
    }

    let part = target.with_extension(format!("{}part", target.extension().and_then(|v| v.to_str()).unwrap_or("")));
    let existing = if part.exists() { fs::metadata(&part).map_err(|e| e.to_string())?.len() } else { 0 };
    if existing > max_bytes {
        fs::remove_file(&part).map_err(|e| e.to_string())?;
    }
    let offset = if existing > max_bytes { 0 } else { existing };

    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(60 * 60 * 4))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build().map_err(|e| format!("Cannot initialize secure downloader: {e}"))?;
    let mut request = client.get(url);
    if offset > 0 { request = request.header(reqwest::header::RANGE, format!("bytes={offset}-")); }
    let mut response = request.send().map_err(|e| format!("Asset download failed: {e}"))?;
    if !response.status().is_success() && response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        if response.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
            let _ = fs::remove_file(&part);
            return Err("The saved partial download was rejected by the server and has been cleared. Retry the installation.".into());
        }
        return Err(format!("Asset server returned HTTP {}.", response.status()));
    }
    let append = offset > 0 && response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
    let mut file = if append {
        OpenOptions::new().create(true).append(true).open(&part)
    } else {
        OpenOptions::new().create(true).write(true).truncate(true).open(&part)
    }.map_err(|e| format!("Cannot create download file: {e}"))?;

    let mut total = if append { offset } else { 0 };
    let mut buffer = [0u8; 1024 * 1024];
    loop {
        let count = response.read(&mut buffer).map_err(|e| format!("Download interrupted; retry to resume: {e}"))?;
        if count == 0 { break; }
        total = total.saturating_add(count as u64);
        if total > max_bytes {
            return Err("Downloaded asset exceeds its permitted size limit.".into());
        }
        file.write_all(&buffer[..count]).map_err(|e| format!("Cannot write downloaded asset: {e}"))?;
    }
    file.sync_all().map_err(|e| format!("Cannot flush downloaded asset: {e}"))?;
    let digest = sha256_file(&part)?;
    if !digest.eq_ignore_ascii_case(expected_sha256) {
        drop(file);
        let _ = fs::remove_file(&part);
        return Err("SHA-256 verification failed. The invalid partial download was removed; retry to download a clean copy.".into());
    }
    fs::rename(&part, target).map_err(|e| format!("Cannot finalize verified download: {e}"))?;
    Ok(())
}

fn safe_extract_zip(archive_path: &Path, destination: &Path) -> Result<(), String> {
    let file = File::open(archive_path).map_err(|e| format!("Cannot open runtime archive: {e}"))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("Runtime archive is invalid: {e}"))?;
    if archive.len() > 2_000 { return Err("Runtime archive contains too many entries.".into()); }
    fs::create_dir_all(destination).map_err(|e| e.to_string())?;
    let mut extracted = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| format!("Cannot read archive entry: {e}"))?;
        let relative = entry.enclosed_name().ok_or_else(|| "Runtime archive contains an unsafe path.".to_string())?.to_path_buf();
        if entry.unix_mode().map(|mode| (mode & 0o170000) == 0o120000).unwrap_or(false) {
            return Err("Runtime archive contains a symbolic link; extraction was blocked.".into());
        }
        extracted = extracted.saturating_add(entry.size());
        if extracted > 500 * 1024 * 1024 { return Err("Runtime archive expands beyond the 500 MB safety limit.".into()); }
        let output = destination.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&output).map_err(|e| format!("Cannot create runtime folder: {e}"))?;
        } else {
            if let Some(parent) = output.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
            let mut out = OpenOptions::new().create_new(true).write(true).open(&output)
                .map_err(|e| format!("Cannot create extracted runtime file: {e}"))?;
            std::io::copy(&mut entry, &mut out).map_err(|e| format!("Cannot extract runtime file: {e}"))?;
        }
    }
    Ok(())
}

fn asset_paths(root: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let runtime_dir = root.join("runtime");
    let model_dir = root.join("models");
    let archive = root.join("downloads").join("llama-runtime.zip");
    let model = model_dir.join("Qwen3-4B-Q4_K_M.gguf");
    (runtime_dir, model_dir, archive, model)
}

pub fn install_status(root: &Path) -> InstallStatus {
    let manifest = recommended_manifest();
    let (runtime_dir, _, _, model) = asset_paths(root);
    let runtime = runtime_dir.join(manifest.runtime.executable);
    let runtime_installed = runtime.is_file();
    let model_installed = model.is_file()
        && fs::metadata(&model).map(|m| m.len() > 1_000_000_000).unwrap_or(false);
    let runtime_part = root.join("downloads").join("llama-runtime.zippart");
    let model_part = root.join("models").join("Qwen3-4B-Q4_K_M.ggufpart");
    let runtime_download_bytes = if runtime_installed {
        manifest.runtime.size_bytes
    } else {
        fs::metadata(&runtime_part).map(|m| m.len()).unwrap_or(0)
    };
    let model_size_bytes = fs::metadata(&model).map(|m| m.len()).unwrap_or(0);
    let model_download_bytes = if model_installed {
        model_size_bytes
    } else {
        fs::metadata(&model_part).map(|m| m.len()).unwrap_or(0)
    };
    InstallStatus {
        runtime_installed,
        model_installed,
        runtime_path: runtime.to_string_lossy().into_owned(),
        model_path: model.to_string_lossy().into_owned(),
        model_size_bytes,
        installing: INSTALL_IN_PROGRESS.load(Ordering::SeqCst),
        runtime_download_bytes,
        runtime_download_total_bytes: manifest.runtime.size_bytes,
        model_download_bytes,
        model_download_total_bytes: manifest.default_text_model.size_bytes,
    }
}


fn copy_dir_all(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_all(&from, &to)?;
        } else if file_type.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}


static LLAMA_SERVER: OnceLock<Mutex<Option<Child>>> = OnceLock::new();
static INSTALL_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

struct InstallGuard;
impl Drop for InstallGuard {
    fn drop(&mut self) { INSTALL_IN_PROGRESS.store(false, Ordering::SeqCst); }
}

fn server_process() -> &'static Mutex<Option<Child>> {
    LLAMA_SERVER.get_or_init(|| Mutex::new(None))
}

pub fn start_server(root: &Path) -> Result<bool, String> {
    let manifest = recommended_manifest();
    let (runtime_dir, _, _, model_path) = asset_paths(root);
    let executable = runtime_dir.join(manifest.runtime.executable);
    if !executable.is_file() || !model_path.is_file() {
        return Err("Local AI is not installed yet. Install the runtime and model first.".into());
    }
    let mut guard = server_process().lock().map_err(|_| "Local AI process state is unavailable.".to_string())?;
    if let Some(child) = guard.as_mut() {
        match child.try_wait() {
            Ok(None) => return Ok(true),
            Ok(Some(_)) => { *guard = None; }
            Err(error) => return Err(format!("Cannot inspect local AI process: {error}")),
        }
    }
    let child = Command::new(&executable)
        .current_dir(&runtime_dir)
        .arg("-m").arg(&model_path)
        .arg("--host").arg("127.0.0.1")
        .arg("--port").arg("11435")
        .arg("-c").arg("4096")
        .arg("--n-gpu-layers").arg("0")
        .arg("--no-webui")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not start the managed llama.cpp runtime: {error}"))?;
    *guard = Some(child);
    Ok(true)
}

pub fn stop_server() -> Result<bool, String> {
    let mut guard = server_process().lock().map_err(|_| "Local AI process state is unavailable.".to_string())?;
    if let Some(mut child) = guard.take() {
        match child.try_wait() {
            Ok(Some(_)) => Ok(false),
            Ok(None) => {
                child.kill().map_err(|error| format!("Cannot stop local AI runtime: {error}"))?;
                let _ = child.wait();
                Ok(true)
            }
            Err(error) => Err(format!("Cannot inspect local AI runtime: {error}")),
        }
    } else {
        Ok(false)
    }
}

pub fn server_running() -> bool {
    let Ok(mut guard) = server_process().lock() else { return false; };
    if let Some(child) = guard.as_mut() {
        match child.try_wait() {
            Ok(None) => true,
            Ok(Some(_)) | Err(_) => { *guard = None; false }
        }
    } else { false }
}

pub fn install_assets(root: &Path) -> Result<InstallStatus, String> {
    if INSTALL_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        return Err("Local AI installation is already running.".into());
    }
    let _install_guard = InstallGuard;
    let manifest = recommended_manifest();
    let (runtime_dir, model_dir, archive, model) = asset_paths(root);
    if !install_status(root).runtime_installed {
        download_resumable(
            manifest.runtime.url, &archive, manifest.runtime.sha256, 100 * 1024 * 1024
        )?;
        let staging = root.join("runtime-staging");
        if staging.exists() { fs::remove_dir_all(&staging).map_err(|e| e.to_string())?; }
        safe_extract_zip(&archive, &staging)?;
        let executable = find_named_file(&staging, manifest.runtime.executable)
            .ok_or_else(|| "Verified runtime archive did not contain llama-server.exe.".to_string())?;
        if runtime_dir.exists() { fs::remove_dir_all(&runtime_dir).map_err(|e| e.to_string())?; }
        let executable_dir = executable.parent().ok_or("Invalid runtime executable path")?;
        match fs::rename(executable_dir, &runtime_dir) {
            Ok(()) => {}
            Err(_) => {
                // Preserve adjacent DLLs and other runtime files when a cross-volume rename fails.
                copy_dir_all(executable_dir, &runtime_dir)
                    .map_err(|e| format!("Cannot copy runtime files: {e}"))?;
            }
        }
        let _ = fs::remove_dir_all(&staging);
    }
    fs::create_dir_all(&model_dir).map_err(|e| format!("Cannot create model folder: {e}"))?;
    download_resumable(
        manifest.default_text_model.url, &model,
        manifest.default_text_model.sha256, 3_000_000_000
    )?;
    Ok(install_status(root))
}

fn find_named_file(root: &Path, name: &str) -> Option<PathBuf> {
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries = fs::read_dir(dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() { pending.push(path); }
            else if path.file_name().and_then(|v| v.to_str()) == Some(name) { return Some(path); }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_uses_pinned_verified_sources_and_sha256() {
        let manifest = recommended_manifest();
        assert!(manifest.runtime.url.starts_with("https://"));
        assert!(manifest.default_text_model.url.starts_with("https://"));
        assert_eq!(manifest.runtime.sha256, "0008a14e5491e444933cb4867b6f4323d2ef9abfbd91938335bac2dd2d243c4b");
        assert_eq!(manifest.default_text_model.sha256, "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5");
        assert!(!manifest.payment_enabled);
    }

    #[test]
    fn archive_path_traversal_is_rejected_by_the_extractor() {
        use std::io::{Cursor, Write};
        use zip::{write::SimpleFileOptions, ZipWriter};

        let root = std::env::temp_dir().join(format!("voicepilot-zip-test-{}", uuid::Uuid::new_v4()));
        let archive_path = root.join("malicious.zip");
        let destination = root.join("extract");
        fs::create_dir_all(&root).unwrap();

        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file("../evil.exe", SimpleFileOptions::default()).unwrap();
        writer.write_all(b"not executable").unwrap();
        let archive = writer.finish().unwrap().into_inner();
        fs::write(&archive_path, archive).unwrap();

        let result = safe_extract_zip(&archive_path, &destination);
        assert!(result.is_err(), "the extractor must reject parent-directory entries");
        assert!(!root.join("evil.exe").exists(), "no file may escape the extraction root");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn safe_archive_extracts_files_inside_the_destination() {
        use std::io::{Cursor, Write};
        use zip::{write::SimpleFileOptions, ZipWriter};

        let root = std::env::temp_dir().join(format!("voicepilot-zip-safe-test-{}", uuid::Uuid::new_v4()));
        let archive_path = root.join("valid.zip");
        let destination = root.join("extract");
        fs::create_dir_all(&root).unwrap();

        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file("bin/llama-server.exe", SimpleFileOptions::default()).unwrap();
        writer.write_all(b"test-runtime").unwrap();
        let archive = writer.finish().unwrap().into_inner();
        fs::write(&archive_path, archive).unwrap();

        safe_extract_zip(&archive_path, &destination).unwrap();
        assert_eq!(
            fs::read(destination.join("bin/llama-server.exe")).unwrap(),
            b"test-runtime"
        );

        let _ = fs::remove_dir_all(&root);
    }
}
