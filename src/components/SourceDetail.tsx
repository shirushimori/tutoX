import { useState } from "react";
import { assetUrl } from "../api";
import { formatBytes, formatDuration, formatFps, formatResolution } from "../format";
import type { FrameOptions, PipelineReport, Progress, VideoSource } from "../types";
import { AnalysisPanel } from "./AnalysisPanel";
import { Icon, type IconName } from "./Icon";

type Density = "relaxed" | "balanced" | "dense";

const DENSITIES: Record<Density, { label: string; options: FrameOptions }> = {
  relaxed: { label: "Relaxed · every 4s, 24 frames max", options: { interval_secs: 4, max_frames: 24 } },
  balanced: { label: "Balanced · every 2s, 40 frames max", options: { interval_secs: 2, max_frames: 40 } },
  dense: { label: "Dense · every 1s, 60 frames max", options: { interval_secs: 1, max_frames: 60 } },
};

const STAGES: { key: string; label: string; icon: IconName }[] = [
  { key: "extracting", label: "Frame detection", icon: "filter_frames" },
  { key: "analyzing", label: "OCR + local LLM", icon: "smart_toy" },
  { key: "merging", label: "Code output", icon: "code" },
];

interface Props {
  source: VideoSource;
  report?: PipelineReport;
  running: boolean;
  progress: Progress | null;
  error: string | null;
  onAnalyze: (source: VideoSource, frames: FrameOptions) => void;
}

function progressPercent(progress: Progress | null): number {
  if (!progress) return 8;
  if (progress.stage === "extracting") return 10;
  if (progress.stage === "merging" || progress.stage === "done") return 100;
  if (progress.total > 0) return Math.min(96, 12 + (progress.current / progress.total) * 84);
  return 40;
}

function stageIndex(stage: string): number {
  if (stage === "extracting") return 0;
  if (stage === "analyzing") return 1;
  return 2;
}

export function SourceDetail({ source, report, running, progress, error, onAnalyze }: Props) {
  const [density, setDensity] = useState<Density>("balanced");
  const activeStage = progress ? stageIndex(progress.stage) : -1;

  return (
    <div className="detail">
      <div className="detail-hero">
        <div className="hero-thumb">
          {source.thumbnail ? (
            <img src={assetUrl(source.thumbnail)} alt="" />
          ) : (
            <span className="thumb-fallback">
              <Icon name="smart_display" size={34} />
            </span>
          )}
        </div>
        <div className="hero-info">
          <div className="preview-top">
            <span className={`badge ${source.origin.kind}`}>
              {source.origin.kind === "youtube" ? "YouTube" : "Local file"}
            </span>
            <span
              className="muted small ellipsis"
              title={source.origin.kind === "youtube" ? source.origin.url : source.origin.path}
            >
              {source.origin.kind === "youtube" ? source.origin.url : source.origin.path}
            </span>
          </div>
          <h2 title={source.title}>{source.title}</h2>
          <div className="meta-row">
            <span className="meta-chip">
              <Icon name="schedule" size={14} />
              {formatDuration(source.duration_secs)}
            </span>
            <span className="meta-chip">
              <Icon name="aspect_ratio" size={14} />
              {formatResolution(source.width, source.height)}
            </span>
            {source.fps && <span className="meta-chip">{formatFps(source.fps)}</span>}
            {source.codec && <span className="meta-chip">{source.codec}</span>}
            {source.filesize_bytes && (
              <span className="meta-chip">{formatBytes(source.filesize_bytes)}</span>
            )}
          </div>
        </div>
      </div>

      <div className="run-bar">
        <label className="density-label">
          <span className="muted small">Frame sampling</span>
          <select
            value={density}
            onChange={(event) => setDensity(event.target.value as Density)}
            disabled={running}
          >
            {(Object.keys(DENSITIES) as Density[]).map((key) => (
              <option key={key} value={key}>
                {DENSITIES[key].label}
              </option>
            ))}
          </select>
        </label>
        <button
          className="primary"
          onClick={() => onAnalyze(source, DENSITIES[density].options)}
          disabled={running}
        >
          <Icon name={running ? "autorenew" : report ? "autorenew" : "play_circle"} size={18} />
          {running ? "Analyzing…" : report ? "Run again" : "Analyze tutorial"}
        </button>
      </div>

      {running && progress && (
        <div className="progress-card" aria-live="polite">
          <div className="progress-head">
            <span>{progress.message}</span>
            {progress.total > 0 && (
              <span className="mono muted">
                {progress.current}/{progress.total}
              </span>
            )}
          </div>
          <div className="progress-track">
            <div className="progress-fill" style={{ width: `${progressPercent(progress)}%` }} />
          </div>
          <div className="progress-stages">
            {STAGES.map((stage, index) => (
              <span
                key={stage.key}
                className={`stage-pill ${index < activeStage ? "done" : ""} ${
                  index === activeStage ? "active" : ""
                }`}
              >
                <Icon name={index < activeStage ? "check" : stage.icon} size={14} />
                {stage.label}
              </span>
            ))}
          </div>
        </div>
      )}

      {error && (
        <div className="alert error" role="alert">
          <span className="alert-line">
            <Icon name="warning" size={18} />
            <strong>Analysis failed.</strong>
          </span>
          <span>{error}</span>
        </div>
      )}

      {report && <AnalysisPanel report={report} />}
    </div>
  );
}
