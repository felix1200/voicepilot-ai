import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Tab = "assistant" | "history";
type RuntimeStatus = {
  appVersion: string;
  mode: string;
  executionEnabled: boolean;
  safetyPolicy: string;
};
type Activity = { id: string; task: string; createdAt: number; status: "saved-local" };
type TaskPlan = { summary: string; steps: { title: string; detail: string }[] };

export default function App() {
  const [tab, setTab] = useState<Tab>("assistant");
  const [task, setTask] = useState("");
  const [notice, setNotice] = useState("");
  const [activity, setActivity] = useState<Activity[]>([]);
  const [runtimeLabel, setRuntimeLabel] = useState("Checking desktop runtime…");
  const [saving, setSaving] = useState(false);
  const [planning, setPlanning] = useState(false);
  const [plan, setPlan] = useState<TaskPlan | null>(null);
  const [loadingHistory, setLoadingHistory] = useState(true);

  async function refreshHistory() {
    try {
      const entries = await invoke<Activity[]>("list_tasks");
      setActivity(entries);
    } catch {
      setActivity([]);
    } finally {
      setLoadingHistory(false);
    }
  }

  useEffect(() => {
    invoke<RuntimeStatus>("get_runtime_status")
      .then((status) => setRuntimeLabel(`Desktop runtime · v${status.appVersion} · ${status.mode}`))
      .catch(() => setRuntimeLabel("Browser preview · desktop runtime unavailable"));
    void refreshHistory();
  }, []);

  async function submit() {
    const value = task.trim();
    if (!value || saving || planning) return;
    setSaving(true);
    setNotice("");
    try {
      const entry = await invoke<Activity>("save_task", { task: value });
      setActivity((current) => [entry, ...current].slice(0, 100));
      setTask("");
      setNotice("Saved to the VoicePilot local database. Nothing was sent or executed.");
    } catch (error) {
      setNotice(`Could not save task: ${String(error)}`);
    } finally {
      setSaving(false);
    }
  }

  async function createPlan() {
    const value = task.trim();
    if (!value || saving || planning) return;
    setPlanning(true);
    setNotice("");
    setPlan(null);
    try {
      const result = await invoke<TaskPlan>("plan_task", { task: value, model: null });
      setPlan(result);
      setNotice("Plan generated locally. Review it below; no system action was performed.");
    } catch (error) {
      setNotice(String(error));
    } finally {
      setPlanning(false);
    }
  }

  async function clearHistory() {
    try {
      await invoke("clear_tasks");
      setActivity([]);
      setNotice("Local task history cleared.");
    } catch (error) {
      setNotice(`Could not clear task history: ${String(error)}`);
    }
  }

  return (
    <main className="shell">
      <aside className="sidebar">
        <div className="brand"><div className="logo">V</div><div><b>VoicePilot</b><small>AI DESKTOP AGENT</small></div></div>
        <label>WORKSPACE</label>
        <button className={tab === "assistant" ? "nav active" : "nav"} onClick={() => { setTab("assistant"); setNotice(""); }}>✳　Assistant</button>
        <button className={tab === "history" ? "nav active" : "nav"} onClick={() => { setTab("history"); setNotice(""); void refreshHistory(); }}>◷　Activity history <span className="nav-count">{activity.length}</span></button>
        <div className="sidebottom">
          <div className="local"><span>●　Local mode</span><p>Device-first workspace. Cloud features will require sign-in.</p></div>
          <div className="guest"><i>G</i><span><b>Guest session</b><small>Not signed in</small></span></div>
        </div>
      </aside>
      <section className="main">
        <header>Workspace　<span>/</span>　{tab === "assistant" ? "Assistant" : "Activity history"}<aside><i/> {runtimeLabel}</aside></header>
        {tab === "assistant" ? (
          <div className="content">
            <div className="kicker">—　YOUR DESKTOP, IN YOUR CONTROL</div>
            <h1>What would you like<br/>to get <em>done?</em></h1>
            <p className="intro">Describe an outcome. Your local AI will turn it into a plan for you to review.</p>
            <div className="composer">
              <textarea value={task} onChange={e => setTask(e.target.value)} onKeyDown={e => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); void createPlan(); } }} placeholder="Describe a task… e.g. Help me organize a project checklist" aria-label="Describe a task"/>
              <footer><small>↵ Generate a plan · Shift + ↵ New line</small><div><button disabled title="Voice input will be enabled in a later phase">◉ Voice</button><button className="save-task" disabled={!task.trim() || saving || planning} onClick={() => void submit()}>{saving ? "Saving…" : "Save task"}</button><button className="send" disabled={!task.trim() || saving || planning} onClick={() => void createPlan()}>{planning ? "Planning…" : "Plan with local AI　↗"}</button></div></footer>
            </div>
            {notice && <p className="notice" role="status">{notice}</p>}
            {plan && <section className="plan-panel" aria-live="polite"><div className="plan-heading"><div><small>LOCAL AI · DRAFT PLAN</small><h2>{plan.summary}</h2></div><span>REVIEW ONLY</span></div><ol>{plan.steps.map((step, index) => <li key={index}><b>{step.title}</b><p>{step.detail}</p></li>)}</ol><p className="plan-safety">This is a suggestion only. VoicePilot has not opened apps, read files, run commands, or changed your device.</p></section>}
            <p className="trust">⌑　Planning runs on your device through Ollama. Your task is sent only to the local Ollama service.</p>
            <div className="sectiontitle"><div><small>GETTING STARTED</small><h2>Built to work with you</h2></div><label>MVP FOUNDATION</label></div>
            <div className="cards">
              <article><i>⌘</i><h3>Natural language</h3><p>Describe an outcome in plain language instead of memorizing commands.</p><small>INTERFACE READY</small></article>
              <article><i>◈</i><h3>Local-first AI</h3><p>Generate task plans on your device with an installed Ollama model.</p><small>PLANNING INTEGRATION</small></article>
              <article><i>⬡</i><h3>You stay in control</h3><p>Review proposed steps. System actions remain disabled in this release.</p><small>SAFETY BASELINE</small></article>
            </div>
          </div>
        ) : (
          <div className="content">
            <small className="muted">YOUR WORKSPACE</small>
            <div className="history-heading"><div><h1>Activity history</h1><p className="intro">Tasks saved in the local SQLite database. No tasks have been executed.</p></div>{activity.length > 0 && <button className="clear-history" onClick={() => void clearHistory()}>Clear history</button>}</div>
            {loadingHistory ? <div className="history empty-history"><b>Loading local history…</b></div> :
              activity.length === 0 ? <div className="history empty-history"><b>No saved tasks yet</b><p>Tasks you save from Assistant will appear here.</p><button onClick={() => setTab("assistant")}>Create a task</button></div> :
              <div className="activity-list">{activity.map((item) => <article className="activity-item" key={item.id}><div><b>{item.task}</b><p>{new Date(item.createdAt).toLocaleString()} · Saved on this device</p></div><span>Saved locally</span></article>)}</div>}
          </div>
        )}
      </section>
    </main>
  );
}
