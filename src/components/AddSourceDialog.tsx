import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  assetUrl,
  errorMessage,
  looksLikeYouTubeUrl,
  pickLocalVideo,
  probeLocalVideo,
  probeVideoUrl,
} from "../api";
import { formatBytes, formatDuration, formatFps, formatResolution } from "../format";
import type { VideoSource } from "../types";
import { Icon } from "./Icon";

export type ImportMode = "url" | "local";

interface Props {
  open: boolean;
  initialMode: ImportMode;
  onClose: () => void;
  onAdd: (source: VideoSource) => void;
}

export function AddSourceDialog({ open, initialMode, onClose, onAdd }: Props) {
  const [mode, setMode] = useState<ImportMode>(initialMode);
  const [url, setUrl] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [preview, setPreview] = useState<VideoSource | null>(null);
  const [dragActive, setDragActive] = useState(false);
  const [copyNote, setCopyNote] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  // Reset whenever the dialog opens.
  useEffect(() => {
    if (!open) return;
    setMode(initialMode);
    setUrl("");
    setLoading(false);
    setError(null);
    setPreview(null);
    setDragActive(false);
    setCopyNote(null);
    const timer = window.setTimeout(() => {
      if (initialMode === "url") inputRef.current?.focus();
    }, 80);
    return () => window.clearTimeout(timer);
  }, [open, initialMode]);

  useEffect(() => {
    if (!open) return;
    const handleKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", handleKey);
    return () => window.removeEventListener("keydown", handleKey);
  }, [open, onClose]);

  const inspectLocal = useCallback(async (path: string) => {
    setLoading(true);
    setError(null);
    setPreview(null);
    try {
      setPreview(await probeLocalVideo(path));
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, []);

  // Native file drag & drop from the Tauri webview.
  useEffect(() => {
    if (!open) return;
    let unlisten: (() => void) | undefined;
    let disposed = false;

    getCurrentWebview()
      .onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "enter" || payload.type === "over") {
          setDragActive(true);
        } else if (payload.type === "leave") {
          setDragActive(false);
        } else if (payload.type === "drop") {
          setDragActive(false);
          const path = payload.paths[0];
          if (path) {
            setMode("local");
            void inspectLocal(path);
          }
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // Drag & drop is a convenience; the picker still works without it.
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [open, inspectLocal]);

  if (!open) return null;

  const switchMode = (next: ImportMode) => {
    setMode(next);
    setError(null);
    setPreview(null);
    setCopyNote(null);
    if (next === "url") window.setTimeout(() => inputRef.current?.focus(), 40);
  };

  const fetchUrl = async () => {
    const value = url.trim();
    if (!value) {
      setError("Paste a YouTube link first.");
      return;
    }
    if (!looksLikeYouTubeUrl(value)) {
      setError("That does not look like a YouTube link.");
      return;
    }
    setLoading(true);
    setError(null);
    setPreview(null);
    try {
      setPreview(await probeVideoUrl(value));
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  };

  const pasteUrl = async () => {
    setCopyNote(null);
    try {
      const text = await navigator.clipboard.readText();
      if (text.trim()) {
        setUrl(text.trim());
        setError(null);
        setPreview(null);
      } else {
        setCopyNote("Clipboard is empty.");
      }
    } catch {
      setCopyNote("Clipboard blocked — press Ctrl+V in the field.");
      inputRef.current?.focus();
    }
  };

  const chooseFile = async () => {
    try {
      const path = await pickLocalVideo();
      if (path) await inspectLocal(path);
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  const copySourceUrl = async () => {
    if (!preview) return;
    const value =
      preview.origin.kind === "youtube" ? preview.origin.url : preview.thumbnail ?? preview.id;
    try {
      await navigator.clipboard.writeText(value);
      setCopyNote("Copied.");
      window.setTimeout(() => setCopyNote(null), 1400);
    } catch {
      setCopyNote("Could not access the clipboard.");
    }
  };

  return (
    <div
      className="modal-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className="modal" role="dialog" aria-modal="true" aria-labelledby="add-source-title">
        <header className="modal-head">
          <h2 id="add-source-title">Add tutorial video</h2>
          <button className="icon-btn" onClick={onClose} aria-label="Close dialog">
            <Icon name="close" size={18} />
          </button>
        </header>

        <div className="mode-tabs" role="tablist" aria-label="Import mode">
          <button
            role="tab"
            aria-selected={mode === "url"}
            className={`mode-tab ${mode === "url" ? "active" : ""}`}
            onClick={() => switchMode("url")}
          >
            <Icon name="smart_display" size={18} />
            YouTube URL
          </button>
          <button
            role="tab"
            aria-selected={mode === "local"}
            className={`mode-tab ${mode === "local" ? "active" : ""}`}
            onClick={() => switchMode("local")}
          >
            <Icon name="video_file" size={18} />
            Local video
          </button>
        </div>

        <div className="modal-body">
          {mode === "url" ? (
            <section className="panel-section">
              <label className="field-label" htmlFor="youtube-url">
                YouTube video URL
              </label>
              <div className="url-field">
                <input
                  id="youtube-url"
                  ref={inputRef}
                  className="text-input"
                  type="url"
                  inputMode="url"
                  spellCheck={false}
                  autoComplete="off"
                  placeholder="https://www.youtube.com/watch?v=…"
                  value={url}
                  onChange={(event) => {
                    setUrl(event.target.value);
                    setPreview(null);
                    setError(null);
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" && !loading) void fetchUrl();
                  }}
                />
                <button className="ghost" onClick={() => void pasteUrl()} disabled={loading}>
                  <Icon name="content_paste" size={16} />
                  Paste
                </button>
                <button
                  className="primary compact"
                  onClick={() => void fetchUrl()}
                  disabled={loading || !url.trim()}
                >
                  {loading ? "Fetching…" : "Fetch details"}
                </button>
              </div>
              {copyNote && <p className="hint subtle">{copyNote}</p>}
            </section>
          ) : (
            <section className="panel-section">
              <div
                className={`dropzone ${dragActive ? "active" : ""} ${loading ? "busy" : ""}`}
                role="button"
                tabIndex={0}
                onClick={() => !loading && void chooseFile()}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    event.preventDefault();
                    if (!loading) void chooseFile();
                  }
                }}
              >
                <div className="dropzone-icon">
                  {loading ? (
                    <span className="spinner" />
                  ) : (
                    <Icon name="upload_file" size={24} />
                  )}
                </div>
                <div className="dropzone-title">
                  {loading ? "Reading video metadata…" : "Drop a video here"}
                </div>
                <div className="muted small">or click to choose a file</div>
                <div className="dropzone-formats">
                  {["MP4", "MKV", "MOV", "WebM"].map((format) => (
                    <span className="format-pill" key={format}>
                      {format}
                    </span>
                  ))}
                </div>
              </div>
            </section>
          )}

          {error && (
            <div className="alert error" role="alert">
              <span className="alert-line">
                <Icon name="warning" size={18} />
                <strong>Couldn’t load that video.</strong>
              </span>
              <span>{error}</span>
            </div>
          )}

          {preview && (
            <div className="preview-card">
              <div className="preview-thumb">
                {preview.thumbnail ? (
                  <img src={assetUrl(preview.thumbnail)} alt="" />
                ) : (
                  <Icon name="smart_display" size={28} />
                )}
              </div>
              <div className="preview-body">
                <div className="preview-top">
                  <span className={`badge ${preview.origin.kind}`}>
                    {preview.origin.kind === "youtube" ? "YouTube" : "Local file"}
                  </span>
                  {preview.origin.kind === "youtube" && (
                    <button className="ghost tiny" onClick={() => void copySourceUrl()}>
                      <Icon name="content_copy" size={13} />
                      Copy URL
                    </button>
                  )}
                </div>
                <h3 className="preview-title" title={preview.title}>
                  {preview.title}
                </h3>
                <div className="meta-row">
                  <span className="meta-chip">
                    <Icon name="schedule" size={14} />
                    {formatDuration(preview.duration_secs)}
                  </span>
                  <span className="meta-chip">
                    <Icon name="aspect_ratio" size={14} />
                    {formatResolution(preview.width, preview.height)}
                  </span>
                  {preview.fps && <span className="meta-chip">{formatFps(preview.fps)}</span>}
                  {preview.codec && <span className="meta-chip">{preview.codec}</span>}
                  {preview.filesize_bytes && (
                    <span className="meta-chip">{formatBytes(preview.filesize_bytes)}</span>
                  )}
                </div>
                {preview.formats.length > 0 && (
                  <div className="format-list" aria-label="Available formats">
                    {preview.formats.slice(0, 6).map((format) => (
                      <span className="format-pill" key={format.format_id || format.label}>
                        {format.label}
                      </span>
                    ))}
                  </div>
                )}
              </div>
            </div>
          )}
        </div>

        <footer className="modal-foot">
          <button className="ghost" onClick={onClose}>
            Cancel
          </button>
          <button
            className="primary"
            disabled={!preview || loading}
            onClick={() => preview && onAdd(preview)}
          >
            Add tutorial video
          </button>
        </footer>
      </div>
    </div>
  );
}
