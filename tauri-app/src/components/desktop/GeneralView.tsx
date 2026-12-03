import React from 'react';
import SettingRow from './SettingRow';

interface GeneralViewProps {
  settings: {
    transcribeShortcut: string;
    pushToTalk: boolean;
    language: string;
    microphone: string;
    muteWhileRecording: boolean;
    audioFeedback: boolean;
    outputDevice: string;
    feedbackVolume: number;
  };
  availableMicrophones: string[];
  onChange: (key: string, value: any) => void;
  onResetKey: (key: string) => void;
}

const LANGUAGES = [
  { code: 'en', name: 'English' },
  { code: 'auto', name: 'Auto-detect' },
  { code: 'es', name: 'Spanish' },
  { code: 'fr', name: 'French' },
  { code: 'de', name: 'German' },
  { code: 'sv', name: 'Swedish' },
  { code: 'it', name: 'Italian' },
  { code: 'pt', name: 'Portuguese' },
  { code: 'ja', name: 'Japanese' },
  { code: 'zh', name: 'Chinese' },
];

export default function GeneralView({
  settings,
  availableMicrophones,
  onChange,
  onResetKey,
}: GeneralViewProps) {
  const mics = availableMicrophones.length > 0 
    ? availableMicrophones 
    : ['MacBook Pro Microphone', 'Built-in Audio', 'Default'];

  return (
    <div className="general-view">
      {/* SECTION 1: GENERAL */}
      <section className="settings-section">
        <div className="section-header">GENERAL</div>
        <div className="settings-card">
          <SettingRow
            label="Transcribe Shortcut"
            tooltip="Fixed to Left Option + Space. Custom shortcut rebinding is not yet available."
            showReset={false}
          >
            <button
              type="button"
              className="shortcut-button"
              disabled
              title="Custom shortcut rebinding is not yet available"
            >
              {settings.transcribeShortcut}
            </button>
          </SettingRow>

          <SettingRow
            label="Push To Talk (Coming soon)"
            tooltip="Hold Option+Space for push-to-talk, or double-tap Option for hands-free. Always enabled in this version."
            showReset={false}
          >
            <label className="toggle-switch" style={{ opacity: 0.55 }}>
              <input
                type="checkbox"
                checked={settings.pushToTalk}
                disabled
                onChange={(e) => onChange('pushToTalk', e.target.checked)}
              />
              <span className="toggle-slider" />
            </label>
          </SettingRow>
          <p className="hotkey-caption">
            Hold Option+Space to dictate. Double-tap Option for hands-free.
          </p>
        </div>
      </section>

      {/* SECTION 2: MODEL SETTINGS */}
      <section className="settings-section">
        <div className="section-header">WHISPER SETTINGS</div>
        <div className="settings-card">
          <SettingRow
            label="Language"
            tooltip="Primary language spoken during dictation. Selecting your language improves transcription accuracy."
            onReset={() => onResetKey('language')}
          >
            <div className="select-wrapper">
              <select
                className="desktop-select"
                value={settings.language}
                onChange={(e) => onChange('language', e.target.value)}
              >
                {LANGUAGES.map((lang) => (
                  <option key={lang.code} value={lang.code}>
                    {lang.name}
                  </option>
                ))}
              </select>
              <svg className="select-chevron" viewBox="0 0 16 16" width="12" height="12" fill="currentColor">
                <path d="M7.247 11.14 2.451 5.658C1.885 5.013 2.345 4 3.204 4h9.592a1 1 0 0 1 .753 1.659l-4.796 5.48a1 1 0 0 1-1.506 0z" />
              </svg>
            </div>
          </SettingRow>
        </div>
      </section>

      {/* SECTION 3: SOUND */}
      <section className="settings-section">
        <div className="section-header">SOUND</div>
        <div className="settings-card">
          <SettingRow
            label="Microphone"
            tooltip="The audio input device used for capturing your speech."
            onReset={() => onResetKey('microphone')}
          >
            <div className="select-wrapper">
              <select
                className="desktop-select"
                value={settings.microphone}
                onChange={(e) => onChange('microphone', e.target.value)}
              >
                {mics.map((mic) => (
                  <option key={mic} value={mic}>
                    {mic}
                  </option>
                ))}
              </select>
              <svg className="select-chevron" viewBox="0 0 16 16" width="12" height="12" fill="currentColor">
                <path d="M7.247 11.14 2.451 5.658C1.885 5.013 2.345 4 3.204 4h9.592a1 1 0 0 1 .753 1.659l-4.796 5.48a1 1 0 0 1-1.506 0z" />
              </svg>
            </div>
          </SettingRow>

          <SettingRow
            label="Mute While Recording (Coming soon)"
            tooltip="Silencing background media playback while dictating is not yet implemented."
            showReset={false}
          >
            <label className="toggle-switch" style={{ opacity: 0.55 }}>
              <input
                type="checkbox"
                checked={settings.muteWhileRecording}
                disabled
                onChange={(e) => onChange('muteWhileRecording', e.target.checked)}
              />
              <span className="toggle-slider" />
            </label>
          </SettingRow>

          <SettingRow
            label="Audio Feedback (Coming soon)"
            tooltip="Audio start/stop chimes are not yet implemented."
            showReset={false}
          >
            <label className="toggle-switch" style={{ opacity: 0.55 }}>
              <input
                type="checkbox"
                checked={settings.audioFeedback}
                disabled
                onChange={(e) => onChange('audioFeedback', e.target.checked)}
              />
              <span className="toggle-slider" />
            </label>
          </SettingRow>

          <SettingRow
            label="Output Device (Coming soon)"
            tooltip="Output device selection for audio feedback cues is not yet implemented."
            showReset={false}
          >
            <div className="select-wrapper" style={{ opacity: 0.55 }}>
              <select
                className="desktop-select"
                value={settings.outputDevice}
                disabled
                onChange={(e) => onChange('outputDevice', e.target.value)}
              >
                <option value="Default">Default</option>
                <option value="Internal Speakers">Internal Speakers</option>
                <option value="Headphones">Headphones</option>
              </select>
              <svg className="select-chevron" viewBox="0 0 16 16" width="12" height="12" fill="currentColor">
                <path d="M7.247 11.14 2.451 5.658C1.885 5.013 2.345 4 3.204 4h9.592a1 1 0 0 1 .753 1.659l-4.796 5.48a1 1 0 0 1-1.506 0z" />
              </svg>
            </div>
          </SettingRow>

          <SettingRow
            label="Volume (Coming soon)"
            tooltip="Audio feedback volume adjustment is not yet implemented."
            showReset={false}
          >
            <div className="slider-group" style={{ opacity: 0.55 }}>
              <input
                type="range"
                className="desktop-slider"
                min="0"
                max="100"
                value={settings.feedbackVolume}
                disabled
                style={{ '--slider-progress': `${settings.feedbackVolume}%` } as React.CSSProperties}
                onChange={(e) => onChange('feedbackVolume', parseInt(e.target.value, 10))}
              />
              <span className="slider-readout">{settings.feedbackVolume}%</span>
            </div>
          </SettingRow>
        </div>
      </section>
    </div>
  );
}
