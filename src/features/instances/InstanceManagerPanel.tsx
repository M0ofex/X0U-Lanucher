import { useCallback, useEffect, useState } from "react";
import {
  createInstance,
  deleteInstance,
  listInstances,
  listMojangVersions,
  onDownloadProgress,
  onInstanceState,
  prepareInstance,
  type DownloadProgressEvent,
  type InstanceRecord,
  type ManifestVersionEntry,
} from "../../api/instances";

export function InstanceManagerPanel() {
  const [instances, setInstances] = useState<InstanceRecord[]>([]);
  const [versions, setVersions] = useState<ManifestVersionEntry[]>([]);
  const [name, setName] = useState("Vanilla Survival");
  const [selectedVersion, setSelectedVersion] = useState("1.21.4");
  const [busyId, setBusyId] = useState<string | null>(null);
  const [progress, setProgress] = useState<DownloadProgressEvent | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refreshInstances = useCallback(async () => {
    try {
      const list = await listInstances();
      setInstances(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    void refreshInstances();
    void listMojangVersions(false)
      .then((vers) => {
        setVersions(vers.slice(0, 40));
        if (vers.length > 0) {
          setSelectedVersion(vers[0].id);
        }
      })
      .catch((err) => setError(err instanceof Error ? err.message : String(err)));

    let unlistenProg: (() => void) | undefined;
    let unlistenState: (() => void) | undefined;

    void onDownloadProgress((ev) => setProgress(ev)).then((fn) => {
      unlistenProg = fn;
    });
    void onInstanceState((ev) => {
      setInstances((prev) =>
        prev.map((inst) =>
          inst.id === ev.instanceId
            ? { ...inst, state: ev.state, lastError: ev.lastError }
            : inst
        )
      );
    }).then((fn) => {
      unlistenState = fn;
    });

    return () => {
      if (unlistenProg) unlistenProg();
      if (unlistenState) unlistenState();
    };
  }, [refreshInstances]);

  async function handleCreate() {
    setError(null);
    try {
      await createInstance(name, selectedVersion);
      await refreshInstances();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handlePrepare(id: string) {
    setBusyId(id);
    setError(null);
    setProgress(null);
    try {
      await prepareInstance(id);
      await refreshInstances();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      await refreshInstances();
    } finally {
      setBusyId(null);
    }
  }

  async function handleDelete(id: string) {
    setError(null);
    try {
      await deleteInstance(id);
      await refreshInstances();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  const pct =
    progress && progress.filesTotal > 0
      ? Math.min(100, Math.round((progress.filesDone / progress.filesTotal) * 100))
      : 0;

  return (
    <section className="panel">
      <div className="panel-header">
        <h2>Minecraft Instance Manager</h2>
        <button className="btn" onClick={() => void refreshInstances()}>
          Refresh
        </button>
      </div>

      {error && <div className="error-box">{error}</div>}

      <div className="controls-row">
        <input
          className="input"
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="Instance name"
        />
        <select
          className="select"
          value={selectedVersion}
          onChange={(e) => setSelectedVersion(e.target.value)}
        >
          {versions.length === 0 ? (
            <option value={selectedVersion}>{selectedVersion}</option>
          ) : (
            versions.map((v) => (
              <option key={v.id} value={v.id}>
                {v.id} ({v.type})
              </option>
            ))
          )}
        </select>
        <button className="btn btn-primary" onClick={() => void handleCreate()}>
          Create Instance
        </button>
      </div>

      {progress && (
        <div className="progress-box">
          <div className="progress-meta">
            <span>{progress.message}</span>
            <span>
              {progress.filesTotal > 0
                ? `${progress.filesDone}/${progress.filesTotal} (${pct}%)`
                : progress.stage}
            </span>
          </div>
          <div className="progress-track">
            <div className="progress-fill" style={{ width: `${pct}%` }} />
          </div>
        </div>
      )}

      {instances.length === 0 ? (
        <p className="muted">No instances created yet.</p>
      ) : (
        <ul className="runtime-list">
          {instances.map((inst) => (
            <li key={inst.id} className="runtime-item">
              <div>
                <div className="runtime-title">
                  <strong>{inst.name}</strong>
                  <span className="pill">MC {inst.minecraftVersion}</span>
                  <span className="pill">{inst.modLoader}</span>
                  <span className={`pill status-${inst.state === "prepared" ? "verified" : inst.state === "failed" ? "invalid" : "default"}`}>
                    {inst.state}
                  </span>
                </div>
                <div className="runtime-path">
                  <code>{inst.instanceDir}</code>
                </div>
                {inst.lastError && <div className="runtime-err">{inst.lastError}</div>}
              </div>
              <div className="runtime-actions">
                <button
                  className="btn btn-primary"
                  onClick={() => void handlePrepare(inst.id)}
                  disabled={busyId !== null}
                >
                  {busyId === inst.id ? "Preparing..." : inst.state === "prepared" ? "Re-verify" : "Download & Verify"}
                </button>
                <button
                  className="btn btn-danger"
                  onClick={() => void handleDelete(inst.id)}
                  disabled={busyId === inst.id}
                >
                  Delete
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
