import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./App.css";

type Status =
  | { kind: "idle" }
  | { kind: "loading" }
  | { kind: "done"; value: string }
  | { kind: "error"; message: string };

/**
 * TASK 001b shell proof: one button, one application command (`ping`),
 * explicit idle/loading/done/error states. Real library screens come
 * with the reader milestone; the shell only ever talks to the backend
 * through typed application commands (handbook section 9).
 */
function App() {
  const [status, setStatus] = useState<Status>({ kind: "idle" });

  async function ping() {
    setStatus({ kind: "loading" });
    try {
      const value = await invoke<string>("ping");
      setStatus({ kind: "done", value });
    } catch (error) {
      setStatus({ kind: "error", message: String(error) });
    }
  }

  return (
    <main className="container">
      <h1>P2P Academic &amp; Book Commons</h1>
      <p>Local-first library — desktop shell (Milestone 0).</p>
      <button type="button" onClick={ping} disabled={status.kind === "loading"}>
        {status.kind === "loading" ? "Pinging…" : "Ping the application layer"}
      </button>
      {status.kind === "done" && (
        <p role="status">Application layer answered: {status.value}</p>
      )}
      {status.kind === "error" && (
        <p role="alert">Command failed: {status.message}</p>
      )}
    </main>
  );
}

export default App;
