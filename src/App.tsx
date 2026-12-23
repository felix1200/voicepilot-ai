import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Tab = "assistant" | "history";
type RuntimeStatus = {
  appVersion: string;
  mode: string;
  executionEnabled: boolean;
  safetyPolicy: string;
};

export default function App() {
  const [tab, setTab] = useState<Tab>("assistant");
  const [task, setTask] = useState("");
  const [notice, setNotice] = useState("");
  const [runtimeLabel, setRuntimeLabel] = useState("Checking desktop runtime…");

  useEffect(() => {
    invoke<RuntimeStatus>("get_runtime_status")
      .then((status) => setRuntimeLabel(`Desktop runtime · v${status.appVersion} · ${status.mode}`))
      .catch(() => setRuntimeLabel("Browser preview · desktop runtime unavailable"));
  }, []);

  function submit() {
    if (task.trim()) {
      setNotice("Task planning is not connected yet. Nothing was sent or executed.");
    }
  }

  return (
    <main className="shell">
      <aside className="sidebar">
        <div className="brand"><div className="logo">V</div><div><b>VoicePilot</b><small>AI DESKTOP AGENT</small></div></div>
        <label>WORKSPACE</label>
        <button className={tab === "assistant" ? "nav active" : "nav"} onClick={() => setTab("assistant")}>✳　Assistant</button>
        <button className={tab === "history" ? "nav active" : "nav"} onClick={() => setTab("history")}>◷　Activity history</button>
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
              <footer><small>↵ Send · Shift + ↵ New line</small><div><button disabled title="Voice input will be enabled in a later phase">◉ Voice</button><button className="send" disabled={!task.trim()} onClick={submit}>Send request　↗</button></div></footer>
            </div>
            {notice && <p className="notice" role="status">{notice}</p>}
            <p className="trust">⌑　Nothing runs without the local safety layer. Consequential actions will ask for your approval.</p>
            <div className="sectiontitle"><div><small>GETTING STARTED</small><h2>Built to work with you</h2></div><label>MVP FOUNDATION</label></div>
            <div className="cards">
              <article><i>⌘</i><h3>Natural language</h3><p>Describe an outcome in plain language instead of memorizing commands.</p><small>INTERFACE READY</small></article>
              <article><i>◈</i><h3>Local-first AI</h3><p>Local model support is planned so supported tasks can work without cloud access.</p><small>IN DEVELOPMENT</small></article>
              <article><i>⬡</i><h3>You stay in control</h3><p>Review proposed steps, approve sensitive actions, or stop execution at any time.</p><small>SAFETY BASELINE</small></article>
            </div>
          </div>
        ) : (
          <div className="content"><small className="muted">YOUR WORKSPACE</small><h1>Activity history</h1><p className="intro">A transparent record of agent activity will appear here.</p><div className="history"><b>✓　Desktop agent initialized</b><p>The interface is ready. Automation is not enabled yet.</p><hr/><b>!　Safety layer</b><p>All system actions remain disabled until policy checks are implemented.</p></div></div>
        )}
      </section>
    </main>
  );
}
