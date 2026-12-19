import { useCallback, useEffect, useRef, useState } from "react";
import { assetUrl, errorMessage, getCapabilities, onPipelineProgress, runPipeline } from "./api";
import { AddSourceDialog, type ImportMode } from "./components/AddSourceDialog";
import { Icon } from "./components/Icon";
import { InfoPanel } from "./components/InfoPanel";
import { SetupPanel } from "./components/SetupPanel";
import { SourceDetail } from "./components/SourceDetail";
import { formatDuration } from "./format";
import logoUrl from "./assets/logo.svg";
import type { Capabilities, FrameOptions, PipelineReport, Progress, VideoSource } from "./types";

const ONBOARDING_DISMISSED_KEY = "tutox.onboarding.dismissed.v1";

function rememberOnboardingDismissed() {
  try {
    localStorage.setItem(ONBOARDING_DISMISSED_KEY, "1");
  } catch {
    // Storage is a convenience; setup still works without it.
  }
}

export default function App() {
  const [caps, setCaps] = useState<Capabilities | null>(null);
  const [sources, setSources] = useState<VideoSource[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [dialogMode, setDialogMode] = useState<ImportMode>("url");
  const [infoOpen, setInfoOpen] = useState(false);
  const [setupOpen, setSetupOpen] = useState(false);
  const [reports, setReports] = useState<Record<string, PipelineReport>>({});
  const [runningId, setRunningId] = useState<string | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [runError, setRunError] = useState<{ id: string; message: string } | null>(null);
  const onboardedRef = useRef(false);

  useEffect(() => {
    let cancelled = false;
    getCapabilities()
      .then((result) => {
        if (cancelled) return;
        setCaps(result);
        // First launch: open the onboarding checklist if anything is missing.
        // Once the user closes it, the Setup button stays available instead.
        if (!onboardedRef.current) {
          onboardedRef.current = true;
          const missing =
            !result.ffmpeg ||
            !result.ffprobe ||
            !result.yt_dlp ||
            !result.tesseract ||
            !result.ollama ||
            !result.ollama_model_ready;
          let dismissed = false;
          try {
            dismissed = localStorage.getItem(ONBOARDING_DISMISSED_KEY) === "1";
          } catch {
            dismissed = false;
          }
          if (missing && !dismissed) setSetupOpen(true);
          if (!missing && !dismissed) rememberOnboardingDismissed();
        }
      })
      .catch(() => {
        if (!cancelled) setCaps(null);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const refreshCapabilities = useCallback(async () => {
    try {
      setCaps(await getCapabilities());
    } catch {
      // Keep the previous snapshot if the check fails.
    }
  }, []);

  const handleCaps = useCallback((next: Capabilities) => setCaps(next), []);

  const selected = sources.find((source) => source.id === selectedId) ?? null;

  const openDialog = useCallback((mode: ImportMode) => {
    setInfoOpen(false);
    setSetupOpen(false);
    setDialogMode(mode);
    setDialogOpen(true);
  }, []);

  const closeDialog = useCallback(() => setDialogOpen(false), []);
  const closeInfo = useCallback(() => setInfoOpen(false), []);
  const openSetup = useCallback(() => {
    setInfoOpen(false);
    setSetupOpen(true);
  }, []);
  const closeSetup = useCallback(() => {
    rememberOnboardingDismissed();
    setSetupOpen(false);
  }, []);

  const missingRequired = caps
    ? [
        !(caps.ffmpeg && caps.ffprobe),
        !caps.yt_dlp,
        !(caps.ollama && caps.ollama_model_ready),
      ].filter(Boolean).length
    : 0;

  const handleAdd = (source: VideoSource) => {
    setSources((previous) =>
      previous.some((item) => item.id === source.id) ? previous : [...previous, source],
    );
    setSelectedId(source.id);
    setDialogOpen(false);
  };

  const handleRemove = (source: VideoSource) => {
    setSources((previous) => previous.filter((item) => item.id !== source.id));
    setReports((previous) => {
      const next = { ...previous };
      delete next[source.id];
      return next;
    });
    if (selectedId === source.id) setSelectedId(null);
  };

  const handleAnalyze = async (source: VideoSource, frames: FrameOptions) => {
    if (runningId) return;

    setRunningId(source.id);
    setRunError(null);
    setProgress({ stage: "extracting", current: 0, total: 0, message: "Starting…" });
    setReports((previous) => {
      const next = { ...previous };
      delete next[source.id];
      return next;
    });

    const unlisten = await onPipelineProgress((update) => setProgress(update));
    try {
      const report = await runPipeline(source, { frames, use_llm: true });
      setReports((previous) => ({ ...previous, [source.id]: report }));
    } catch (error) {
      setRunError({ id: source.id, message: errorMessage(error) });
    } finally {
      unlisten();
      setRunningId(null);
      setProgress(null);
    }
  };

  const sourceRunning = selected !== null && runningId === selected.id;

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">
          <span className="brand-mark">
            <img src={logoUrl} alt="" />
          </span>
          <span className="brand-name">tutoX</span>
        </div>

        <div className="topbar-actions">
          <button className="ghost setup-trigger" onClick={openSetup}>
            <Icon name="build" size={16} />
            Setup
            {missingRequired > 0 && <span className="setup-count">{missingRequired}</span>}
          </button>
          <button className="primary topbar-add" onClick={() => openDialog("url")}>
            <Icon name="add" size={18} />
            Add tutorial video
          </button>
        </div>
      </header>

      {caps && !(caps.ffmpeg && caps.ffprobe) && (
        <div className="banner error">
          <Icon name="warning" size={16} />
          <span>FFmpeg is missing — frame extraction needs it.</span>
          <button className="banner-action" onClick={openSetup}>
            Open setup
          </button>
        </div>
      )}

      <main className="main">
        {sources.length === 0 ? (
          <section className="empty">
            <div className="empty-cards">
              <button className="empty-card" onClick={() => openDialog("url")}>
                <span className="empty-card-icon youtube">
                  <Icon name="smart_display" size={30} />
                </span>
                <span className="empty-card-title">YouTube URL</span>
              </button>

              <button className="empty-card" onClick={() => openDialog("local")}>
                <span className="empty-card-icon local">
                  <Icon name="video_file" size={30} />
                </span>
                <span className="empty-card-title">Local video</span>
              </button>
            </div>
          </section>
        ) : (
          <div className="workspace">
            <aside className="sidebar">
              <div className="sidebar-head">
                <span className="muted small">Tutorials</span>
                <span className="count">{sources.length}</span>
              </div>
              <div className="source-list">
                {sources.map((source) => {
                  const active = source.id === selectedId;
                  const busy = source.id === runningId;
                  return (
                    <div
                      key={source.id}
                      className={`source-item ${active ? "active" : ""}`}
                      role="button"
                      tabIndex={0}
                      onClick={() => setSelectedId(source.id)}
                      onKeyDown={(event) => {
                        if (event.key === "Enter" || event.key === " ") {
                          event.preventDefault();
                          setSelectedId(source.id);
                        }
                      }}
                    >
                      <div className="source-thumb">
                        {source.thumbnail ? (
                          <img src={assetUrl(source.thumbnail)} alt="" />
                        ) : (
                          <Icon name="smart_display" size={18} />
                        )}
                      </div>
                      <div className="source-meta">
                        <span className="source-title" title={source.title}>
                          {source.title}
                        </span>
                        <span className="source-sub">
                          {source.origin.kind === "youtube" ? "YouTube" : "Local"}
                          {source.duration_secs ? ` · ${formatDuration(source.duration_secs)}` : ""}
                          {busy ? " · analyzing…" : reports[source.id] ? " · analyzed" : ""}
                        </span>
                      </div>
                      <button
                        className="source-remove"
                        aria-label={`Remove ${source.title}`}
                        disabled={busy}
                        onClick={(event) => {
                          event.stopPropagation();
                          handleRemove(source);
                        }}
                      >
                        <Icon name="close" size={14} />
                      </button>
                    </div>
                  );
                })}
              </div>
              <button className="ghost sidebar-add" onClick={() => openDialog("url")}>
                <Icon name="add" size={16} />
                Add video
              </button>
            </aside>

            <section className="content">
              {selected ? (
                <SourceDetail
                  key={selected.id}
                  source={selected}
                  report={reports[selected.id]}
                  running={sourceRunning}
                  progress={sourceRunning ? progress : null}
                  error={runError && runError.id === selected.id ? runError.message : null}
                  onAnalyze={(source, frames) => void handleAnalyze(source, frames)}
                />
              ) : (
                <div className="no-selection">
                  <p className="muted">Select a tutorial from the list.</p>
                </div>
              )}
            </section>
          </div>
        )}
      </main>

      <InfoPanel open={infoOpen} onClose={closeInfo} caps={caps} onOpenSetup={openSetup} />
      <button
        className={`info-btn ${infoOpen ? "active" : ""}`}
        onClick={() => setInfoOpen((value) => !value)}
        aria-label="About tutoX"
        aria-expanded={infoOpen}
      >
        <Icon name={infoOpen ? "info_fill" : "info"} size={22} />
      </button>

      <SetupPanel
        open={setupOpen}
        caps={caps}
        onCaps={handleCaps}
        onRefresh={refreshCapabilities}
        onClose={closeSetup}
      />

      <AddSourceDialog
        open={dialogOpen}
        initialMode={dialogMode}
        onClose={closeDialog}
        onAdd={handleAdd}
      />
    </div>
  );
}
