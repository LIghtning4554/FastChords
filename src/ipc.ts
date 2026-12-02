import { Channel, invoke } from "@tauri-apps/api/core";

export interface ChordTone { name: string; pc: number; label: string }
export interface Chord {
  name: string; root: string; quality: string; ext: string; bass: string | null;
  root_pc: number; bass_pc: number; tones: ChordTone[]; score: number;
}
export interface NoteInfo { midi: number | null; pc: number; name: string }
export interface Analysis {
  kind: "empty" | "single" | "interval" | "chord" | "unknown";
  best: Chord | null; alternatives: Chord[]; notes: NoteInfo[];
}

export interface Settings {
  version: number; last_device: string | null; channel: number; sustain_counts: boolean;
  settle_ms: number; accidentals: "auto" | "sharps" | "flats"; key: string | null;
  keyboard_keys: 88 | 61 | 49; theme: "dark" | "light"; font_scale: number; history_len: number;
  background: "theme" | "green" | "transparent"; always_on_top: boolean; compact: boolean;
  show_alternatives: boolean;
  vst_scan_dirs: string[]; vst_path: string | null; vst_cid: string | null;
  audio_enabled: boolean; audio_device: string | null; audio_buffer: number; master_volume: number;
}

export interface AudioDevice { id: string; name: string; is_default: boolean }
export interface AudioStatus {
  running: boolean; device: string | null; sample_rate: number | null; buffer_frames: number | null;
  latency_ms: number | null; error: string | null;
  instrument: string | null; instrument_error: string | null; loading: boolean;
  xruns: number; cpu_load_pct: number; avg_callback_us: number;
}

export interface PluginInfo { path: string; name: string; vendor: string; cid: string; sub_categories: string }

export type AppEvent =
  | { type: "notes"; held: number[]; sustained: number[]; pedal: boolean; seq: number; t_us: number }
  | { type: "chord"; analysis: Analysis; seq: number; t_us: number }
  | { type: "status"; connected: boolean; device: string | null; error: string | null }
  | { type: "devices"; devices: string[] }
  | ({ type: "audio" } & AudioStatus)
  | { type: "audio_devices"; devices: AudioDevice[] }
  | { type: "vst"; scanning: boolean; progress: string | null; plugins: PluginInfo[] };

export interface Snapshot { settings: Settings; devices: string[]; status: AppEvent & { type: "status" } }

/** One subscription for the app's lifetime; Rust pushes every change (no polling). */
export function subscribe(onEvent: (e: AppEvent) => void): Promise<Snapshot> {
  const ch = new Channel<AppEvent>();
  ch.onmessage = onEvent;
  return invoke<Snapshot>("subscribe", { onEvent: ch });
}

export const saveSettings = (settings: Settings) => invoke("set_settings", { settings });
export const selectDevice = (name: string | null) => invoke("select_device", { name });
export const panic = () => invoke("panic");
export const injectMidi = (bytes: number[]) => invoke("inject_midi", { bytes });

export const appReady = () => invoke("app_ready");
export const perfSample = (t_us: number) => invoke<number>("perf_sample", { tUs: t_us });
export const getFlags = () => invoke<{ bench: boolean; startup_ms: number | null }>("get_flags");
export const benchRun = (cycles: number) => invoke("bench_run", { cycles });
export const benchReport = (text: string) => invoke("bench_report", { text });
export const audioTestTone = () => invoke("audio_test_tone");
export const audioRefresh = () => invoke("audio_refresh");
export const vstRescan = (force: boolean) => invoke("vst_rescan", { force });
export const vstOpenGui = () => invoke("vst_open_gui");
