import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Tab = "assistant" | "history";
type RuntimeStatus = {
  appVersion: string;
  mode: string;
  executionEnabled: boolean;
  safetyPolicy: string;
};
type Activity = { id: string; task: string; createdAt: string; status: "saved-local" };

const STORAGE_KEY = "voicepilot.activity.v1";
function readActivity(): Activity[] {
  try {
    const value = JSON.parse(localStorage.getItem(STORAGE_KEY) || "[]");
    return Array.isArray(value) ? value.filter((item) =>
      item && typeof item.id === "string" && typeof item.task === "string" &&
      typeof item.createdAt === "string" && item.status === "saved-local"
    ).slice(0, 100) : [];
  } catch { return []; }
}

export default function App() {
  const [tab, setTab] = useState<Tab>("assistant");
  const [task, setTask] = useState("");
  const [notice, setNotice] = useState("");
  const [activity, setActivity] = useState<Activity[]>(readActivity);
  const [runtimeLabel, setRuntimeLabel] = useState("Checking desktop runtime…");

  useEffect(() => {
    invoke<RuntimeStatus>("get_runtime_status")
      .then((status) => setRuntimeLabel(`Desktop runtime · v${status.appVersion} · ${status.mode}`))
      .catch(() => setRuntimeLabel("Browser preview · desktop runtime unavailable"));
  }, []);

  function submit() {
    const value = task.trim();
    if (!value) return;
    const entry: Activity = {
      id: `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
      task: value,
      createdAt: new Date().toISOString(),
      status: "saved-local",
    };
    const next = [entry, ...activity].slice(0, 100);
    setActivity(next);
    try { localStorage.setItem(STORAGE_KEY, JSON.stringify(next)); }
    catch { setNotice("This task could not be saved in local storage. Nothing was sent or executed."); return; }
    setTask("");
    setNotice("Saved to this device. AI planning is not connected yet; nothing was sent or executed.");
  }

  function clearHistory() {
    setActivity([]);
    try { localStorage.removeItem(STORAGE_KEY); } catch { /* keep the in-memory view cleared */ }
  }

  return (
    <main className="shell">
      <aside className="sidebar">
        <div className="brand"><div className="logo">V</div><div><b>VoicePilot</b><small>AI DESKTOP AGENT</small></div></div>
        <label>WORKSPACE</label>
        <button className={tab === "assistant" ? "nav active" : "nav"} onClick={() => { setTab("assistant"); setNotice(""); }}>✳　Assistant</button>
        <button className={tab === "history" ? "nav active" : "nav"} onClick={() => { setTab("history"); setNotice(""); }}>◷　Activity history <span className="nav-count">{activity.length}</span></button>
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
            <p className="intro">Tell VoicePilot what you want to accomplish. Review the plan before it takes action.</p>
            <div className="composer">
              <textarea value={task} onChange={e => setTask(e.target.value)} onKeyDown={e => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); submit(); } }} placeholder="Describe a task… e.g. Open my notes and create a project checklist" aria-label="Describe a task"/>
              <footer><small>↵ Save locally · Shift + ↵ New line</small><div><button disabled title="Voice input will be enabled in a later phase">◉ Voice</button><button className="send" disabled={!task.trim()} onClick={submit}>Save task　↗</button></div></footer>
            </div>
            {notice && <p className="notice" role="status">{notice}</p>}
            <p className="trust">⌑　Tasks are stored on this device only. No system action runs in this MVP.</p>
            <div className="sectiontitle"><div><small>GETTING STARTED</small><h2>Built to work with you</h2></div><label>MVP FOUNDATION</label></div>
            <div className="cards">
              <article><i>⌘</i><h3>Natural language</h3><p>Describe an outcome in plain language instead of memorizing commands.</p><small>INTERFACE READY</small></article>
              <article><i>◈</i><h3>Local-first AI</h3><p>Local model support is planned so supported tasks can work without cloud access.</p><small>IN DEVELOPMENT</small></article>
              <article><i>⬡</i><h3>You stay in control</h3><p>Review proposed steps, approve sensitive actions, or stop execution at any time.</p><small>SAFETY BASELINE</small></article>
            </div>
          </div>
        ) : (
          <div className="content">
            <small className="muted">YOUR WORKSPACE</small>
            <div className="history-heading"><div><h1>Activity history</h1><p className="intro">Tasks saved locally on this device. No tasks have been executed.</p></div>{activity.length > 0 && <button className="clear-history" onClick={clearHistory}>Clear history</button>}</div>
            {activity.length === 0 ? <div className="history empty-history"><b>No saved tasks yet</b><p>Tasks you save from Assistant will appear here.</p><button onClick={() => setTab("assistant")}>Create a task</button></div> :
              <div className="activity-list">{activity.map((item) => <article className="activity-item" key={item.id}><div><b>{item.task}</b><p>{new Date(item.createdAt).toLocaleString()} · Saved on this device</p></div><span>Saved locally</span></article>)}</div>}
          </div>
        )}
      </section>
    </main>
  );
}
