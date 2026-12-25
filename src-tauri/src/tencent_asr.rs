//! Tencent Cloud one-shot ASR adapter. Secrets stay in Windows Credential Manager.
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use hmac::{Hmac, Mac};
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE, HOST};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{path::PathBuf, time::{SystemTime, UNIX_EPOCH}};
use tauri::{AppHandle, Manager};

type HmacSha256 = Hmac<Sha256>;
const CREDENTIAL_TARGET: &str = "VoicePilotAI/TencentCloudASR";
const ROLLING_FREE_CAP_MS: i64 = 4 * 60 * 60 * 1000; // Keep a 1-hour safety margin below Tencent's published 5h monthly allowance.
const ROLLING_FREE_CALL_CAP: i64 = 4_000; // Keep 1,000 calls in reserve below the published 5,000/month allowance.
const MAX_AUDIO_BYTES: usize = 1_000_000;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct TencentCredentials { secret_id: String, secret_key: String }

fn hex(bytes: &[u8]) -> String {
    const TABLE: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes { out.push(TABLE[(byte >> 4) as usize] as char); out.push(TABLE[(byte & 0x0f) as usize] as char); }
    out
}
fn sha256_hex(value: &[u8]) -> String { hex(&Sha256::digest(value)) }
fn hmac(key: &[u8], value: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(value);
    mac.finalize().into_bytes().to_vec()
}

#[cfg(target_os = "windows")]
fn store_credentials(credentials: &TencentCredentials) -> Result<(), String> {
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt};
    use winapi::um::wincred::{CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};
    let target: Vec<u16> = OsStr::new(CREDENTIAL_TARGET).encode_wide().chain(Some(0)).collect();
    let username: Vec<u16> = OsStr::new("Tencent Cloud ASR").encode_wide().chain(Some(0)).collect();
    let blob = serde_json::to_vec(credentials).map_err(|e| e.to_string())?;
    if blob.len() > 5_000 { return Err("腾讯云凭据长度异常。".into()); }
    let mut credential: CREDENTIALW = unsafe { std::mem::zeroed() };
    credential.Type = CRED_TYPE_GENERIC;
    credential.TargetName = target.as_ptr() as *mut _;
    credential.CredentialBlobSize = blob.len() as u32;
    credential.CredentialBlob = blob.as_ptr() as *mut u8;
    credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
    credential.UserName = username.as_ptr() as *mut _;
    let ok = unsafe { CredWriteW(&mut credential, 0) };
    if ok == 0 { return Err(format!("无法将密钥保存到 Windows 凭据管理器（错误码 {}）。", unsafe { winapi::um::errhandlingapi::GetLastError() })); }
    Ok(())
}

#[cfg(target_os = "windows")]
fn load_credentials() -> Result<TencentCredentials, String> {
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt, ptr};
    use winapi::um::wincred::{CredReadW, CredFree, CREDENTIALW, CRED_TYPE_GENERIC};
    let target: Vec<u16> = OsStr::new(CREDENTIAL_TARGET).encode_wide().chain(Some(0)).collect();
    let mut raw: *mut CREDENTIALW = ptr::null_mut();
    if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) } == 0 {
        return Err("尚未配置腾讯云语音识别密钥。".into());
    }
    let result = unsafe {
        let credential = &*raw;
        if credential.CredentialBlob.is_null() || credential.CredentialBlobSize == 0 || credential.CredentialBlobSize > 5_000 {
            Err("Windows 凭据中的腾讯云密钥无效。".to_string())
        } else {
            let bytes = std::slice::from_raw_parts(credential.CredentialBlob, credential.CredentialBlobSize as usize);
            serde_json::from_slice::<TencentCredentials>(bytes).map_err(|_| "Windows 凭据中的腾讯云密钥无法读取。".to_string())
        }
    };
    unsafe { CredFree(raw as *mut _); }
    result
}

#[cfg(not(target_os = "windows"))]
fn store_credentials(_: &TencentCredentials) -> Result<(), String> { Err("腾讯云凭据安全存储目前仅支持 Windows 桌面版。".into()) }
#[cfg(not(target_os = "windows"))]
fn load_credentials() -> Result<TencentCredentials, String> { Err("腾讯云语音识别目前仅支持 Windows 桌面版。".into()) }

pub fn has_credentials() -> bool {
    load_credentials().is_ok()
}

pub fn save_credentials(secret_id: String, secret_key: String) -> Result<String, String> {
    let credentials = TencentCredentials { secret_id: secret_id.trim().into(), secret_key: secret_key.trim().into() };
    if credentials.secret_id.len() < 8 || credentials.secret_id.len() > 128
        || credentials.secret_key.len() < 8 || credentials.secret_key.len() > 128 {
        return Err("请检查 SecretId 和 SecretKey 是否填写正确。".into());
    }
    store_credentials(&credentials)?;
    Ok("腾讯云密钥已安全保存到 Windows 凭据管理器。".into())
}

fn reserve_free_usage(app: &AppHandle, duration_ms: i64) -> Result<(), String> {
    let mut path: PathBuf = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    path.push("voicepilot.sqlite3");
    let mut conn = Connection::open(path).map_err(|e| format!("无法打开本地用量账本：{e}"))?;
    conn.execute_batch("CREATE TABLE IF NOT EXISTS voicepilot_asr_usage (id INTEGER PRIMARY KEY AUTOINCREMENT, used_at INTEGER NOT NULL, duration_ms INTEGER NOT NULL);")
        .map_err(|e| e.to_string())?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|e| e.to_string())?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs() as i64;
    let used: i64 = tx.query_row("SELECT COALESCE(SUM(duration_ms), 0) FROM voicepilot_asr_usage WHERE used_at >= ?1", params![now - 30 * 24 * 60 * 60], |row| row.get(0)).map_err(|e| e.to_string())?;
    let calls: i64 = tx.query_row("SELECT COUNT(*) FROM voicepilot_asr_usage WHERE used_at >= ?1", params![now - 30 * 24 * 60 * 60], |row| row.get(0)).map_err(|e| e.to_string())?;
    if used.saturating_add(duration_ms) > ROLLING_FREE_CAP_MS || calls >= ROLLING_FREE_CALL_CAP {
        return Err("VoicePilot 已达到本地 30 天云端语音免费用量保护上限。为避免产生费用，已停止云端识别。".into());
    }
    tx.execute("INSERT INTO voicepilot_asr_usage (used_at, duration_ms) VALUES (?1, ?2)", params![now, duration_ms]).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}

fn tc3_authorization(secret_id: &str, secret_key: &str, timestamp: i64, payload: &[u8]) -> String {
    let date = chrono_free_date(timestamp);
    let host = "asr.tencentcloudapi.com";
    let content_type = "application/json; charset=utf-8";
    let canonical_headers = format!("content-type:{content_type}\nhost:{host}\n");
    let signed_headers = "content-type;host";
    let canonical_request = format!("POST\n/\n\n{canonical_headers}\n{signed_headers}\n{}", sha256_hex(payload));
    let scope = format!("{date}/asr/tc3_request");
    let string_to_sign = format!("TC3-HMAC-SHA256\n{timestamp}\n{scope}\n{}", sha256_hex(canonical_request.as_bytes()));
    let secret_date = hmac(format!("TC3{secret_key}").as_bytes(), date.as_bytes());
    let secret_service = hmac(&secret_date, b"asr");
    let secret_signing = hmac(&secret_service, b"tc3_request");
    let signature = hex(&hmac(&secret_signing, string_to_sign.as_bytes()));
    format!("TC3-HMAC-SHA256 Credential={secret_id}/{scope}, SignedHeaders={signed_headers}, Signature={signature}")
}

fn chrono_free_date(timestamp: i64) -> String {
    // Gregorian civil date from Unix days; avoids another runtime dependency.
    let z = timestamp.div_euclid(86400) + 719468;
    let era = if z >= 0 { z } else { z - 146096 }.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe/1460 + doe/36524 - doe/146096).div_euclid(365);
    let mut year = yoe + era * 400;
    let doy = doe - (365*yoe + yoe/4 - yoe/100);
    let mp = (5*doy + 2).div_euclid(153);
    let day = doy - (153*mp+2).div_euclid(5) + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 { year += 1; }
    format!("{year:04}-{month:02}-{day:02}")
}

#[derive(Deserialize)]
struct TencentEnvelope { Response: Option<TencentResponse> }
#[derive(Deserialize)]
struct TencentResponse { Result: Option<String>, Error: Option<TencentError> }
#[derive(Deserialize)]
struct TencentError { Code: String, Message: String }

pub async fn recognize(app: AppHandle, audio_base64: String) -> Result<String, String> {
    let audio = BASE64.decode(&audio_base64).map_err(|_| "语音数据编码无效。".to_string())?;
    if audio.len() < 44 || audio.len() > MAX_AUDIO_BYTES { return Err("语音文件大小无效。".into()); }
    let info = crate::speech_recognition::validate_base64_wav(&audio_base64)?;
    let credentials = load_credentials()?;
    reserve_free_usage(&app, info.duration_ms as i64)?;
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs() as i64;
    let body = json!({
        "ProjectId": 0, "SubServiceType": 2, "EngSerViceType": "16k_zh",
        "SourceType": 1, "VoiceFormat": "wav", "Data": audio_base64,
        "DataLen": audio.len(), "FilterDirty": 0, "FilterModal": 0,
        "FilterPunc": 0, "ConvertNumMode": 1
    });
    let payload = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
    let authorization = tc3_authorization(&credentials.secret_id, &credentials.secret_key, timestamp, &payload);
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json; charset=utf-8"));
    headers.insert(HOST, HeaderValue::from_static("asr.tencentcloudapi.com"));
    headers.insert("X-TC-Action", HeaderValue::from_static("SentenceRecognition"));
    headers.insert("X-TC-Version", HeaderValue::from_static("2019-06-14"));
    headers.insert("X-TC-Timestamp", HeaderValue::from_str(&timestamp.to_string()).map_err(|e| e.to_string())?);
    headers.insert("X-TC-Region", HeaderValue::from_static("ap-guangzhou"));
    headers.insert(AUTHORIZATION, HeaderValue::from_str(&authorization).map_err(|e| e.to_string())?);
    let response = reqwest::Client::new().post("https://asr.tencentcloudapi.com/").headers(headers).body(payload)
        .timeout(std::time::Duration::from_secs(25)).send().await.map_err(|e| format!("腾讯云语音识别网络请求失败：{e}"))?;
    let status = response.status();
    let raw = response.text().await.map_err(|e| e.to_string())?;
    let envelope: TencentEnvelope = serde_json::from_str(&raw).map_err(|_| format!("腾讯云返回了无法识别的响应（HTTP {status}）。"))?;
    let response_body = envelope.Response.ok_or_else(|| format!("腾讯云返回缺少识别结果（HTTP {status}）。"))?;
    if let Some(error) = response_body.Error { return Err(format!("腾讯云识别失败：{}（{}）", error.Message, error.Code)); }
    let result = response_body.Result.unwrap_or_default().trim().to_string();
    if result.is_empty() { return Err("腾讯云没有识别出有效语音，请重试。".into()); }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn tc3_date_is_utc_calendar_date() { assert_eq!(chrono_free_date(1599140479), "2020-09-03"); }
    #[test] fn tc3_authorization_is_stable_and_has_expected_shape() {
        let value = tc3_authorization("AKIDEXAMPLE", "secret", 1599140479, b"{}");
        assert!(value.starts_with("TC3-HMAC-SHA256 Credential=AKIDEXAMPLE/2020-09-03/asr/tc3_request"));
        assert!(value.contains("SignedHeaders=content-type;host, Signature="));
    }
}
