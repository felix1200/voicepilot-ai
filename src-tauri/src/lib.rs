use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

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

fn database_path(app: &AppHandle) -> Result<PathBuf, String> {
    let mut dir = app.path().app_data_dir().map_err(|e| format!("Cannot resolve app data directory: {e}"))?;
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create app data directory: {e}"))?;
    dir.push("voicepilot.sqlite3");
    Ok(dir)
}

fn open_database(app: &AppHandle) -> Result<Connection, String> {
    let path = database_path(app)?;
    let conn = Connection::open(path).map_err(|e| format!("Cannot open local database: {e}"))?;
    conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(|e| e.to_string())?;
    conn.execute_batch(include_str!("../migrations/0001_init.sql"))
        .map_err(|e| format!("Cannot initialize local database: {e}"))?;
    Ok(conn)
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
            evaluate_action_proposal,
            save_task,
            list_tasks,
            clear_tasks
        ])
        .run(tauri::generate_context!())
        .expect("error while running VoicePilot AI");
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
