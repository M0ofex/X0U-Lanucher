import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type RuntimeSource = "detected" | "managed";
export type VerificationStatus = "verified" | "invalid" | "unverified";

export interface JavaRuntimeEntry {
  id: string;
  vendor: string;
  fullVersion: string;
  majorVersion: number;
  architecture: string;
  installPath: string;
  executablePath: string;
  source: RuntimeSource;
  verificationStatus: VerificationStatus;
  errorReason?: string | null;
}

export interface JavaInventory {
  detected: JavaRuntimeEntry[];
  managed: JavaRuntimeEntry[];
  defaultRuntimeId: string | null;
}

export interface JavaInstallProgress {
  majorVersion: number;
  stage: string;
  downloadedBytes: number;
  totalBytes: number;
  message: string;
}

export interface CompatibilityResolution {
  minecraftVersion: string;
  recommendedJavaMajor: number;
  minJavaMajor: number;
  maxJavaMajor: number | null;
  rationale: string;
}

export interface MinecraftJavaCompatibilityReport {
  resolution: CompatibilityResolution;
  compatibleRuntimes: JavaRuntimeEntry[];
}

export async function listJavaRuntimes(): Promise<JavaInventory> {
  return invoke<JavaInventory>("list_java_runtimes");
}

export async function installTemurinRuntime(majorVersion: number): Promise<JavaRuntimeEntry> {
  return invoke<JavaRuntimeEntry>("install_temurin_runtime", { majorVersion });
}

export async function setDefaultJavaRuntime(runtimeId: string): Promise<JavaInventory> {
  return invoke<JavaInventory>("set_default_java_runtime", { runtimeId });
}

export async function removeManagedJavaRuntime(runtimeId: string): Promise<void> {
  return invoke<void>("remove_managed_java_runtime", { runtimeId });
}

export async function resolveJavaForMinecraft(
  mcVersion: string
): Promise<MinecraftJavaCompatibilityReport> {
  return invoke<MinecraftJavaCompatibilityReport>("resolve_java_for_minecraft", { mcVersion });
}

export async function onJavaInstallProgress(
  handler: (progress: JavaInstallProgress) => void
): Promise<UnlistenFn> {
  return listen<JavaInstallProgress>("x0u://java-install-progress", (event) => {
    handler(event.payload);
  });
}
