export type SourceOrigin =
  | { kind: "local"; path: string }
  | { kind: "youtube"; url: string; video_id: string };

export interface FormatInfo {
  format_id: string;
  label: string;
  ext: string;
  height: number | null;
  fps: number | null;
  filesize: number | null;
}

/** Mirrors `video::VideoSource` in Rust. */
export interface VideoSource {
  id: string;
  origin: SourceOrigin;
  title: string;
  duration_secs: number | null;
  width: number | null;
  height: number | null;
  fps: number | null;
  codec: string | null;
  filesize_bytes: number | null;
  thumbnail: string | null;
  formats: FormatInfo[];
}

export interface FrameOptions {
  interval_secs?: number;
  max_frames?: number;
  max_width?: number;
  dedupe_distance?: number;
  start_secs?: number | null;
}

export interface ExtractedFrame {
  index: number;
  timestamp_secs: number;
  path: string;
}

export interface Extraction {
  frames: ExtractedFrame[];
  output_dir: string;
  candidates: number;
  interval_secs: number;
  mode: string;
}

export interface Progress {
  stage: "extracting" | "analyzing" | "merging" | "done" | string;
  current: number;
  total: number;
  message: string;
}

export interface CodeBlock {
  language: string;
  code: string;
  first_frame: number;
  occurrences: number;
}

export interface MergedCode {
  blocks: CodeBlock[];
  markdown: string;
  notes: string[];
}

export interface FrameAnalysis {
  index: number;
  timestamp_secs: number;
  path: string;
  ocr_text: string | null;
  description: string | null;
}

export interface PipelineReport {
  source_id: string;
  frames: FrameAnalysis[];
  code: MergedCode;
  ocr_engine: string | null;
  llm_model: string | null;
  warnings: string[];
  elapsed_ms: number;
  extraction_mode: string;
}

export interface Capabilities {
  ffmpeg: boolean;
  ffprobe: boolean;
  yt_dlp: boolean;
  yt_dlp_path: string | null;
  tesseract: boolean;
  /** The Ollama server answered. */
  ollama: boolean;
  /** An `ollama` executable exists, even if the server is stopped. */
  ollama_installed: boolean;
  ollama_url: string;
  ollama_model: string;
  ollama_models: string[];
  ollama_model_ready: boolean;
  managed_bin_dir: string;
}

export type SetupTool = "ffmpeg" | "yt-dlp" | "tesseract" | "ollama";

export interface SetupProgress {
  tool: string;
  stage: string;
  message: string;
  percent: number | null;
}

export interface AppErrorShape {
  kind: string;
  message: string;
}
