import React from 'react';
import { HardwareProfile, ListedModel } from '../../types';

interface ModelsViewProps {
  currentModel: string;
  hardware: HardwareProfile | null;
  models: ListedModel[];
  isDownloading: Record<string, boolean>;
  onSelectModel: (modelId: string) => void;
  onDownloadModel: (modelId: string, filename: string) => void;
  onApplyRecommended: () => void;
}

export default function ModelsView({
  currentModel,
  hardware,
  models,
  isDownloading,
  onSelectModel,
  onDownloadModel,
  onApplyRecommended,
}: ModelsViewProps) {
  return (
    <div className="models-view">
      {/* Ghost Pepper Hardware Profiling Banner */}
      {hardware && (
        <div className="hardware-banner">
          <div className="hardware-info">
            <h4>
              <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor">
                <path d="M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm1 15h-2v-6h2v6zm0-8h-2V7h2v2z"/>
              </svg>
              Ghost Pepper System Profiler
            </h4>
            <p>
              {hardware.cpu_brand || 'Apple Silicon'} • {Math.round(hardware.total_ram_mb / 1024)} GB RAM •{' '}
              {hardware.is_apple_silicon ? 'Metal Acceleration Enabled' : 'CPU Threading'} • Recommended:{' '}
              <strong style={{ color: '#fff' }}>{hardware.recommended_model_id || 'base'}</strong>
            </p>
          </div>
          <button
            type="button"
            className="apply-recommended-btn"
            onClick={onApplyRecommended}
          >
            Apply Recommended
          </button>
        </div>
      )}

      {/* Model Catalog */}
      <section className="settings-section">
        <div className="section-header">INSTALLED & AVAILABLE MODELS</div>
        <div className="settings-card">
          {models
            .filter((item) => Boolean(item.filename))
            .map((item) => {
            const isInstalled = item.downloaded;
            const isSelected = currentModel === item.id;
            const downloading = !!isDownloading[item.filename];
            const canDownload = Boolean(item.sha256);

            return (
              <div key={item.id} className="setting-row" style={{ padding: '14px 16px' }}>
                <div className="model-row-info">
                  <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
                    <span className="model-row-name">{item.name}</span>
                    {isSelected && <span className="model-badge active">Active</span>}
                    {isInstalled && !isSelected && (
                      <span className="model-badge downloaded">Installed</span>
                    )}
                  </div>
                  <span className="model-row-desc">
                    {item.sizeMb} MB • {item.filename}
                    {!canDownload ? ' • SHA-256 checksum pending' : ''}
                  </span>
                </div>

                <div className="setting-control-col">
                  {downloading ? (
                    <span style={{ fontSize: '12px', color: 'var(--df-accent-pink)' }}>
                      Downloading...
                    </span>
                  ) : isInstalled ? (
                    <button
                      type="button"
                      className={`action-btn-sm ${isSelected ? '' : 'primary'}`}
                      disabled={isSelected}
                      onClick={() => onSelectModel(item.id)}
                    >
                      {isSelected ? 'In Use' : 'Select'}
                    </button>
                  ) : (
                    <button
                      type="button"
                      className={`action-btn-sm ${canDownload ? 'primary' : ''}`}
                      disabled={!canDownload}
                      title={
                        canDownload
                          ? `Download ${item.name} (${item.sizeMb} MB)`
                          : 'Disabled until official SHA-256 checksum is verified'
                      }
                      onClick={() => onDownloadModel(item.id, item.filename)}
                    >
                      {canDownload ? `Download (${item.sizeMb} MB)` : 'Unverified (Disabled)'}
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
}
