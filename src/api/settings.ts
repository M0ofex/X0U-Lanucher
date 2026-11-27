import { invoke } from "@tauri-apps/api/core";

export interface LauncherSettings {
  schemaVersion: number;
  maxConcurrentDownloads: number;
  defaultMemoryMb: number;
  includeSnapshots: boolean;
}

export async function getSettings(): Promise<LauncherSettings> {
  return invoke<LauncherSettings>("get_settings");
}

export async function updateSettings(settings: LauncherSettings): Promise<LauncherSettings> {
  return invoke<LauncherSettings>("update_settings", { settings });
}
