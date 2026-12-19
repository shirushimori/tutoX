import { useEffect, useRef } from "react";
import type { Capabilities } from "../types";
import logoUrl from "../assets/logo.svg";
import { Icon, type IconName } from "./Icon";

interface Props {
  open: boolean;
  onClose: () => void;
  caps: Capabilities | null;
  onOpenSetup: () => void;
}

const STEPS: { icon: IconName; title: string; text: string }[] = [
  {
    icon: "filter_frames",
    title: "Frame detection",
    text: "FFmpeg samples the video and drops near-duplicate frames.",
  },
  {
    icon: "document_scanner",
    title: "OCR",
    text: "Tesseract reads on-screen text.",
  },
  {
    icon: "smart_toy",
    title: "Local LLM",
    text: "An Ollama vision model transcribes visible code.",
  },
  {
    icon: "code",
    title: "Code output",
    text: "Duplicate blocks are merged into one result.",
  },
];

export function InfoPanel({ open, onClose, caps, onOpenSetup }: Props) {
  const panelRef = useRef<HTMLElement>(null);

  useEffect(() => {
    if (!open) return;

    const handlePointer = (event: MouseEvent) => {
      const target = event.target as Node;
      if (panelRef.current?.contains(target)) return;
      if ((target as Element).closest?.(".info-btn")) return;
      onClose();
    };
    const handleKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };

    document.addEventListener("mousedown", handlePointer);
    window.addEventListener("keydown", handleKey);
    return () => {
      document.removeEventListener("mousedown", handlePointer);
      window.removeEventListener("keydown", handleKey);
    };
  }, [open, onClose]);

  if (!open) return null;

  const tools: { icon: IconName; label: string; ok: boolean; detail: string }[] = caps
    ? [
        {
          icon: "movie",
          label: "FFmpeg",
          ok: caps.ffmpeg && caps.ffprobe,
          detail: caps.ffmpeg && caps.ffprobe ? "ready" : "missing",
        },
        {
          icon: "link",
          label: "yt-dlp",
          ok: caps.yt_dlp,
          detail: caps.yt_dlp ? "ready" : "missing",
        },
        {
          icon: "document_scanner",
          label: "Tesseract",
          ok: caps.tesseract,
          detail: caps.tesseract ? "ready" : "missing",
        },
        {
          icon: "smart_toy",
          label: "Ollama",
          ok: caps.ollama,
          detail: caps.ollama ? caps.ollama_model : "offline",
        },
      ]
    : [];

  return (
    <aside className="info-panel" ref={panelRef} role="dialog" aria-label="About tutoX">
      <header className="info-head">
        <div className="brand">
          <span className="brand-mark">
            <img src={logoUrl} alt="" />
          </span>
          <span className="brand-name">tutoX</span>
        </div>
        <button className="icon-btn" onClick={onClose} aria-label="Close info">
          <Icon name="close" size={18} />
        </button>
      </header>

      <p className="info-lead">Turn tutorial videos into code, locally.</p>

      <ol className="info-steps">
        {STEPS.map((step) => (
          <li key={step.title}>
            <Icon name={step.icon} size={18} />
            <div>
              <strong>{step.title}</strong>
              <span>{step.text}</span>
            </div>
          </li>
        ))}
      </ol>

      <div className="info-tools">
        <h4>Local tools</h4>
        {caps ? (
          tools.map((tool) => (
            <div className="tool-row" key={tool.label}>
              <span className="tool-name">
                <Icon name={tool.icon} size={16} />
                {tool.label}
              </span>
              <span className={`tool-state ${tool.ok ? "ok" : "missing"}`}>
                <span className="dot" />
                {tool.detail}
              </span>
            </div>
          ))
        ) : (
          <p className="muted small">Checking tools…</p>
        )}
        <button className="ghost tiny info-setup-btn" onClick={onOpenSetup}>
          <Icon name="build" size={14} />
          {tools.some((tool) => !tool.ok) ? "Set up missing tools" : "Open setup"}
        </button>
      </div>

      <p className="info-foot">
        Sources stay on this machine. Only process content you are permitted to use.
      </p>
    </aside>
  );
}
