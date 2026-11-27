import { invoke } from "@tauri-apps/api/core";

export interface SystemBaseline {
  productName: string;
  pronunciation: string;
  version: string;
  os: string;
  arch: string;
  dataDir: string;
  logDir: string;
}

export interface ModuleBoundaryStatus {
  name: string;
  phase: string;
  ready: boolean;
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function getSystemBaseline(): Promise<SystemBaseline> {
  return invoke<SystemBaseline>("get_system_baseline");
}

export async function listModuleBoundaries(): Promise<ModuleBoundaryStatus[]> {
  return invoke<ModuleBoundaryStatus[]>("list_module_boundaries");
}
