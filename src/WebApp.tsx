import { useEffect, useMemo, useRef, useState } from "react";
import { createWorker } from "tesseract.js";

type WebTask = { id: string; text: string; createdAt: number; done: boolean };
const STORAGE_KEY = "voicepilot.web.tasks.v1";

function loadTasks(): WebTask[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "[]");
    if (!Array.isArray(value)) return [];
    return value.filter((item): item is WebTask =>
      !!item && typeof item.id === "string" && typeof item.text === "string" &&
      typeof item.createdAt === "number" && typeof item.done === "boolean",
    ).slice(0, 200);
  } catch { return []; }
}

export default function WebApp() {
  const [tasks, setTasks] = useState<WebTask[]>(loadTasks);
  const [draft, setDraft] = useState("");
  const [filter, setFilter] = useState<"all" | "open" | "done">("all");
  const [notice, setNotice] = useState("");
  const [ocrFile, setOcrFile] = useState<File | null>(null);
  const [ocrText, setOcrText] = useState("");
  const [ocrBusy, setOcrBusy] = useState(false);
  const [ocrProgress, setOcrProgress] = useState(0);
  const [ocrLanguage, setOcrLanguage] = useState<"eng" | "chi_sim" | "eng+chi_sim">("eng+chi_sim");
  const [installPrompt, setInstallPrompt] = useState<Event | null>(null);
  const importInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    try { localStorage.setItem(STORAGE_KEY, JSON.stringify(tasks)); }
    catch { setNotice("Browser storage is unavailable or full. Export or remove some tasks."); }
  }, [tasks]);

  useEffect(() => {
    const handler = (event: Event) => { event.preventDefault(); setInstallPrompt(event); };
    window.addEventListener("beforeinstallprompt", handler);
    return () => window.removeEventListener("beforeinstallprompt", handler);
  }, []);

  const visibleTasks = useMemo(() => tasks.filter((task) =>
    filter === "all" || (filter === "open" ? !task.done : task.done)
  ), [tasks, filter]);

  function addTask() {
    const text = draft.trim();
    if (!text) return;
    setTasks((current) => [{ id: crypto.randomUUID?.() ?? String(Date.now()), text, createdAt: Date.now(), done: false }, ...current].slice(0, 200));
    setDraft("");
    setNotice("Saved in this browser on this device. It has not been uploaded or executed.");
  }

  function toggleTask(id: string) {
    setTasks((current) => current.map((task) => task.id === id ? { ...task, done: !task.done } : task));
  }

  function exportTasks() {
    const payload = JSON.stringify({ schemaVersion: 1, exportedAt: new Date().toISOString(), tasks }, null, 2);
    const url = URL.createObjectURL(new Blob([payload], { type: "application/json" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = `voicepilot-tasks-${new Date().toISOString().slice(0, 10)}.json`;
    document.body.appendChild(link);
    link.click();
    link.remove();
    URL.revokeObjectURL(url);
    setNotice(`Exported ${tasks.length} task${tasks.length === 1 ? "" : "s"} to a JSON backup.`);
  }

  async function importTasks(file: File) {
    try {
      if (file.size > 2 * 1024 * 1024) throw new Error("Backup file is too large (maximum 2 MB).");
      const parsed: unknown = JSON.parse(await file.text());
      const records = Array.isArray(parsed)
        ? parsed
        : parsed && typeof parsed === "object" && "tasks" in parsed
          ? (parsed as { tasks: unknown }).tasks
          : null;
      if (!Array.isArray(records)) throw new Error("This is not a VoicePilot task backup.");
      if (records.length > 2000) throw new Error("Backup contains too many records (maximum 2,000).");
      const imported: WebTask[] = records
        .filter((item): item is Record<string, unknown> =>
          !!item && typeof item === "object" &&
          typeof (item as Record<string, unknown>).text === "string" &&
          ((item as Record<string, unknown>).text as string).trim().length > 0 &&
          ((item as Record<string, unknown>).text as string).length <= 5000
        )
        .map((item) => ({
          id: typeof item.id === "string" ? item.id : (crypto.randomUUID?.() ?? String(Date.now())),
          text: (item.text as string).trim(),
          createdAt: typeof item.createdAt === "number" && Number.isFinite(item.createdAt) ? item.createdAt : Date.now(),
          done: item.done === true,
        }));
      if (!imported.length) throw new Error("No valid tasks were found in this backup.");
      const cappedImported = imported.sort((a, b) => b.createdAt - a.createdAt).slice(0, 200);
      setTasks((current) => {
        const byId = new Map(current.map((task) => [task.id, task]));
        cappedImported.forEach((task) => byId.set(task.id, task));
        return Array.from(byId.values()).sort((a, b) => b.createdAt - a.createdAt).slice(0, 200);
      });
      setNotice(`Imported ${cappedImported.length} task${cappedImported.length === 1 ? "" : "s"}. Your browser keeps the data locally.`);
    } catch (error) {
      setNotice(`Import failed: ${String(error)}`);
    } finally {
      if (importInputRef.current) importInputRef.current.value = "";
    }
  }

  async function runOcr() {
    if (!ocrFile || ocrBusy) return;
    if (!ocrFile.type.startsWith("image/")) { setNotice("Please select an image file."); return; }
    if (ocrFile.size > 15 * 1024 * 1024) { setNotice("Image is too large. Maximum size is 15 MB."); return; }
    setOcrBusy(true); setOcrText(""); setOcrProgress(0); setNotice("");
    let worker: Awaited<ReturnType<typeof createWorker>> | null = null;
    try {
      worker = await createWorker(ocrLanguage, 1, { logger: (message) => {
        if (message.status === "recognizing text") setOcrProgress(Math.round(message.progress * 100));
      }});
      const result = await worker.recognize(ocrFile);
      const text = result.data.text.trim();
      if (!text) throw new Error("No readable text found. Try a sharper image.");
      setOcrText(text); setOcrProgress(100);
      setNotice("OCR completed in your browser. The image was not uploaded.");
    } catch (error) { setNotice("OCR failed: " + String(error)); }
    finally { if (worker) await worker.terminate(); setOcrBusy(false); }
  }

  async function installApp() {
    const prompt = installPrompt as (Event & { prompt?: () => Promise<void> }) | null;
    if (prompt?.prompt) {
      await prompt.prompt();
      setInstallPrompt(null);
    } else {
      setNotice("To install: open your browser menu and choose Install VoicePilot AI or Add to Home screen.");
    }
  }

  return (
    <div className="web-shell">
      <header className="web-topbar">
        <a className="web-brand" href="/" aria-label="VoicePilot AI home"><span className="web-logo">V</span><span><b>VoicePilot AI</b><small>YOUR WORK, IN YOUR CONTROL</small></span></a>
        <nav><a href="#workspace">Workspace</a><a href="#ocr">Image to text</a><a href="#privacy">Privacy</a></nav>
        <button className="web-install" onClick={() => void installApp()}>↓ Install app</button>
      </header>

      <main className="web-main">
        <section className="web-hero">
          <div className="web-eyebrow"><span/> WEB PREVIEW · LOCAL-FIRST</div>
          <h1>Think clearly.<br/><em>Get things done.</em></h1>
          <p>Capture tasks, organize your next steps, and extract text from images. Your browser workspace stays on this device.</p>
          <div className="web-hero-actions"><a className="web-primary" href="#workspace">Open workspace <span>↗</span></a><span className="web-status"><i/> Browser workspace ready</span></div>
        </section>

        <section className="web-feature-strip">
          <article><span>01</span><b>Task workspace</b><small>Capture and track your tasks locally.</small></article>
          <article><span>02</span><b>Image OCR</b><small>Extract English and Simplified Chinese text.</small></article>
          <article><span>03</span><b>Private by default</b><small>Your tasks and images stay in this browser.</small></article>
        </section>

        <section id="workspace" className="web-workspace">
          <div className="web-section-heading"><div><small>YOUR PERSONAL WORKSPACE</small><h2>What needs your attention?</h2><p>Write down a task. You can mark it complete or keep it for later.</p></div><span className="web-local-badge">● LOCAL STORAGE</span></div>
          <div className="web-task-composer">
            <textarea value={draft} onChange={(event) => setDraft(event.target.value)} onKeyDown={(event) => { if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); addTask(); } }} placeholder="Add a task or something you want to remember…" aria-label="New task"/>
            <div><small>Enter to save · Shift + Enter for a new line</small><button onClick={addTask} disabled={!draft.trim()}>Add task <span>↗</span></button></div>
          </div>
          <div className="web-task-toolbar"><div className="web-filters">
            <button className={filter === "all" ? "selected" : ""} onClick={() => setFilter("all")}>All <b>{tasks.length}</b></button>
            <button className={filter === "open" ? "selected" : ""} onClick={() => setFilter("open")}>Open <b>{tasks.filter((task) => !task.done).length}</b></button>
            <button className={filter === "done" ? "selected" : ""} onClick={() => setFilter("done")}>Completed <b>{tasks.filter((task) => task.done).length}</b></button>
          </div><div className="web-task-actions"><button className="web-text-button" onClick={exportTasks}>↓ Export</button><button className="web-text-button" onClick={() => importInputRef.current?.click()}>↑ Import</button><input ref={importInputRef} type="file" accept="application/json,.json" hidden onChange={(event) => { const file = event.target.files?.[0]; if (file) void importTasks(file); }}/><button className="web-text-button" onClick={() => { if (tasks.length && window.confirm("Clear all tasks saved in this browser?")) setTasks([]); }}>Clear all</button></div></div>
          <div className="web-task-list">
            {visibleTasks.length === 0 ? <div className="web-empty"><span>✳</span><b>{filter === "done" ? "Nothing completed yet" : "Your workspace is clear"}</b><p>Add a task above to get started.</p></div> :
              visibleTasks.map((task) => <article className={task.done ? "web-task done" : "web-task"} key={task.id}><button className="web-check" aria-label={task.done ? "Mark as open" : "Mark as completed"} onClick={() => toggleTask(task.id)}>{task.done ? "✓" : ""}</button><div><b>{task.text}</b><small>{new Date(task.createdAt).toLocaleString()}</small></div><button className="web-delete" aria-label="Delete task" onClick={() => setTasks((current) => current.filter((item) => item.id !== task.id))}>×</button></article>)
            }
          </div>
          <p className="web-storage-note">Tasks are stored in this browser only. They do not sync across devices and may be removed if you clear browser data.</p>
        </section>

        <section id="ocr" className="web-ocr">
          <div><small>IMAGE TO TEXT · ON-DEVICE OCR</small><h2>Turn an image into editable text.</h2><p>Select a screenshot or image. OCR runs in your browser using Tesseract.js; your image is not uploaded to a VoicePilot server.</p></div>
          <div className="web-ocr-controls"><label className="web-file">Choose image<input type="file" accept="image/png,image/jpeg,image/webp" onChange={(event) => { setOcrFile(event.target.files?.[0] ?? null); setOcrText(""); setNotice(""); }}/></label><select value={ocrLanguage} onChange={(event) => setOcrLanguage(event.target.value as typeof ocrLanguage)} aria-label="OCR language"><option value="eng+chi_sim">English + 简体中文</option><option value="eng">English</option><option value="chi_sim">简体中文</option></select><button onClick={() => void runOcr()} disabled={!ocrFile || ocrBusy}>{ocrBusy ? `Recognizing ${ocrProgress}%…` : "Extract text"}</button></div>
          {ocrFile && <p className="web-file-meta">{ocrFile.name} · {(ocrFile.size / 1024 / 1024).toFixed(2)} MB</p>}
          {ocrText && <div className="web-ocr-result"><textarea value={ocrText} onChange={(event) => setOcrText(event.target.value)} aria-label="Extracted text"/><div><small>{ocrText.length.toLocaleString()} characters</small><button onClick={() => void navigator.clipboard.writeText(ocrText).then(() => setNotice("Text copied to clipboard."))}>Copy text</button><button onClick={() => { setDraft((current) => current ? current + "\n" + ocrText : ocrText); setNotice("OCR text added to your task composer."); }}>Add to task</button></div></div>}
        </section>

        <section className="web-roadmap">
          <div><small>COMING NEXT</small><h2>One assistant.<br/>Two ways to work.</h2><p>We're building secure sign-in, cloud AI with a transparent free allowance, and a managed local AI engine for Windows.</p></div>
          <div className="web-roadmap-items"><article><span>01</span><div><b>Google + email sign-in</b><small>One account across browser and desktop.</small></div><i>IN DEVELOPMENT</i></article><article><span>02</span><div><b>Cloud AI assistant</b><small>Server-side AI with fair-use free credits.</small></div><i>IN DEVELOPMENT</i></article><article><span>03</span><div><b>Built-in Windows AI</b><small>Local model setup managed by VoicePilot.</small></div><i>IN DEVELOPMENT</i></article></div>
        </section>
      </main>

      <footer id="privacy" className="web-footer"><div className="web-brand"><span className="web-logo">V</span><span><b>VoicePilot AI</b><small>YOUR WORK, IN YOUR CONTROL</small></span></div><p>Web preview · Tasks and OCR stay in your browser. Cloud AI and account sync are not enabled yet.</p><span>© {new Date().getFullYear()} VoicePilot AI</span></footer>
      {notice && <div className="web-toast" role="status"><span>{notice}</span><button onClick={() => setNotice("")}>×</button></div>}
    </div>
  );
}
