import { useCallback, useEffect, useState } from "react";
import {
  installTemurinRuntime,
  listJavaRuntimes,
  onJavaInstallProgress,
  removeManagedJavaRuntime,
  resolveJavaForMinecraft,
  setDefaultJavaRuntime,
  type JavaInstallProgress,
  type JavaInventory,
  type JavaRuntimeEntry,
  type MinecraftJavaCompatibilityReport,
} from "../../api/java";

const TEMURIN_LTS_TARGETS = [
  { major: 21, label: "Java 21 (MC 1.20.5+)" },
  { major: 17, label: "Java 17 (MC 1.18–1.20.4)" },
  { major: 8, label: "Java 8 (MC <=1.16.5)" },
];

export function JavaManagerPanel() {
  const [inventory, setInventory] = useState<JavaInventory | null>(null);
  const [loading, setLoading] = useState(true);
  const [selectedMajor, setSelectedMajor] = useState<number>(21);
  const [installing, setInstalling] = useState(false);
  const [progress, setProgress] = useState<JavaInstallProgress | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [mcVersion, setMcVersion] = useState("1.21.4");
  const [compatReport, setCompatReport] = useState<MinecraftJavaCompatibilityReport | null>(null);

  const refresh = useCallback(async () => {
    setLoading(true);
    setError(null);
    setCompatReport(null);
    try {
      const inv = await listJavaRuntimes();
      setInventory(inv);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
    let unlisten: (() => void) | undefined;
    void onJavaInstallProgress((p) => setProgress(p)).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, [refresh]);

  async function handleInstall() {
    setInstalling(true);
    setError(null);
    setProgress(null);
    try {
      await installTemurinRuntime(selectedMajor);
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setInstalling(false);
    }
  }

  async function handleSelectDefault(runtimeId: string) {
    setError(null);
    try {
      const inv = await setDefaultJavaRuntime(runtimeId);
      setInventory(inv);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleRemoveManaged(runtimeId: string) {
    setError(null);
    try {
      await removeManagedJavaRuntime(runtimeId);
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleCheckCompat() {
    setError(null);
    try {
      const report = await resolveJavaForMinecraft(mcVersion);
      setCompatReport(report);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  const pct =
    progress && progress.totalBytes > 0
      ? Math.min(100, Math.round((progress.downloadedBytes / progress.totalBytes) * 100))
      : 0;

  return (
    <section className="panel">
      <div className="panel-header">
        <h2>Java Runtime Manager</h2>
        <button className="btn" onClick={() => void refresh()} disabled={loading || installing}>
          {loading ? "Scanning..." : "Rescan"}
        </button>
      </div>

      {error && <div className="error-box">{error}</div>}

      <div className="controls-row">
        <select
          className="select"
          value={selectedMajor}
          onChange={(e) => setSelectedMajor(Number(e.target.value))}
          disabled={installing}
        >
          {TEMURIN_LTS_TARGETS.map((t) => (
            <option key={t.major} value={t.major}>
              Temurin {t.label}
            </option>
          ))}
        </select>
        <button className="btn btn-primary" onClick={() => void handleInstall()} disabled={installing}>
          {installing ? "Installing..." : "Install Managed Temurin"}
        </button>
      </div>

      {progress && (
        <div className="progress-box">
          <div className="progress-meta">
            <span>{progress.message}</span>
            <span>{progress.totalBytes > 0 ? `${pct}%` : progress.stage}</span>
          </div>
          <div className="progress-track">
            <div className="progress-fill" style={{ width: `${pct}%` }} />
          </div>
        </div>
      )}

      <div className="controls-row">
        <input
          className="input"
          value={mcVersion}
          onChange={(e) => setMcVersion(e.target.value)}
          placeholder="Minecraft version (e.g. 1.21.4)"
        />
        <button className="btn" onClick={() => void handleCheckCompat()}>
          Check MC Compatibility
        </button>
      </div>

      {compatReport && (
        <div className="compat-box">
          <strong>
            MC {compatReport.resolution.minecraftVersion} → Recommended Java{" "}
            {compatReport.resolution.recommendedJavaMajor}
          </strong>
          <p>{compatReport.resolution.rationale}</p>
          <p>
            Compatible installed runtimes:{" "}
            {compatReport.compatibleRuntimes.length > 0
              ? compatReport.compatibleRuntimes.map((r) => `${r.vendor} ${r.fullVersion}`).join(", ")
              : "None installed yet"}
          </p>
        </div>
      )}

      {inventory && (
        <>
          <RuntimeList
            title="X0U Managed Runtimes"
            runtimes={inventory.managed}
            defaultRuntimeId={inventory.defaultRuntimeId}
            onSetDefault={handleSelectDefault}
            onRemove={handleRemoveManaged}
          />
          <RuntimeList
            title="Detected System Runtimes (Read-Only)"
            runtimes={inventory.detected}
            defaultRuntimeId={inventory.defaultRuntimeId}
            onSetDefault={handleSelectDefault}
          />
        </>
      )}
    </section>
  );
}

function RuntimeList({
  title,
  runtimes,
  defaultRuntimeId,
  onSetDefault,
  onRemove,
}: {
  title: string;
  runtimes: JavaRuntimeEntry[];
  defaultRuntimeId: string | null;
  onSetDefault: (id: string) => Promise<void>;
  onRemove?: (id: string) => Promise<void>;
}) {
  return (
    <div className="runtime-group">
      <h3>{title}</h3>
      {runtimes.length === 0 ? (
        <p className="muted">No runtimes found.</p>
      ) : (
        <ul className="runtime-list">
          {runtimes.map((rt) => {
            const isDefault = rt.id === defaultRuntimeId;
            return (
              <li key={rt.id} className="runtime-item">
                <div>
                  <div className="runtime-title">
                    <strong>
                      {rt.vendor} {rt.fullVersion}
                    </strong>{" "}
                    <span className="pill">{rt.architecture}</span>{" "}
                    <span className={`pill status-${rt.verificationStatus}`}>
                      {rt.verificationStatus}
                    </span>
                    {isDefault && <span className="pill pill-default">Default</span>}
                  </div>
                  <div className="runtime-path">
                    <code>{rt.executablePath}</code>
                  </div>
                  {rt.errorReason && <div className="runtime-err">{rt.errorReason}</div>}
                </div>
                <div className="runtime-actions">
                  {!isDefault && rt.verificationStatus === "verified" && (
                    <button className="btn" onClick={() => void onSetDefault(rt.id)}>
                      Set Default
                    </button>
                  )}
                  {onRemove && (
                    <button className="btn btn-danger" onClick={() => void onRemove(rt.id)}>
                      Remove
                    </button>
                  )}
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
