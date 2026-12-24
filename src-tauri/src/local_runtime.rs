//! Pinned, auditable first-run runtime and model manifest.
//! The installer/downloader must verify these SHA-256 digests before extraction
//! or loading. This manifest does not itself download or execute binaries.

use serde::Serialize;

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

pub fn recommended_manifest() -> RuntimeManifest {
    RuntimeManifest {
        provider: "llama.cpp",
        api_base_url: "http://127.0.0.1:11435",
        runtime: RuntimeAsset {
            version: "b13681",
            platform: "windows-x64-cpu",
            url: "https://github.com/ggml-org/llama.cpp/releases/download/b13681/llama-b13681-bin-win-cpu-x64.zip",
            sha256: "786bab26212902096b83a302f2cc6b80e45ebde00129965084f0624902338d33",
            size_bytes: 27_768_959,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_uses_pinned_https_sources_and_sha256() {
        let manifest = recommended_manifest();
        for url in [manifest.runtime.url, manifest.default_text_model.url] {
            assert!(url.starts_with("https://"));
        }
        for digest in [manifest.runtime.sha256, manifest.default_text_model.sha256] {
            assert_eq!(digest.len(), 64);
            assert!(digest.chars().all(|c| c.is_ascii_hexdigit()));
        }
        assert_eq!(manifest.runtime.executable, "llama-server.exe");
        assert!(!manifest.payment_enabled);
        assert!(manifest.download_required);
    }

    #[test]
    fn manifest_pins_model_revision_and_expected_memory_tier() {
        let model = recommended_manifest().default_text_model;
        assert_eq!(model.revision.len(), 40);
        assert_eq!(model.minimum_recommended_ram_gb, 8);
        assert!(model.url.contains(model.revision));
    }
}
