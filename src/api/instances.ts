import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type InstanceLifecycleState =
  | "created"
  | "downloading"
  | "verifying"
  | "prepared"
  | "failed";

export interface ManifestVersionEntry {
  id: string;
  type: string;
  url: string;
  releaseTime: string;
  sha1: string;
}

export interface InstanceRecord {
  id: string;
  name: string;
  minecraftVersion: string;
  modLoader: "vanilla" | "fabric";
  javaRuntimeId: string | null;
  memoryMb: number;
  state: InstanceLifecycleState;
  lastError: string | null;
  createdAtEpochS: number;
  instanceDir: string;
  gameDir: string;
}

export interface DownloadProgressEvent {
  contextId: string;
  versionId: string;
  stage: string;
  filesDone: number;
  filesTotal: number;
  bytesDone: number;
  bytesTotal: number;
  message: string;
}

export interface InstanceStateEvent {
  instanceId: string;
  state: InstanceLifecycleState;
  lastError: string | null;
}

export async function listMojangVersions(
  includeSnapshots = false
): Promise<ManifestVersionEntry[]> {
  return invoke<ManifestVersionEntry[]>("list_mojang_versions", { includeSnapshots });
}

export async function listInstances(): Promise<InstanceRecord[]> {
  return invoke<InstanceRecord[]>("list_instances");
}

export async function createInstance(
  name: string,
  minecraftVersion: string,
  javaRuntimeId?: string | null,
  memoryMb?: number
): Promise<InstanceRecord> {
  return invoke<InstanceRecord>("create_instance", {
    name,
    minecraftVersion,
    javaRuntimeId: javaRuntimeId ?? null,
    memoryMb: memoryMb ?? null,
  });
}

export async function prepareInstance(instanceId: string): Promise<InstanceRecord> {
  return invoke<InstanceRecord>("prepare_instance", { instanceId });
}

export async function deleteInstance(instanceId: string): Promise<void> {
  return invoke<void>("delete_instance", { instanceId });
}

export async function onDownloadProgress(
  handler: (ev: DownloadProgressEvent) => void
): Promise<UnlistenFn> {
  return listen<DownloadProgressEvent>("x0u://download-progress", (e) => handler(e.payload));
}

export async function onInstanceState(
  handler: (ev: InstanceStateEvent) => void
): Promise<UnlistenFn> {
  return listen<InstanceStateEvent>("x0u://instance-state", (e) => handler(e.payload));
}
