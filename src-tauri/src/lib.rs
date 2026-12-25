use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{fs, net::IpAddr, path::PathBuf, time::{Duration, SystemTime, UNIX_EPOCH}};
use url::Url;
use tauri::{AppHandle, Manager};
use uuid::Uuid;

mod local_ai;
mod local_runtime;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeStatus {
    app_version: &'static str,
    mode: &'static str,
    execution_enabled: bool,
    safety_policy: &'static str,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum ActionKind {
    OpenApplication,
    ReadFile,
    CreateTextFile,
    ShellCommand,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActionProposal {
    action_id: String,
    kind: ActionKind,
    description: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PolicyDecision {
    action_id: String,
    allowed_for_review: bool,
    requires_user_confirmation: bool,
    executable: bool,
    reason: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TaskEntry {
    id: String,
    task: String,
    created_at: i64,
    status: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanStep {
    title: String,
    detail: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TaskPlan {
    summary: String,
    steps: Vec<PlanStep>,
}

#[derive(Debug, Deserialize)]
struct OllamaGenerateResponse {
    response: String,
}

#[derive(Debug, Deserialize)]
struct OllamaChatMessage { content: String }

#[derive(Debug, Deserialize)]
struct OllamaChatResponse { message: OllamaChatMessage }

#[derive(Debug, Deserialize)]
struct OllamaModelInfo { name: String }
#[derive(Debug, Deserialize)]
struct OllamaTagsResponse { models: Vec<OllamaModelInfo> }
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaStatus { pub available: bool, pub text_model_installed: bool, pub vision_model_installed: bool, pub installed_models: Vec<String>, pub message: String }

impl OllamaStatus {
    fn with_unavailable_message(mut self, message: &str) -> Self {
        self.available = false;
        self.text_model_installed = false;
        self.vision_model_installed = false;
        self.installed_models.clear();
        self.message = message.into();
        self
    }
}

fn valid_image_payload(image_base64: &str, mime_type: &str) -> bool {
    if image_base64.is_empty() || image_base64.len() > 20 * 1024 * 1024 {
        return false;
    }
    let decoded = match BASE64.decode(image_base64) {
        Ok(bytes) if !bytes.is_empty() && bytes.len() <= 15 * 1024 * 1024 => bytes,
        _ => return false,
    };
    match mime_type {
        "image/png" => decoded.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => decoded.starts_with(&[0xff, 0xd8, 0xff]),
        "image/webp" => decoded.len() >= 12
            && &decoded[0..4] == b"RIFF"
            && &decoded[8..12] == b"WEBP",
        _ => false,
    }
}

fn database_path(app: &AppHandle) -> Result<PathBuf, String> {
    let mut dir = app.path().app_data_dir().map_err(|e| format!("Cannot resolve app data directory: {e}"))?;
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create app data directory: {e}"))?;
    dir.push("voicepilot.sqlite3");
    Ok(dir)
}

fn open_database(app: &AppHandle) -> Result<Connection, String> {
    let path = database_path(app)?;
    let conn = Connection::open(path).map_err(|e| format!("Cannot open local database: {e}"))?;
    conn.busy_timeout(Duration::from_secs(5)).map_err(|e| e.to_string())?;
    conn.execute_batch(include_str!("../migrations/0001_init.sql"))
        .map_err(|e| format!("Cannot initialize local database: {e}"))?;
    Ok(conn)
}

fn valid_model_name(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 80
        && model.chars().all(|c| c.is_ascii_alphanumeric() || "._:-".contains(c))
}

fn validate_plan(mut plan: TaskPlan) -> Result<TaskPlan, String> {
    plan.summary = plan.summary.trim().to_string();
    if plan.summary.is_empty() || plan.summary.chars().count() > 600 {
        return Err("The local model returned an invalid plan summary. Please try again.".into());
    }
    if plan.steps.is_empty() || plan.steps.len() > 8 {
        return Err("The local model must return between 1 and 8 planning steps. Please try again.".into());
    }
    for step in &mut plan.steps {
        step.title = step.title.trim().to_string();
        step.detail = step.detail.trim().to_string();
        if step.title.is_empty() || step.title.chars().count() > 120
            || step.detail.is_empty() || step.detail.chars().count() > 500
        {
            return Err("The local model returned a step outside the allowed limits. Please try again.".into());
        }
    }
    Ok(plan)
}

#[tauri::command]
fn get_runtime_status() -> RuntimeStatus {
    RuntimeStatus {
        app_version: env!("CARGO_PKG_VERSION"),
        mode: "local",
        execution_enabled: false,
        safety_policy: "proposal-only",
    }
}

/// Evaluates a typed proposal. This command never executes operating-system actions.
#[tauri::command]
fn evaluate_action_proposal(proposal: ActionProposal) -> Result<PolicyDecision, String> {
    if proposal.action_id.trim().is_empty() || proposal.action_id.len() > 80 {
        return Err("actionId must contain 1–80 characters".into());
    }
    if proposal.description.trim().is_empty() || proposal.description.len() > 500 {
        return Err("description must contain 1–500 characters".into());
    }

    let (allowed_for_review, reason) = match proposal.kind {
        ActionKind::ShellCommand => (false, "Shell commands are prohibited by the MVP safety policy."),
        ActionKind::OpenApplication => (true, "May be reviewed in a future release; execution is disabled."),
        ActionKind::ReadFile => (true, "May be reviewed in a future release; execution is disabled."),
        ActionKind::CreateTextFile => (true, "May be reviewed in a future release; execution is disabled."),
    };

    Ok(PolicyDecision {
        action_id: proposal.action_id,
        allowed_for_review,
        requires_user_confirmation: true,
        executable: false,
        reason: reason.into(),
    })
}



/// Executes only a small, explicit allowlist of low-risk desktop voice actions.
/// The model is never allowed to provide an executable path or shell command.
#[tauri::command]
fn execute_voice_command(transcript: String) -> Result<String, String> {
    let spoken = transcript.trim();
    if spoken.is_empty() || spoken.chars().count() > 2000 {
        return Err("Please say a short desktop command (up to 2,000 characters).".into());
    }
    let normalized = spoken.to_lowercase();
    let app: Option<(&str, &str)> = if normalized.contains("记事本") || normalized.contains("notepad") {
        Some(("notepad.exe", "Notepad"))
    } else if normalized.contains("计算器") || normalized.contains("calculator") || normalized.contains("calc") {
        Some(("calc.exe", "Calculator"))
    } else if normalized.contains("画图") || normalized.contains("paint") {
        Some(("mspaint.exe", "Paint"))
    } else if normalized.contains("文件资源管理器") || normalized.contains("资源管理器") || normalized.contains("file explorer") || normalized.contains("explorer") {
        Some(("explorer.exe", "File Explorer"))
    } else {
        None
    }.ok_or_else(|| "This first release supports Notepad, Calculator, Paint, and File Explorer. Try: “打开记事本并输入……”".to_string())?;

    let markers = ["并输入", "然后输入", "输入", "and type", "then type", "type"];
    let typed = markers.iter().find_map(|marker| {
        spoken.find(marker).map(|index| spoken[index + marker.len()..].trim().trim_matches([' ', '，', ',', '。', '.']).to_string())
    }).filter(|value| !value.is_empty());

    if typed.is_some() && app.0 != "notepad.exe" {
        return Err("For safety, voice typing is enabled only in Notepad in this first release. Open Notepad and dictate your text.".into());
    }

    #[cfg(target_os = "windows")]
    {
        use std::{process::Command, thread, time::Duration};
        Command::new(app.0).spawn().map_err(|e| format!("Could not open {}: {e}", app.1))?;
        if let Some(text) = typed {
            thread::sleep(Duration::from_millis(900));
            let mut enigo = enigo::Enigo::new(&enigo::Settings::default())
                .map_err(|e| format!("Keyboard control could not start: {e}"))?;
            enigo::Keyboard::text(&mut enigo, &text)
                .map_err(|e| format!("Could not type the dictated text: {e}"))?;
            Ok(format!("Opened Notepad and typed {} characters.", text.chars().count()))
        } else {
            Ok(format!("Opened {}.", app.1))
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
        Err("Direct desktop control is currently supported in the Windows app only.".into())
    }
}

/// Opens a user-supplied public website in the default browser.
/// This is the only external desktop action enabled in the MVP.
fn validate_public_web_url(input: &str) -> Result<Url, String> {
    let input = input.trim();
    if input.is_empty() || input.len() > 2048 {
        return Err("Enter a website address up to 2048 characters.".into());
    }
    let parsed = Url::parse(input)
        .map_err(|_| "Enter a complete website address beginning with https:// or http://.".to_string())?;
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return Err("For safety, VoicePilot can only open HTTP or HTTPS websites.".into());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Website addresses containing embedded usernames or passwords are blocked.".into());
    }
    let host = parsed.host_str()
        .ok_or_else(|| "The website address must include a public hostname.".to_string())?
        .to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost")
        || host.ends_with(".local") || host.ends_with(".internal")
    {
        return Err("Local network and device addresses are blocked in this release.".into());
    }
    // Url::host_str() keeps brackets around IPv6 literals, so remove them before parsing.
    let ip_host = host.strip_prefix('[').and_then(|value| value.strip_suffix(']')).unwrap_or(&host);
    if let Ok(ip) = ip_host.parse::<IpAddr>() {
        let is_non_public = match ip {
            IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local()
                || ip.is_unspecified() || ip.is_multicast(),
            IpAddr::V6(ip) => ip.is_loopback() || ip.is_unspecified() || ip.is_unique_local()
                || ip.is_unicast_link_local() || ip.is_multicast(),
        };
        if is_non_public {
            return Err("Private or local IP addresses are blocked.".into());
        }
    }
    Ok(parsed)
}

#[tauri::command]
fn open_website(url: String, user_confirmed: bool) -> Result<String, String> {
    if !user_confirmed {
        return Err("Opening a website requires explicit user confirmation.".into());
    }
    let safe_url = validate_public_web_url(&url)?;
    let host = safe_url.host_str().unwrap_or("website").to_string();
    open::that_detached(safe_url.as_str())
        .map_err(|_| "Windows could not open the website in the default browser.".to_string())?;
    Ok(format!("Opened {host} in your default browser."))
}

#[tauri::command]
async fn get_ollama_status() -> OllamaStatus {
    local_ai::OllamaProvider::new().status().await
}

fn build_ollama_status(installed_models: Vec<String>) -> OllamaStatus {
    let text_model_installed = installed_models.iter().any(|name| name == "qwen2.5:3b");
    let vision_model_installed = installed_models.iter().any(|name| name == "qwen2.5vl:3b");
    let message = if text_model_installed && vision_model_installed {
        "Ollama is ready. Both recommended local models are installed.".into()
    } else if text_model_installed || vision_model_installed {
        "Ollama is running. One or more recommended models still need to be installed.".into()
    } else {
        "Ollama is running, but the recommended VoicePilot models are not installed yet.".into()
    };
    OllamaStatus { available: true, text_model_installed, vision_model_installed, installed_models, message }
}

#[tauri::command]
fn get_local_runtime_manifest() -> local_runtime::RuntimeManifest {
    local_runtime::recommended_manifest()
}


#[tauri::command]
fn get_local_ai_install_status(app: AppHandle) -> Result<local_runtime::InstallStatus, String> {
    let root = app.path().app_data_dir()
        .map_err(|e| format!("Cannot resolve app data directory: {e}"))?
        .join("ai-runtime");
    Ok(local_runtime::install_status(&root))
}

#[tauri::command]
async fn install_local_ai_assets(app: AppHandle) -> Result<local_runtime::InstallStatus, String> {
    let root = app.path().app_data_dir()
        .map_err(|e| format!("Cannot resolve app data directory: {e}"))?
        .join("ai-runtime");
    tauri::async_runtime::spawn_blocking(move || local_runtime::install_assets(&root))
        .await
        .map_err(|e| format!("Local AI installer task failed: {e}"))?
}

#[tauri::command]
async fn get_local_ai_server_status() -> bool {
    local_runtime::server_running()
}

#[tauri::command]
async fn start_local_ai_server(app: AppHandle) -> Result<bool, String> {
    let root = app.path().app_data_dir()
        .map_err(|e| format!("Cannot resolve app data directory: {e}"))?
        .join("ai-runtime");
    tauri::async_runtime::spawn_blocking(move || local_runtime::start_server(&root))
        .await
        .map_err(|e| format!("Local AI startup task failed: {e}"))?
}

#[tauri::command]
async fn stop_local_ai_server() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(local_runtime::stop_server)
        .await
        .map_err(|e| format!("Local AI shutdown task failed: {e}"))?
}

#[tauri::command]
async fn plan_task(app: AppHandle, task: String, _model: Option<String>) -> Result<TaskPlan, String> {
    let root = app.path().app_data_dir()
        .map_err(|e| format!("Cannot resolve app data directory: {e}"))?
        .join("ai-runtime");
    tauri::async_runtime::spawn_blocking(move || local_runtime::start_server(&root))
        .await
        .map_err(|e| format!("Local AI startup task failed: {e}"))??;
    local_ai::LlamaCppProvider::new().generate_plan(task).await
}

/// Sends a user-selected image only to the local Ollama vision endpoint.
#[tauri::command]
async fn analyze_image(image_base64: String, mime_type: String, prompt: Option<String>, model: Option<String>) -> Result<String, String> {
    local_ai::OllamaProvider::new().analyze_image(image_base64, mime_type, prompt, model).await
}

#[tauri::command]
fn save_task(app: AppHandle, task: String) -> Result<TaskEntry, String> {
    let task = task.trim();
    if task.is_empty() || task.chars().count() > 4000 {
        return Err("Task must contain 1–4000 characters.".into());
    }
    let created_at = SystemTime::now().duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?.as_millis() as i64;
    let entry = TaskEntry {
        id: Uuid::new_v4().to_string(),
        task: task.to_string(),
        created_at,
        status: "saved-local".into(),
    };
    let conn = open_database(&app)?;
    conn.execute(
        "INSERT INTO tasks (id, task, created_at, status) VALUES (?1, ?2, ?3, ?4)",
        params![entry.id, entry.task, entry.created_at, entry.status],
    ).map_err(|e| format!("Cannot save task: {e}"))?;
    conn.execute(
        "DELETE FROM tasks WHERE id NOT IN (SELECT id FROM tasks ORDER BY created_at DESC LIMIT 100)",
        [],
    ).map_err(|e| format!("Cannot enforce task history limit: {e}"))?;
    Ok(entry)
}

#[tauri::command]
fn list_tasks(app: AppHandle) -> Result<Vec<TaskEntry>, String> {
    let conn = open_database(&app)?;
    let mut stmt = conn.prepare(
        "SELECT id, task, created_at, status FROM tasks ORDER BY created_at DESC LIMIT 100"
    ).map_err(|e| format!("Cannot query task history: {e}"))?;
    let rows = stmt.query_map([], |row| Ok(TaskEntry {
        id: row.get(0)?,
        task: row.get(1)?,
        created_at: row.get(2)?,
        status: row.get(3)?,
    })).map_err(|e| format!("Cannot read task history: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| format!("Cannot decode task history: {e}"))
}

#[tauri::command]
fn clear_tasks(app: AppHandle) -> Result<(), String> {
    let conn = open_database(&app)?;
    conn.execute("DELETE FROM tasks", []).map_err(|e| format!("Cannot clear task history: {e}"))?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_runtime_status,
            open_website,
            execute_voice_command,
            get_ollama_status,
            get_local_runtime_manifest,
            get_local_ai_install_status,
            install_local_ai_assets,
            get_local_ai_server_status,
            start_local_ai_server,
            stop_local_ai_server,
            evaluate_action_proposal,
            plan_task,
            analyze_image,
            save_task,
            list_tasks,
            clear_tasks
        ])
        .build(tauri::generate_context!())
        .expect("error while building VoicePilot AI")
        .run(|_app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                let _ = local_runtime::stop_server();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_website_url_policy_blocks_unsafe_targets() {
        assert!(validate_public_web_url("https://example.com/path").is_ok());
        assert!(validate_public_web_url("http://example.org").is_ok());
        assert!(validate_public_web_url("javascript:alert(1)").is_err());
        assert!(validate_public_web_url("file:///C:/Windows/win.ini").is_err());
        assert!(validate_public_web_url("https://user:pass@example.com").is_err());
        assert!(validate_public_web_url("http://localhost:3000").is_err());
        assert!(validate_public_web_url("http://127.0.0.1").is_err());
        assert!(validate_public_web_url("http://192.168.1.1").is_err());
        assert!(validate_public_web_url("http://10.0.0.1").is_err());
        assert!(validate_public_web_url("http://[::1]").is_err());
        assert!(validate_public_web_url("https://printer.local").is_err());
    }

    #[test]
    fn website_open_requires_explicit_confirmation() {
        let result = open_website("https://example.com".into(), false);
        assert!(result.is_err());
    }

    #[test]
    fn shell_commands_are_never_allowed() {
        let result = evaluate_action_proposal(ActionProposal {
            action_id: "test-shell".into(),
            kind: ActionKind::ShellCommand,
            description: "run something".into(),
        }).expect("policy evaluation should return a decision");
        assert!(!result.allowed_for_review);
        assert!(!result.executable);
        assert!(result.requires_user_confirmation);
    }

    #[test]
    fn supported_proposals_are_review_only() {
        let result = evaluate_action_proposal(ActionProposal {
            action_id: "test-file".into(),
            kind: ActionKind::CreateTextFile,
            description: "create a draft note".into(),
        }).expect("policy evaluation should return a decision");
        assert!(result.allowed_for_review);
        assert!(!result.executable);
        assert!(result.requires_user_confirmation);
    }

    #[test]
    fn empty_descriptions_are_rejected() {
        let result = evaluate_action_proposal(ActionProposal {
            action_id: "test-empty".into(),
            kind: ActionKind::ReadFile,
            description: "   ".into(),
        });
        assert!(result.is_err());
    }

    #[test]
    fn model_names_are_restricted_to_safe_characters() {
        assert!(valid_model_name("qwen2.5:3b"));
        assert!(valid_model_name("llama3.2"));
        assert!(!valid_model_name("../remote"));
        assert!(!valid_model_name(""));
    }

    #[test]
    fn image_payload_validation_rejects_invalid_data_and_types() {
        let png = BASE64.encode(b"\x89PNG\r\n\x1a\nminimal");
        let jpeg = BASE64.encode([0xff, 0xd8, 0xff, 0xd9]);
        let webp = BASE64.encode(b"RIFFxxxxWEBP");
        assert!(valid_image_payload(&png, "image/png"));
        assert!(valid_image_payload(&jpeg, "image/jpeg"));
        assert!(valid_image_payload(&webp, "image/webp"));
        assert!(!valid_image_payload(&png, "image/jpeg"));
        assert!(!valid_image_payload("YWJj", "image/png"));
        assert!(!valid_image_payload("not base64!", "image/png"));
        assert!(!valid_image_payload("", "image/png"));
        assert!(!valid_image_payload("abc", "image/png"));
        let too_large = BASE64.encode(vec![0u8; 15 * 1024 * 1024 + 1]);
        assert!(!valid_image_payload(&too_large, "image/png"));
    }

    #[test]
    fn ollama_status_detects_both_recommended_models() {
        let status = build_ollama_status(vec!["qwen2.5:3b".into(), "qwen2.5vl:3b".into(), "llama3.2:latest".into()]);
        assert!(status.available);
        assert!(status.text_model_installed);
        assert!(status.vision_model_installed);
        assert_eq!(status.installed_models.len(), 3);
        assert!(status.message.contains("Both recommended local models"));
    }

    #[test]
    fn ollama_status_reports_a_missing_vision_model() {
        let status = build_ollama_status(vec!["qwen2.5:3b".into()]);
        assert!(status.available);
        assert!(status.text_model_installed);
        assert!(!status.vision_model_installed);
        assert!(status.message.contains("still need to be installed"));
    }

    #[test]
    fn ollama_status_handles_an_empty_model_list() {
        let status = build_ollama_status(vec![]);
        assert!(status.available);
        assert!(!status.text_model_installed);
        assert!(!status.vision_model_installed);
        assert!(status.installed_models.is_empty());
        assert!(status.message.contains("not installed yet"));
    }

    #[test]
    fn plans_are_limited_and_validated() {
        let plan = TaskPlan {
            summary: "  Make a checklist  ".into(),
            steps: vec![PlanStep { title: " Step 1 ".into(), detail: " Draft it ".into() }],
        };
        let result = validate_plan(plan).unwrap();
        assert_eq!(result.summary, "Make a checklist");
        assert_eq!(result.steps[0].title, "Step 1");
    }

    #[test]
    fn empty_plans_are_rejected() {
        let plan = TaskPlan { summary: "Summary".into(), steps: vec![] };
        assert!(validate_plan(plan).is_err());
    }
}
