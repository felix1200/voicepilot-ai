use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowApp { Browser, Wechat, Excel }

impl WorkflowApp {
    pub fn label(&self) -> &'static str {
        match self { Self::Browser => "浏览器", Self::Wechat => "微信", Self::Excel => "Excel" }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowPhase { pub app: WorkflowApp, pub task: String }

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowPlan { pub summary: String, pub phases: Vec<WorkflowPhase> }

pub fn validate_workflow_plan(mut plan: WorkflowPlan) -> Result<WorkflowPlan, String> {
    plan.summary = plan.summary.trim().to_string();
    if plan.summary.is_empty() || plan.summary.chars().count() > 300 { return Err("跨软件计划摘要无效。".into()); }
    if !(2..=5).contains(&plan.phases.len()) { return Err("跨软件计划必须包含 2 到 5 个软件阶段；没有执行任何操作。".into()); }
    for phase in &mut plan.phases {
        phase.task = phase.task.trim().to_string();
        if phase.task.is_empty() || phase.task.chars().count() > 700 { return Err("跨软件阶段任务为空或过长；没有执行任何操作。".into()); }
    }
    for pair in plan.phases.windows(2) {
        if std::mem::discriminant(&pair[0].app) == std::mem::discriminant(&pair[1].app) {
            return Err("跨软件计划包含重复相邻阶段，可能存在错误拆分；没有执行任何操作。".into());
        }
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::WorkflowPlan;
    #[test]
    fn validates_browser_wechat_excel_phases() {
        let p: WorkflowPlan = serde_json::from_str(r#"{"summary":"跨软件","phases":[{"app":"browser","task":"搜索"},{"app":"wechat","task":"发送给张三"},{"app":"excel","task":"记录价格"}]}"#).unwrap();
        assert!(super::validate_workflow_plan(p).is_ok());
    }
    #[test]
    fn rejects_empty_and_oversized_workflows() {
        let p: WorkflowPlan = serde_json::from_str(r#"{"summary":"x","phases":[]}"#).unwrap();
        assert!(super::validate_workflow_plan(p).is_err());
        let phases = (0..6).map(|i| format!(r#"{{"app":"{}","task":"step {i}"}}"#, if i % 2 == 0 {"browser"} else {"excel"})).collect::<Vec<_>>().join(",");
        let json = format!(r#"{{"summary":"x","phases":[{phases}]}}"#);
        assert!(serde_json::from_str::<WorkflowPlan>(&json).ok().and_then(|p| super::validate_workflow_plan(p).ok()).is_none());
    }
    #[test]
    fn rejects_repeated_adjacent_apps() {
        let p: WorkflowPlan = serde_json::from_str(r#"{"summary":"x","phases":[{"app":"wechat","task":"a"},{"app":"wechat","task":"b"}]}"#).unwrap();
        assert!(super::validate_workflow_plan(p).is_err());
    }
}
