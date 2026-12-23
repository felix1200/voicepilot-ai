use serde::{Deserialize, Serialize};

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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_runtime_status,
            evaluate_action_proposal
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
