import { useEffect, useState } from "react";
import { getSettings, updateSettings, type LauncherSettings } from "../../api/settings";

export function SettingsPanel() {
  const [settings, setSettings] = useState<LauncherSettings | null>(null);
  const [saving, setSaving] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void getSettings()
      .then(setSettings)
      .catch((err) => setError(err instanceof Error ? err.message : String(err)));
  }, []);

  async function handleSave() {
    if (!settings) return;
    setSaving(true);
    setError(null);
    setStatus(null);
    try {
      const saved = await updateSettings(settings);
      setSettings(saved);
      setStatus("Settings saved.");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <section className="panel">
      <div className="panel-header">
        <h2>Settings & Configuration</h2>
        <button className="btn btn-primary" onClick={() => void handleSave()} disabled={!settings || saving}>
          {saving ? "Saving..." : "Save Settings"}
        </button>
      </div>

      {error && <div className="error-box">{error}</div>}
      {status && <div className="compat-box">{status}</div>}

      {settings && (
        <div className="controls-row">
          <label className="field">
            <span>Max Concurrent Downloads (1–16)</span>
            <input
              className="input"
              type="number"
              min={1}
              max={16}
              value={settings.maxConcurrentDownloads}
              onChange={(e) =>
                setSettings({ ...settings, maxConcurrentDownloads: Number(e.target.value) })
              }
            />
          </label>
          <label className="field">
            <span>Default Memory (MB)</span>
            <input
              className="input"
              type="number"
              min={512}
              step={256}
              value={settings.defaultMemoryMb}
              onChange={(e) =>
                setSettings({ ...settings, defaultMemoryMb: Number(e.target.value) })
              }
            />
          </label>
          <label className="checkbox-field">
            <input
              type="checkbox"
              checked={settings.includeSnapshots}
              onChange={(e) => setSettings({ ...settings, includeSnapshots: e.target.checked })}
            />
            <span>Show Mojang Snapshots</span>
          </label>
        </div>
      )}
    </section>
  );
}
