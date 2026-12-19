import { useEffect, useState } from "react";
import {
  errorMessage,
  installTool,
  onSetupProgress,
  openExternal,
  pullOllamaModel,
  setOllamaModel,
  startOllama,
} from "../api";
import type { Capabilities, SetupProgress, SetupTool } from "../types";
import { Icon, type IconName } from "./Icon";

interface Props {
  open: boolean;
  caps: Capabilities | null;
  onCaps: (caps: Capabilities) => void;
  onRefresh: () => Promise<void>;
  onClose: () => void;
}

interface ModelPreset {
  id: string;
  name: string;
  size: string;
  note: string;
}

export const MODEL_PRESETS: ModelPreset[] = [
  {
    id: "qwen2.5vl:7b",
    name: "Qwen2.5-VL 7B",
    size: "~6 GB",
    note: "Recommended balance of speed and code-reading accuracy.",
  },
  {
    id: "qwen2.5vl:3b",
    name: "Qwen2.5-VL 3B",
    size: "~3.2 GB",
    note: "Lighter and faster for 8 GB machines.",
  },
  {
    id: "gemma3:4b",
    name: "Gemma 3 4B",
    size: "~3.3 GB",
    note: "Small multimodal model from Google.",
  },
  {
    id: "llama3.2-vision:11b",
    name: "Llama 3.2 Vision 11B",
    size: "~7.9 GB",
    note: "Stronger reading, needs more memory.",
  },
  {
    id: "llava:7b",
    name: "LLaVA 7B",
    size: "~4.7 GB",
    note: "General-purpose vision model.",
  },
  {
    id: "moondream",
    name: "Moondream",
    size: "~1.7 GB",
    note: "Tiny and quick for simple frames.",
  },
];

const LINKS = {
  ffmpeg: "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/latest",
  ytdlp: "https://github.com/yt-dlp/yt-dlp-nightly-builds/releases/latest",
  tesseract: "https://github.com/tesseract-ocr/tesseract",
  ollama: "https://github.com/ollama/ollama",
};

function modelPage(model: string): string {
  const base = model.split(":")[0].trim() || model.trim();
  return `https://ollama.com/library/${encodeURIComponent(base)}`;
}

export function SetupPanel({ open, caps, onCaps, onRefresh, onClose }: Props) {
  const [busy, setBusy] = useState<string | null>(null);
  const [progress, setProgress] = useState<SetupProgress | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [modelChoice, setModelChoice] = useState("");
  const [customModel, setCustomModel] = useState("");
  const [refreshing, setRefreshing] = useState(false);

  useEffect(() => {
    if (open) {
      setErrors({});
      setProgress(null);
      setCustomModel("");
    }
  }, [open]);

  useEffect(() => {
    if (caps?.ollama_model) setModelChoice(caps.ollama_model);
  }, [caps?.ollama_model, open]);

  useEffect(() => {
    if (!open) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    onSetupProgress((update) => setProgress(update))
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // Progress is optional; command errors still surface below.
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const handleKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !busy) onClose();
    };
    window.addEventListener("keydown", handleKey);
    return () => window.removeEventListener("keydown", handleKey);
  }, [open, busy, onClose]);

  if (!open) return null;

  const ffmpegReady = Boolean(caps?.ffmpeg && caps?.ffprobe);
  const ytdlpReady = Boolean(caps?.yt_dlp);
  const tesseractReady = Boolean(caps?.tesseract);
  const ollamaRunning = Boolean(caps?.ollama);
  const ollamaInstalled = Boolean(caps?.ollama_installed || ollamaRunning);
  const modelReady = Boolean(caps?.ollama_model_ready);

  const requiredReadyCount = [ffmpegReady, ytdlpReady, ollamaRunning && modelReady].filter(
    Boolean,
  ).length;
  const readyCount = [ffmpegReady, ytdlpReady, tesseractReady, ollamaRunning && modelReady].filter(
    Boolean,
  ).length;
  const allReady = readyCount === 4;
  const coreReady = requiredReadyCount === 3;
  const summaryTitle = allReady
    ? "You're all set."
    : coreReady
      ? "Core setup complete."
      : `${requiredReadyCount} of 3 required steps ready`;
  const summaryText = allReady
    ? "You can close this window and start adding tutorials."
    : coreReady
      ? "Tesseract (OCR) is optional — install it now or anytime from Setup."
      : "Install the missing tools now or open their download pages in your browser.";

  const runAction = async (key: string, action: () => Promise<Capabilities>) => {
    if (busy) return;
    setBusy(key);
    setErrors((previous) => ({ ...previous, [key]: "", link: "" }));
    setProgress(null);
    try {
      const next = await action();
      onCaps(next);
      setProgress(null);
    } catch (error) {
      setErrors((previous) => ({ ...previous, [key]: errorMessage(error) }));
      setProgress(null);
    } finally {
      setBusy(null);
    }
  };

  const runInstall = (tool: SetupTool) => runAction(tool, () => installTool(tool));

  const refresh = async () => {
    if (busy || refreshing) return;
    setRefreshing(true);
    try {
      await onRefresh();
    } finally {
      setRefreshing(false);
    }
  };

  const openLink = async (url: string) => {
    setErrors((previous) => ({ ...previous, link: "" }));
    try {
      await openExternal(url);
    } catch (error) {
      setErrors((previous) => ({ ...previous, link: errorMessage(error) }));
    }
  };

  const chooseModel = async (value: string) => {
    const next = value.trim();
    if (!next || busy) return;
    setModelChoice(next);
    setErrors((previous) => ({ ...previous, model: "" }));
    try {
      onCaps(await setOllamaModel(next));
    } catch (error) {
      setErrors((previous) => ({ ...previous, model: errorMessage(error) }));
    }
  };

  const applyCustomModel = async () => {
    const next = customModel.trim();
    if (!next) return;
    await chooseModel(next);
    setCustomModel("");
  };

  const downloadModel = () => {
    const model = modelChoice.trim();
    if (!model) return;
    void runAction("model", () => pullOllamaModel(model));
  };

  const preset = MODEL_PRESETS.find((item) => item.id === modelChoice);
  const knownModel = MODEL_PRESETS.some((item) => item.id === caps?.ollama_model);
  const toolProgress = (tool: string, key: string) =>
    busy === key && progress && (progress.tool === tool || progress.tool === "ollama-model")
      ? progress
      : null;

  const renderProgress = (tool: string, key: string) => {
    const active = toolProgress(tool, key);
    if (!active) return null;
    return (
      <div className="setup-progress" aria-live="polite">
        <div className="setup-progress-head">
          <span>{active.message}</span>
          {active.percent !== null && active.percent !== undefined && (
            <span className="mono muted">{Math.round(active.percent)}%</span>
          )}
        </div>
        <div className="progress-track">
          <div
            className={`progress-fill ${active.percent === null ? "indeterminate" : ""}`}
            style={active.percent === null ? undefined : { width: `${active.percent}%` }}
          />
        </div>
      </div>
    );
  };

  const renderError = (key: string) =>
    errors[key] ? (
      <div className="alert error setup-error" role="alert">
        <span className="alert-line">
          <Icon name="warning" size={16} />
          <span>{errors[key]}</span>
        </span>
      </div>
    ) : null;

  const steps: {
    key: string;
    tool: SetupTool;
    icon: IconName;
    title: string;
    tag: string;
    tagClass: string;
    description: string;
    ready: boolean;
    doneLabel: string;
    actionLabel: string;
    linkLabel: string;
    link: string;
    errorKey: string;
  }[] = [
    {
      key: "ffmpeg",
      tool: "ffmpeg",
      icon: "movie",
      title: "FFmpeg",
      tag: "Required",
      tagClass: "required",
      description:
        "Reads video metadata and extracts frames. Installs a stable static build with ffmpeg and ffprobe into tutoX's folder (~65 MB).",
      ready: ffmpegReady,
      doneLabel: "Ready",
      actionLabel: "Install stable FFmpeg",
      linkLabel: "Open GitHub builds",
      link: LINKS.ffmpeg,
      errorKey: "ffmpeg",
    },
    {
      key: "yt-dlp",
      tool: "yt-dlp",
      icon: "link",
      title: "yt-dlp",
      tag: "For YouTube links",
      tagClass: "required",
      description:
        "Fetches YouTube metadata and streams videos. Installs the latest nightly build from GitHub (~41 MB).",
      ready: ytdlpReady,
      doneLabel: "Ready",
      actionLabel: "Install nightly yt-dlp",
      linkLabel: "Open GitHub",
      link: LINKS.ytdlp,
      errorKey: "yt-dlp",
    },
    {
      key: "tesseract",
      tool: "tesseract",
      icon: "document_scanner",
      title: "Tesseract",
      tag: "Optional · OCR",
      tagClass: "optional",
      description:
        "Reads on-screen text. Uses your system package manager (dnf, apt, pacman, …) and may ask for your password.",
      ready: tesseractReady,
      doneLabel: "Ready",
      actionLabel: "Install Tesseract",
      linkLabel: "Open GitHub",
      link: LINKS.tesseract,
      errorKey: "tesseract",
    },
  ];

  return (
    <div
      className="modal-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !busy) onClose();
      }}
    >
      <div
        className="modal setup-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="setup-title"
      >
        <header className="modal-head setup-head">
          <div>
            <span className="setup-eyebrow">
              <Icon name="rocket_launch" size={14} />
              Setup checklist
            </span>
            <h2 id="setup-title">Get tutoX ready</h2>
            <p className="muted">
              Everything runs locally. Install what is missing below — completed steps turn green.
            </p>
          </div>
          <button
            className="icon-btn"
            onClick={onClose}
            disabled={Boolean(busy)}
            aria-label="Close setup"
          >
            <Icon name="close" size={18} />
          </button>
        </header>

        <div className="setup-summary">
          <div className="setup-summary-text">
            <strong>{summaryTitle}</strong>
            <span className="muted small">{summaryText}</span>
          </div>
          <div className="setup-summary-track">
            <div className="progress-track">
              <div className="progress-fill" style={{ width: `${(readyCount / 4) * 100}%` }} />
            </div>
          </div>
        </div>

        <div className="modal-body setup-body">
          {steps.map((step) => (
            <section
              className={`setup-step ${step.ready ? "ready" : ""}`}
              key={step.key}
              aria-label={step.title}
            >
              <div className="setup-step-head">
                <span className="setup-step-icon">
                  <Icon name={step.icon} size={20} />
                </span>
                <div className="setup-step-info">
                  <div className="setup-step-title">
                    <strong>{step.title}</strong>
                    <span className={`setup-tag ${step.tagClass}`}>{step.tag}</span>
                  </div>
                  <p className="muted small">{step.description}</p>
                </div>
                <span className={`tool-state ${step.ready ? "ok" : "missing"} setup-state`}>
                  {step.ready && <Icon name="check_circle" size={16} />}
                  {step.ready ? step.doneLabel : "Missing"}
                </span>
              </div>

              {!step.ready && (
                <div className="setup-actions">
                  <button
                    className="primary compact"
                    disabled={Boolean(busy)}
                    onClick={() => void runInstall(step.tool)}
                  >
                    <Icon name="download" size={16} />
                    {busy === step.key ? "Installing…" : step.actionLabel}
                  </button>
                  <button
                    className="ghost compact"
                    disabled={Boolean(busy)}
                    onClick={() => void openLink(step.link)}
                  >
                    <Icon name="open_in_new" size={15} />
                    {step.linkLabel}
                  </button>
                </div>
              )}

              {step.ready && (
                <div className="setup-actions">
                  <button
                    className="ghost tiny"
                    disabled={Boolean(busy)}
                    onClick={() => void openLink(step.link)}
                  >
                    <Icon name="open_in_new" size={13} />
                    {step.linkLabel}
                  </button>
                </div>
              )}

              {renderProgress(step.tool, step.key)}
              {renderError(step.errorKey)}
            </section>
          ))}

          <section
            className={`setup-step setup-ollama ${ollamaRunning && modelReady ? "ready" : ""}`}
            aria-label="Ollama and AI model"
          >
            <div className="setup-step-head">
              <span className="setup-step-icon">
                <Icon name="smart_toy" size={20} />
              </span>
              <div className="setup-step-info">
                <div className="setup-step-title">
                  <strong>Ollama</strong>
                  <span className="setup-tag required">Required for AI</span>
                </div>
                <p className="muted small">
                  Runs the local vision model. In-app install downloads the official release into
                  tutoX's folder (~1.8 GB on Linux).
                </p>
              </div>
              <span
                className={`tool-state ${ollamaRunning ? "ok" : "missing"} setup-state`}
              >
                {ollamaRunning && <Icon name="check_circle" size={16} />}
                {ollamaRunning
                  ? "Running"
                  : ollamaInstalled
                    ? "Installed · offline"
                    : "Missing"}
              </span>
            </div>

            <div className="setup-actions">
              {!ollamaInstalled && (
                <button
                  className="primary compact"
                  disabled={Boolean(busy)}
                  onClick={() => void runInstall("ollama")}
                >
                  <Icon name="download" size={16} />
                  {busy === "ollama" ? "Installing…" : "Install Ollama"}
                </button>
              )}
              {ollamaInstalled && !ollamaRunning && (
                <button
                  className="primary compact"
                  disabled={Boolean(busy)}
                  onClick={() => void runAction("ollama", startOllama)}
                >
                  <Icon name="play_arrow" size={16} />
                  {busy === "ollama" ? "Starting…" : "Start Ollama"}
                </button>
              )}
              <button
                className="ghost compact"
                disabled={Boolean(busy)}
                onClick={() => void openLink(LINKS.ollama)}
              >
                <Icon name="open_in_new" size={15} />
                Open GitHub
              </button>
            </div>

            {renderProgress("ollama", "ollama")}
            {renderError("ollama")}

            <div className="setup-model">
              <div className="setup-model-head">
                <span className="setup-model-title">
                  <Icon name="memory" size={17} />
                  Vision model
                </span>
                <span
                  className={`tool-state ${modelReady ? "ok" : "missing"} setup-state`}
                >
                  {modelReady && <Icon name="check_circle" size={16} />}
                  {modelReady
                    ? "Downloaded"
                    : ollamaRunning
                      ? "Not downloaded"
                      : ollamaInstalled
                        ? "Start Ollama first"
                        : "Waiting for Ollama"}
                </span>
              </div>

              <div className="setup-model-row">
                <label className="setup-field">
                  <span className="field-label">Choose a model</span>
                  <select
                    className="text-input setup-select"
                    value={modelChoice}
                    disabled={Boolean(busy)}
                    onChange={(event) => void chooseModel(event.target.value)}
                  >
                    {!knownModel && modelChoice && (
                      <option value={modelChoice}>{modelChoice} · current</option>
                    )}
                    {MODEL_PRESETS.map((item) => (
                      <option key={item.id} value={item.id}>
                        {item.name} · {item.size}
                      </option>
                    ))}
                  </select>
                </label>
              </div>

              {preset && (
                <p className="hint">
                  <strong>{preset.name}</strong> · {preset.size} — {preset.note}
                </p>
              )}
              {!preset && modelChoice && (
                <p className="hint">
                  <strong>{modelChoice}</strong> — pulled directly from the Ollama registry.
                </p>
              )}

              <div className="setup-model-custom">
                <input
                  className="text-input"
                  type="text"
                  spellCheck={false}
                  autoComplete="off"
                  placeholder="Custom model, e.g. qwen2.5vl:7b"
                  value={customModel}
                  disabled={Boolean(busy)}
                  onChange={(event) => setCustomModel(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") void applyCustomModel();
                  }}
                />
                <button
                  className="ghost compact"
                  disabled={Boolean(busy) || !customModel.trim()}
                  onClick={() => void applyCustomModel()}
                >
                  Use
                </button>
              </div>

              {caps && caps.ollama_models.length > 0 && (
                <p className="hint subtle">
                  Installed in Ollama: {caps.ollama_models.join(", ")}
                </p>
              )}

              <div className="setup-actions">
                {!modelReady && (
                  <button
                    className="primary compact"
                    disabled={Boolean(busy) || !ollamaRunning || !modelChoice}
                    onClick={() => void downloadModel()}
                  >
                    <Icon name="download" size={16} />
                    {busy === "model" ? "Downloading model…" : `Download ${modelChoice}`}
                  </button>
                )}
                <button
                  className="ghost compact"
                  disabled={Boolean(busy) || !modelChoice}
                  onClick={() => void openLink(modelPage(modelChoice))}
                >
                  <Icon name="open_in_new" size={15} />
                  Open model page
                </button>
              </div>

              {!ollamaRunning && !modelReady && (
                <p className="hint">
                  Start Ollama first, then download the model you want to use.
                </p>
              )}

              {renderProgress("ollama", "model")}
              {renderError("model")}
            </div>
          </section>

          {errors.link && (
            <div className="alert error setup-error" role="alert">
              <span className="alert-line">
                <Icon name="warning" size={16} />
                <span>{errors.link}</span>
              </span>
            </div>
          )}

          {caps && (
            <p className="hint setup-path">
              Tools installed in {caps.managed_bin_dir}
            </p>
          )}
        </div>

        <footer className="modal-foot setup-foot">
          <button className="ghost" disabled={Boolean(busy) || refreshing} onClick={() => void refresh()}>
            <Icon name="autorenew" size={16} />
            {refreshing ? "Checking…" : "Recheck"}
          </button>
          <button className="primary" disabled={Boolean(busy)} onClick={onClose}>
            {coreReady ? "Done" : "Close"}
          </button>
        </footer>
      </div>
    </div>
  );
}
