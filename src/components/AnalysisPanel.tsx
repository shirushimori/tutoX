import { useState } from "react";
import { assetUrl } from "../api";
import { formatTimestamp } from "../format";
import type { PipelineReport } from "../types";
import { Icon } from "./Icon";

interface Props {
  report: PipelineReport;
}

function descriptionOnly(text: string): string {
  const withoutFences = text.replace(/```[\s\S]*?```/g, "").replace(/```[\s\S]*$/g, "");
  const match = /DESCRIPTION:\s*([\s\S]*?)(?:CODE:|$)/i.exec(withoutFences);
  const body = match ? match[1] : withoutFences;
  return body.replace(/CODE:\s*none/gi, "").trim();
}

export function AnalysisPanel({ report }: Props) {
  const [copied, setCopied] = useState<string | null>(null);

  const copy = async (text: string, key: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(key);
      window.setTimeout(() => setCopied((current) => (current === key ? null : current)), 1500);
    } catch {
      // Clipboard may be unavailable in some webviews; ignore quietly.
    }
  };

  const hasBlocks = report.code.blocks.length > 0;

  return (
    <div className="analysis">
      {report.warnings.length > 0 && (
        <div className="alert warn">
          <span className="alert-line">
            <Icon name="warning" size={18} />
            <strong>Some stages were skipped</strong>
          </span>
          <ul>
            {report.warnings.map((warning, index) => (
              <li key={index}>{warning}</li>
            ))}
          </ul>
        </div>
      )}

      <div className="analysis-stats">
        <span>
          <strong>{report.frames.length}</strong> frames
        </span>
        <span>
          <strong>{report.code.blocks.length}</strong> code blocks
        </span>
        <span>OCR: {report.ocr_engine ?? "skipped"}</span>
        <span>LLM: {report.llm_model ?? "skipped"}</span>
        <span>{(report.elapsed_ms / 1000).toFixed(1)}s</span>
      </div>

      <div className="analysis-grid">
        <section className="frames-pane">
          <div className="pane-head">
            <h3>
              <Icon name="filter_frames" size={18} />
              Frames <span className="count">{report.frames.length}</span>
            </h3>
            <span className="muted small">
              {report.extraction_mode === "stream"
                ? "streamed via yt-dlp"
                : report.extraction_mode === "download"
                  ? "downloaded via yt-dlp (fallback)"
                  : "read from local file"}
            </span>
          </div>

          <div className="frame-grid">
            {report.frames.map((frame) => {
              const description = frame.description ? descriptionOnly(frame.description) : "";
              return (
                <article className="frame-card" key={frame.index}>
                  <div className="frame-thumb">
                    <img
                      src={assetUrl(frame.path)}
                      alt={`Frame at ${formatTimestamp(frame.timestamp_secs)}`}
                      loading="lazy"
                    />
                    <span className="frame-time">{formatTimestamp(frame.timestamp_secs)}</span>
                  </div>
                  <div className="frame-body">
                    {description ? (
                      <p className="frame-desc">{description}</p>
                    ) : (
                      <p className="frame-desc muted">
                        {frame.description ? "Code-only frame." : "No description — LLM was skipped."}
                      </p>
                    )}
                    {frame.ocr_text && (
                      <details className="ocr-details">
                        <summary>
                          <Icon name="expand_more" size={16} className="ocr-chevron" />
                          OCR text
                        </summary>
                        <pre>{frame.ocr_text}</pre>
                      </details>
                    )}
                  </div>
                </article>
              );
            })}
          </div>
        </section>

        <aside className="code-pane">
          <div className="pane-head">
            <h3>
              <Icon name="code" size={18} />
              Extracted code <span className="count">{report.code.blocks.length}</span>
            </h3>
            {hasBlocks && (
              <button
                className="ghost tiny"
                onClick={() => void copy(report.code.markdown, "all")}
              >
                <Icon name={copied === "all" ? "check" : "content_copy"} size={14} />
                {copied === "all" ? "Copied" : "Copy all"}
              </button>
            )}
          </div>

          {!hasBlocks && (
            <div className="empty-code">
              <span className="alert-line">
                <Icon name="info" size={18} />
                <strong>No code was captured yet.</strong>
              </span>
              <p className="muted">
                {report.llm_model
                  ? "The model did not see legible code in the sampled frames. Try denser sampling or a sharper source."
                  : "The local LLM was unreachable, so code could not be read from frames. OCR output is still available under each frame."}
              </p>
            </div>
          )}

          {report.code.blocks.map((block, index) => {
            const key = `block-${index}`;
            return (
              <div className="code-card" key={key}>
                <div className="code-head">
                  <span className="lang-badge">{block.language}</span>
                  <span className="muted small">
                    frame {block.first_frame + 1}
                    {block.occurrences > 1 ? ` · seen ${block.occurrences}×` : ""}
                  </span>
                  <button className="ghost tiny" onClick={() => void copy(block.code, key)}>
                    <Icon name={copied === key ? "check" : "content_copy"} size={14} />
                    {copied === key ? "Copied" : "Copy"}
                  </button>
                </div>
                <pre className="code-block">
                  <code>{block.code}</code>
                </pre>
              </div>
            );
          })}

          {report.code.notes.length > 0 && (
            <div className="notes">
              <h4>
                <Icon name="school" size={15} />
                Walkthrough notes
              </h4>
              <ol>
                {report.code.notes.slice(0, 16).map((note, index) => (
                  <li key={index}>{note}</li>
                ))}
              </ol>
              {report.code.notes.length > 16 && (
                <p className="muted small">+{report.code.notes.length - 16} more notes</p>
              )}
            </div>
          )}
        </aside>
      </div>
    </div>
  );
}
