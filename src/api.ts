import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AppErrorShape,
  Capabilities,
  FrameOptions,
  PipelineReport,
  Progress,
  SetupProgress,
  SetupTool,
  VideoSource,
} from "./types";

export const VIDEO_EXTENSIONS = ["mp4", "mkv", "mov", "webm", "m4v", "avi"];

export function getCapabilities(): Promise<Capabilities> {
  return invoke<Capabilities>("capabilities");
}

export function probeVideoUrl(url: string): Promise<VideoSource> {
  return invoke<VideoSource>("probe_video_url", { url });
}

export function probeLocalVideo(path: string): Promise<VideoSource> {
  return invoke<VideoSource>("probe_local_video", { path });
}

export function runPipeline(
  source: VideoSource,
  options?: { frames?: FrameOptions; use_llm?: boolean },
): Promise<PipelineReport> {
  return invoke<PipelineReport>("run_pipeline", { source, options });
}

export function onPipelineProgress(handler: (progress: Progress) => void) {
  return listen<Progress>("pipeline://progress", (event) => handler(event.payload));
}

export function installTool(tool: SetupTool): Promise<Capabilities> {
  return invoke<Capabilities>("install_tool", { tool });
}

export function startOllama(): Promise<Capabilities> {
  return invoke<Capabilities>("start_ollama");
}

export function setOllamaModel(model: string): Promise<Capabilities> {
  return invoke<Capabilities>("set_ollama_model", { model });
}

export function pullOllamaModel(model: string): Promise<Capabilities> {
  return invoke<Capabilities>("pull_ollama_model", { model });
}

export function openExternal(url: string): Promise<void> {
  return invoke<void>("open_external", { url });
}

export function onSetupProgress(handler: (progress: SetupProgress) => void) {
  return listen<SetupProgress>("setup://progress", (event) => handler(event.payload));
}

export async function pickLocalVideo(): Promise<string | null> {
  const selected = await open({
    multiple: false,
    directory: false,
    title: "Select a tutorial video",
    filters: [{ name: "Video", extensions: VIDEO_EXTENSIONS }],
  });
  return typeof selected === "string" ? selected : null;
}

/** Local file path -> URL the webview is allowed to load via the asset protocol. */
export function assetUrl(path: string): string {
  if (!path) return "";
  if (/^(https?:|data:|blob:)/.test(path)) return path;
  return convertFileSrc(path);
}

export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error && typeof error === "object" && "message" in error) {
    return String((error as AppErrorShape).message);
  }
  return "Something went wrong.";
}

/** Loose client-side check; the Rust side is the source of truth. */
export function looksLikeYouTubeUrl(value: string): boolean {
  try {
    const url = new URL(value.trim());
    const host = url.hostname.replace(/^www\./, "").toLowerCase();
    return host === "youtu.be" || host === "youtube.com" || host.endsWith(".youtube.com");
  } catch {
    return false;
  }
}
