import { useEffect, useState } from "react";
import {
  getSystemBaseline,
  isTauriRuntime,
  listModuleBoundaries,
  type ModuleBoundaryStatus,
  type SystemBaseline,
} from "./api/launcher";
import { JavaManagerPanel } from "./features/java/JavaManagerPanel";
import { InstanceManagerPanel } from "./features/instances/InstanceManagerPanel";
import { SettingsPanel } from "./features/settings/SettingsPanel";

export function App() {
  const [baseline, setBaseline] = useState<SystemBaseline | null>(null);
  const [modules, setModules] = useState<ModuleBoundaryStatus[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!isTauriRuntime()) {
      setError("Running in browser preview mode (Tauri IPC unavailable).");
      return;
    }

    Promise.all([getSystemBaseline(), listModuleBoundaries()])
      .then(([sys, mods]) => {
        setBaseline(sys);
        setModules(mods);
      })
      .catch((err: unknown) => {
        setError(err instanceof Error ? err.message : String(err));
      });
  }, []);

  return (
    <main className="shell">
      <header className="header">
        <div>
          <h1>X0U <span className="pronunciation">(OXO)</span></h1>
          <p className="subtitle">Minecraft Java Ecosystem Launcher — Phase 0 Baseline</p>
        </div>
        <span className="badge">v0.1.0-alpha.0</span>
      </header>

      {error && <section className="notice">{error}</section>}

      {baseline && (
        <section className="panel">
          <h2>Runtime Baseline</h2>
          <dl className="kv">
            <dt>Platform</dt>
            <dd>{baseline.os} ({baseline.arch})</dd>
            <dt>Data Directory</dt>
            <dd><code>{baseline.dataDir}</code></dd>
            <dt>Log Directory</dt>
            <dd><code>{baseline.logDir}</code></dd>
          </dl>
        </section>
      )}

      {isTauriRuntime() && (
        <>
          <InstanceManagerPanel />
          <JavaManagerPanel />
          <SettingsPanel />
        </>
      )}

      {modules.length > 0 && (
        <section className="panel">
          <h2>Module Boundaries</h2>
          <ul className="module-list">
            {modules.map((m) => (
              <li key={m.name}>
                <span className="module-name">{m.name}</span>
                <span className="module-phase">{m.phase}</span>
              </li>
            ))}
          </ul>
        </section>
      )}
    </main>
  );
}

export default App;
