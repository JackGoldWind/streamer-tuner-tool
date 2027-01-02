import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { t } from "./i18n";

export type Role = "Obs" | "Game" | "VrStreamer" | "VrRuntime" | "Other";
export type Mode = "FlatOff" | "FlatStream" | "VrOff" | "VrStream";
export const MODES: Mode[] = ["FlatOff", "FlatStream", "VrOff", "VrStream"];

export interface ProcUsage {
  role: Role;
  exe: string;
  gpu_3d_pct: number;
  gpu_encode_pct: number;
  vram_mb: number;
  cpu_pct: number;
  ram_mb: number;
}
export interface GpuGlobal {
  vram_used_mb: number;
  vram_total_mb: number;
  /** `null` en AMD e Intel. */
  temp_c: number | null;
  /** `null` si Windows no enseña el motor de codificar. */
  encoder_pct: number | null;
  gpu_pct: number;
}
export interface ObsStats {
  output_skipped_frames: number;
  output_total_frames: number;
  render_skipped_frames: number;
  render_total_frames: number;
  stream_dropped_frames: number | null;
  stream_total_frames: number | null;
  active_fps: number;
  output_fps: number;
  render_ms?: number | null;
  streaming: boolean;
  recording: boolean;
  replay_buffer?: boolean | null;
  encoder: string | null;
  scene: string | null;
  vertical?: VerticalStatus | null;
  /** Nombres de las salidas de Aitum en marcha. */
  multi?: string[];
  vertical_streams?: string[];
}
export interface VerticalStatus {
  streaming: boolean;
  recording: boolean;
  backtrack: boolean;
  virtual_camera: boolean;
}
export interface HeadsetStats {
  fps: number;
  dropped_pct: number;
  reprojected_pct: number;
}
export interface Snapshot {
  t_ms: number;
  procs: ProcUsage[];
  gpu: GpuGlobal | null;
  obs: ObsStats | null;
  game_fps: number | null;
  game_frametime_ms: number | null;
  headset: HeadsetStats | null;
  system?: SystemStats | null;
}
export interface SystemStats {
  cpu_pct: number;
  cpu_core_pct: number;
  ram_used_mb: number;
  ram_total_mb: number;
}
export interface SeriesStats {
  avg: number;
  p95: number;
  max: number;
  n: number;
}
export interface Recommendation {
  id: string;
  kind: string;
  evidence: string;
  action_key: string;
}
export interface SessionSummary {
  mode: Mode;
  vram_pct: SeriesStats | null;
  encoder_pct: SeriesStats | null;
  obs_dropped_pct: number | null;
  obs_skipped_pct: number | null;
  obs_render_lag_pct: number | null;
  obs_output_fps: number | null;
  obs_encoder: string | null;
  vr_streamer_encode_pct: number | null;
  game_fps: SeriesStats | null;
  headset: HeadsetStats | null;
  role_usage: ProcUsage[];
  vertical_active?: boolean | null;
  /** Qué codificaba OBS en la prueba; sin dato si no hubo lecturas. Vacío = parado. */
  obs_outputs?: string[] | null;
  detail?: Detail;
}
/** Vacío en pruebas guardadas antes de la 0.2.2. */
export interface Detail {
  cpu_pct?: SeriesStats | null;
  cpu_core_pct?: SeriesStats | null;
  ram_pct?: SeriesStats | null;
  gpu_pct?: SeriesStats | null;
  game_frametime_ms?: SeriesStats | null;
  obs_fps_avg?: number | null;
  obs_fps_min?: number | null;
  obs_render_ms?: SeriesStats | null;
  lag?: LagDetail | null;
}
export interface LagDetail {
  seconds: number;
  worst_at_s: number;
  worst_pct: number;
}
export interface GameSession {
  id: string;
  game_exe: string;
  mode: Mode;
  started_at: string;
  duration_s: number;
  incomplete: boolean;
  summary: SessionSummary;
  recommendations: Recommendation[];
  /** Ajustes de OBS en la prueba; falta en las anteriores a la 0.5.0. */
  obs_setup?: ObsSetup | null;
  /** Ajustes del juego en la prueba; falta en las anteriores a la 0.16. */
  played?: { profile: string | null; setup: GameSetup; screen: [number, number] | null; nvidia?: NvSetup | null; public?: boolean } | null;
}
/** `null`: el usuario no lo dijo. */
export interface GameSetup {
  quality: "low" | "medium" | "high" | "ultra" | null;
  upscale: "native" | "quality" | "balanced" | "performance" | "ultra" | null;
  framegen: boolean;
  mods: "none" | "textures" | "graphics" | "performance" | "other" | null;
}
/** Valor de cada ajuste de NVIDIA (lista en nvidia.ts). `null`: uno que la app no conoce y no toca. */
export type NvSetup = Record<string, string | number | null>;
export interface NvState {
  profile: string | null;
  shared: boolean;
  setup: NvSetup;
  /** Los que son propios del juego; el resto sale de los generales. */
  own: string[];
  /** Ajustes ocultos sin tocar que ya traen valor, de NVIDIA o de los generales. `null`: uno que la app no conoce. */
  given: NvSetup;
  /** Los que cambió la app y puede devolver a como estaban. */
  changed: string[];
  rebar: boolean | null;
}
/** Perfil local de un juego. */
export interface GameProfile {
  id: string;
  name: string;
  game: string;
  stream: boolean;
  vr: boolean;
  setup: GameSetup;
  note: string;
  obs: StreamPlan | null;
  nvidia?: NvSetup | null;
  /** Fila de la comunidad de la que salió. */
  from: { kind: "stream" | "play"; combo: string } | null;
  vote: boolean | null;
}
export interface Baseline {
  taken_at: string;
  scene: string | null;
  encoder: string | null;
  obs_usage: ProcUsage;
  samples: number;
  vertical_active?: boolean | null;
}
export interface Environment {
  gpu_name: string;
  vram_total_mb: number;
  obs_installed: boolean;
  obs_websocket_config: boolean;
  virtual_desktop_installed: boolean;
  meta_link_installed: boolean;
  steamvr_installed: boolean;
  rtss_running: boolean;
}
export interface WindowedProcess {
  pid: number;
  exe: string;
  title: string;
}
export type ObsState = "connected" | "not_running" | "auth_failed" | "not_configured";
export interface SessionProgress {
  kind: "baseline" | "test" | "idle";
  elapsed_s: number;
  total_s: number;
}

export type ConnectionMode = "VirtualDesktop" | "LinkCable" | "AirLink" | "SteamLink";
export type RuntimeKind = "VirtualDesktop" | "Meta" | "SteamVr" | "Other";
export type Cost = "Free" | "Paid" | "Unknown";
export interface ModeSpec {
  mode: ConnectionMode;
  wireless: boolean;
  requires: string[];
  openxr: RuntimeKind;
  conflicts: string[];
  steps: string[];
  cost: Cost;
  price_key: string | null;
}
export interface HeadsetProfile {
  id: string;
  name_key: string;
  per_eye: [number, number];
  refresh_hz: number[];
  codecs: string[];
  modes: ModeSpec[];
}
export interface VrSettings {
  headset: string | null;
  mode: ConnectionMode | null;
  openxr_undo: string | null;
}
export interface ModeAdvice {
  mode: ConnectionMode | null;
  reason_key: string;
  cost: Cost;
  free_alternative: ConnectionMode | null;
}
export type CheckStatus = "Ok" | "Fail" | "Manual";
export type Fix =
  | { type: "None"; value?: null }
  | { type: "SetOpenXr"; value: string }
  | { type: "CloseProgram"; value: string }
  | { type: "Guided"; value: string };
export interface Check {
  id: string;
  status: CheckStatus;
  evidence: string | null;
  fix: Fix;
}
export interface ConnectionReport {
  advice: ModeAdvice;
  mode: ConnectionMode | null;
  checks: Check[];
  env: { connection: DetectedConnection | null };
}
export interface VerticalConfig {
  width: number;
  height: number;
  stream_encoder: string | null;
  stream_bitrate_kbps: number | null;
  record_encoder: string | null;
  record_bitrate_kbps: number | null;
  backtrack_enabled: boolean;
  backtrack_seconds: number | null;
}

export type NativeVr = "VrOnly" | "VrSupported";
export type SupportKind = "Native" | "SpecificMod" | "UniversalMod" | "Unknown";
export type UniversalKind = "Uuvr" | "Uevr";
export type Symptom = "UpsideDown" | "NoControls" | "BlackInHeadset" | "Stutter" | "NoVr" | "Crash";
export interface ModRef {
  id: string;
  title: string;
  author: string;
  website: string;
  source: "Own" | "RaiPal";
  motion_controls: boolean | null;
  cost: Cost;
  price_key: string | null;
  installable: boolean;
  guide_steps: string[];
}
export interface UniversalPick {
  kind: UniversalKind;
  mods: ModRef[];
  tested_config: boolean;
}
export interface EngineInfo {
  engine: "GameMaker" | "Unity" | "Godot" | "Unreal";
  version: [number, number, number] | null;
}
export interface VrSupport {
  kind: SupportKind;
  native: NativeVr | null;
  specific: ModRef[];
  universal: UniversalPick | null;
  engine: EngineInfo | null;
}
export interface UniversalTraits {
  kind: UniversalKind;
  motion_controls: boolean | null;
  needs_steamvr: boolean;
  detect_names: string[];
}
export interface Loader {
  target: string;
  rai_pal: boolean;
  enabled: boolean;
  health: "Ok" | "TargetMissing" | "TargetInTemp";
  in_temp: boolean;
}
export interface LoadedMod {
  name: string;
  version: string | null;
}
export interface LogFacts {
  mods: LoadedMod[];
  openvr: boolean;
  openxr: boolean;
  unknown_controllers: boolean;
  modified: string | null;
}
export interface ModState {
  loader: Loader | null;
  plugins: string[];
  log: LogFacts | null;
}
export interface VrDbStatus {
  age_hours: number | null;
  mods: number;
  skipped: number;
}
export interface GameHit {
  app_id: string | null;
  name: string;
  installed: boolean;
  support: VrSupport;
  universal_traits: UniversalTraits | null;
}
export interface SearchResult {
  offline: boolean;
  hits: GameHit[];
}
export type LiveConnection = "SteamLink" | "MetaLink" | "VirtualDesktop" | "Other";
export interface DetectedConnection {
  kind: LiveConnection;
  driver: string;
  hmd: string;
  logged_at: string | null;
  file_modified: string | null;
}
export interface ConnResult {
  mode: ConnectionMode;
  works: boolean;
  at: string;
}
export interface GameConnection {
  chosen: ConnectionMode | null;
  results: ConnResult[];
}
export interface ConnOption {
  mode: ConnectionMode;
  cost: Cost;
  price_key: string | null;
  supported: boolean | null;
  installed: boolean;
  result: ConnResult | null;
  proposed: boolean;
  checks: Check[];
}
export interface ConnOptions {
  game: GameConnection;
  options: ConnOption[];
  connection: DetectedConnection | null;
}
export interface CrashFacts {
  module: string | null;
  managed_frame: string | null;
  controllers_reconnected: boolean;
  eye_texture_error: boolean;
  memory_used_pct: number | null;
  happened_at: string | null;
  newer_than_log: boolean;
  /** Se conoce la fecha del último arranque del juego. */
  log_date_known: boolean;
}
export type StepAction =
  | { CloseProgram: { exe: string } }
  | { SetOpenXr: { manifest: string } }
  | { DisableRaiPalLoader: { dll: string } }
  | { ApplyPreset: { preset_id: string } };
export interface SetupStep {
  id: string;
  kind: { Auto: StepAction } | "Manual";
  text_key: string;
  evidence: string | null;
  done: boolean | null;
  substeps: string[];
  suggested: ConnectionMode | null;
}
export type ChangeOp = { WriteCfg: { path: string } } | { Rename: { from: string; to: string } };
export interface Change {
  id: string;
  game_exe: string;
  step_id: string;
  op: ChangeOp;
  at: string;
  after_sha256: string | null;
  undone: boolean;
}
export type CfgKind = "Bool" | "Text" | { Int: { min: number | null; max: number | null } } | { Float: { min: number | null; max: number | null } } | { Choice: string[] };
export interface CfgEntry {
  section: string;
  key: string;
  value: string;
  default: string | null;
  description: string;
  kind: CfgKind;
  line: number;
}
export interface CfgFile {
  name: string;
  entries: CfgEntry[];
  modified: string | null;
}
export interface GameVrReport {
  steam: { app_id: string; name: string; install_dir: string } | null;
  support: VrSupport;
  state: ModState;
  loaded_is_worse: boolean;
  universal_traits: UniversalTraits | null;
  loaded_detect_names: string[];
  crash: CrashFacts | null;
  connection: DetectedConnection | null;
}
export interface IssueMatch {
  id: string;
  explain_key: string;
  solution_key: string;
  weight: number;
}
export interface Diagnosis {
  symptom: Symptom;
  matches: IssueMatch[];
  facts: string[];
}

export const listHeadsets = () => invoke<HeadsetProfile[]>("list_headsets");
export const vrSettings = () => invoke<VrSettings>("vr_settings");
export const setHeadset = (id: string) => invoke<VrSettings>("set_headset", { id });
export const setMode = (mode: ConnectionMode) => invoke<VrSettings>("set_mode", { mode });
/** `game`: si ese juego tiene su propia conexión elegida, se comprueba esa. */
export const connectionReport = (game: string | null = null) => invoke<ConnectionReport>("connection_report", { game });
export const applyOpenxr = (path: string) => invoke<void>("apply_openxr", { path });
export const undoOpenxr = () => invoke<void>("undo_openxr");
export const closeProgram = (exe: string, game: string | null = null) => invoke<void>("close_program", { exe, game });
export const gameConnection = (exe: string) => invoke<GameConnection>("game_connection", { exe });
export const connectionOptions = (exe: string) => invoke<ConnOptions>("connection_options", { exe });
export const chooseConnection = (exe: string, mode: ConnectionMode) => invoke<void>("choose_connection", { exe, mode });
export const markConnection = (exe: string, mode: ConnectionMode, works: boolean | null) =>
  invoke<void>("mark_connection", { exe, mode, works });
export const applyConnectionFix = (exe: string, mode: ConnectionMode, checkId: string) =>
  invoke<void>("apply_connection_fix", { exe, mode, checkId });
export const openConnectionProgram = (mode: ConnectionMode) => invoke<void>("open_connection_program", { mode });
export const vrDbStatus = () => invoke<VrDbStatus>("vr_db_status");
export const refreshVrDb = () => invoke<VrDbStatus>("refresh_vr_db");
export const searchGames = (term: string) => invoke<SearchResult>("search_games", { term });
export const gameVrReport = (exe: string) => invoke<GameVrReport>("game_vr_report", { exe });
export const diagnoseGame = (exe: string, symptom: Symptom) =>
  invoke<Diagnosis>("diagnose_game", { exe, symptom });
export const setupReport = (exe: string) => invoke<SetupStep[]>("setup_report", { exe });
export const applySetupStep = (exe: string, stepId: string) =>
  invoke<SetupStep[]>("apply_setup_step", { exe, stepId });
export const setupRemove = (exe: string) => invoke<string[]>("setup_remove", { exe });
export const listChanges = (exe: string) => invoke<Change[]>("list_changes", { exe });
export const undoChange = (id: string) => invoke<void>("undo_change", { id });
export const modConfig = (exe: string) => invoke<CfgFile[]>("mod_config", { exe });
export const setModConfig = (exe: string, file: string, section: string, key: string, value: string) =>
  invoke<CfgFile[]>("set_mod_config", { exe, file, section, key, value });
export const resetModConfig = (exe: string, file: string, section: string, key: string) =>
  invoke<CfgFile[]>("reset_mod_config", { exe, file, section, key });
export const openModPage = (url: string) => invoke<void>("open_mod_page", { url });
export const liveConnection = () => invoke<DetectedConnection | null>("live_connection");
export const verticalInfo = () => invoke<VerticalConfig | null>("vertical_info");

export const detectEnvironment = () => invoke<Environment>("detect_environment");
export const obsConnect = (host: string, port: number, password: string) =>
  invoke<void>("obs_connect", { host, port, password });
export const setGame = (exe: string | null, pid: number | null) =>
  invoke<void>("set_game", { exe, pid });
export const getGame = () => invoke<string | null>("get_game");
export interface ObsSettings {
  host: string;
  port: number;
}
export const obsSettings = () => invoke<ObsSettings>("obs_settings");
export const obsState = () => invoke<ObsState>("obs_state");
export const startBaseline = () => invoke<void>("start_baseline");
export const startTest = (gameExe: string, pid: number | null, mode: Mode, durationS: number, profile: string | null) =>
  invoke<void>("start_test", { gameExe, pid, mode, durationS, profile });
export const sessionProgress = () => invoke<SessionProgress>("session_progress");
export type EncoderFamily = "nvenc" | "amf" | "qsv" | "x264" | "other";
export interface Encode {
  target: string;
  name: string;
  encoder: string;
  family: EncoderFamily;
  preset: string | null;
  bitrate_kbps: number | null;
  tune?: string | null;
  profile?: string | null;
  multipass: boolean;
  lookahead: boolean;
  sends: number;
  editable: boolean;
}
export interface Finding {
  id: string;
  level: "warn" | "info";
  value: string;
}
export interface ObsSetup {
  video: ObsReport["video"];
  encodes: Encode[];
}
export interface OutputRef {
  id: string;
  name: string;
  enabled: boolean;
}
export interface EncoderGroup {
  target: string;
  encoder: string;
  preset: string | null;
  bitrate_kbps: number | null;
  outputs: OutputRef[];
}
export interface ObsReport {
  video: { base: [number, number]; output: [number, number]; fps: number | null } | null;
  profile: string;
  obs_running: boolean;
  encodes: Encode[];
  groups: EncoderGroup[];
  available: string[];
  findings: Finding[];
  scene: { scene: string; heavy: { name: string; kind: string; heavy_filters: number }[]; hidden_browsers: string[] } | null;
  browsers: { processes: number; cpu_pct: number; ram_mb: number } | null;
}
export interface ObsBackup {
  id: string;
  name: string;
  profile: string;
  at: string;
}
export interface CodecChange {
  target: string;
  encoder: string;
  preset: string;
  bitrate_kbps: number;
}
export interface StreamPlan {
  encoder: "nvenc" | "amf" | "qsv";
  height: number;
  fps: number;
  preset: string;
  bitrate_kbps: number;
  tune: string;
  vertical: { preset: string; bitrate_kbps: number } | null;
}
/** Lo que baja OBS al ocultar una fuente; `*_noise` es lo que varía la medida sola. */
export interface SourceCost {
  scene: string;
  item_id: number;
  name: string;
  kind: string;
  ms: number;
  ms_noise: number;
  gpu: number | null;
  gpu_noise: number | null;
  cpu: number | null;
}
export interface MeasureProgress {
  /** "running", "done", "stopped" o un código de error. */
  state: string;
  done: number;
  total: number;
  current: string;
  rows: SourceCost[];
}
export interface DvrState {
  on: boolean;
  background: boolean;
  can_restore: boolean;
}
export interface SavedSettings {
  /** Vacío: los predeterminados. */
  game: string;
  at: string;
  setup: ObsSetup | null;
  current: boolean;
}
export interface TuneRung {
  height: number;
  preset: string;
}
export interface TuneRow extends TuneRung {
  lag: number | null;
  skipped: number | null;
  encoder: number | null;
  game_fps: number | null;
  reprojection: number | null;
  /** `null`: va fluido. */
  reason: string | null;
}
export interface TuneProgress {
  /** "running", "restoring", "done", "stopped" o un código de error. */
  state: string;
  current: TuneRung | null;
  rows: TuneRow[];
  best: TuneRung | null;
  restored: boolean;
}
export const obsSaved = () => invoke<SavedSettings[]>("obs_saved");
export const obsSavedSet = (game: string) => invoke<void>("obs_saved_set", { game });
export const obsSavedRemove = (game: string) => invoke<void>("obs_saved_remove", { game });
export const obsSavedApply = (game: string) => invoke<void>("obs_saved_apply", { game });
export const obsTuneStart = (rungs: TuneRung[], start: number, gameExe: string, pid: number) =>
  invoke<void>("obs_tune_start", { rungs, start, gameExe, pid });
export const obsTuneApply = (rung: TuneRung) => invoke<void>("obs_tune_apply", { rung });
export const obsReplay = (vertical: boolean, on: boolean) => invoke<void>("obs_replay", { vertical, on });
export const onObsTune = (fn: (p: TuneProgress) => void) => listen<TuneProgress>("obs_tune", (e) => fn(e.payload));
export const obsApplyPlan = (plan: StreamPlan) => invoke<void>("obs_apply_plan", { plan });
export const obsMeasureStart = () => invoke<void>("obs_measure_start");
export const obsMeasureStop = () => invoke<void>("obs_measure_stop");
export const obsSourceVisible = (scene: string, itemId: number, visible: boolean) =>
  invoke<void>("obs_source_visible", { scene, itemId, visible });
export const onObsMeasure = (fn: (p: MeasureProgress) => void) =>
  listen<MeasureProgress>("obs_measure", (e) => fn(e.payload));
/** `peak_db` es `null` si el micrófono no está en la escena actual. */
export interface Precheck {
  mics: { name: string; muted: boolean; peak_db: number | null }[];
  /** Disco donde graba OBS. */
  disk: { name: string; free_gb: number } | null;
}
/** Tarda unos segundos: escucha el micrófono. */
export const runPrecheck = () => invoke<Precheck>("precheck");
export const liveAlert = (title: string, body: string, toast: boolean) => invoke<void>("live_alert", { title, body, toast });
export interface Tweak {
  id: string;
  /** "1", "0", el plan de energía o "" si lo decide Windows. */
  value: string;
  best: string | null;
  changed: boolean;
}
export interface WindowsState {
  tweaks: Tweak[];
  plans: [string, string][];
  /** Sin `id`, solo lo cambia un administrador. */
  startup: { id: string | null; name: string; on: boolean }[];
  screens: { width: number; height: number; hz: number; max_hz: number }[];
  memory: { ddr: number | null; sticks: number; speed: number } | null;
  hags: boolean | null;
  isolation: boolean | null;
}
export const windowsState = () => invoke<WindowsState>("windows_state");
export const windowsSet = (values: Record<string, string>) => invoke<WindowsState>("windows_set", { values });
export const windowsBack = (id: string) => invoke<WindowsState>("windows_back", { id });
export const startupSet = (id: string, on: boolean) => invoke<WindowsState>("startup_set", { id, on });
export const windowsPage = (id: string) => invoke<void>("windows_page", { id });
export interface VrSetting {
  id: string;
  value: number;
  original: number;
  switch: boolean;
  min: number;
  max: number;
  changed: boolean;
}
export interface VrTune {
  running: boolean;
  settings: VrSetting[];
  games: { id: string; name: string; scale: number; changed: boolean }[];
  /** Resolución que SteamVR pondría sola, en tanto por uno. */
  auto_scale: number | null;
  refresh: number[];
  debug_tool: boolean;
}
export const vrTune = () => invoke<VrTune>("vr_tune");
export const vrTuneSet = (values: Record<string, number>) => invoke<VrTune>("vr_tune_set", { values });
export const vrTuneBack = () => invoke<VrTune>("vr_tune_back");
export const vrDebugTool = () => invoke<void>("vr_debug_tool");
export const gameDvrState = () => invoke<DvrState>("game_dvr_state");
export const gameDvrSet = (off: boolean) => invoke<DvrState>("game_dvr_set", { off });
export interface StreamOutput {
  id: string;
  name: string;
  frames: number;
  lagged_pct: number;
  dropped_pct: number;
  cuts: number;
}
export interface EncoderUsed {
  preset: string | null;
  bitrate_kbps: number | null;
  width: number | null;
  height: number | null;
}
export interface StreamReport {
  started: string;
  duration_s: number;
  end: "ok" | "live" | "lost" | "hang" | "crash";
  outputs: StreamOutput[];
  skipped_pct: number | null;
  main: EncoderUsed | null;
  vertical: EncoderUsed | null;
  game: string | null;
}
export interface PcAdvice {
  id: string;
  warn: boolean;
  value: string;
}
export interface PcReport {
  info: {
    cpu: string | null;
    cores: number | null;
    threads: number | null;
    ram_gb: number | null;
    gpu: string | null;
    vram_gb: number | null;
    driver: string | null;
    pcie: [number, number] | null;
    game_mode: boolean | null;
    hags: boolean | null;
    plan: string | null;
    disks: { name: string; free_gb: number; total_gb: number }[];
    gpu_errors: number | null;
    gpu_error_last: string | null;
    obs_failures: number;
  };
  advice: PcAdvice[];
}
/** Tiempos en nanosegundos por frame. */
export interface TimedSource {
  uid: string;
  name: string;
  kind: "input" | "filter" | "transition" | "scene";
  label: string;
  parent: string | null;
  active: boolean;
  showing: boolean;
  tick: number;
  cpu: number;
  gpu: number;
  times: number;
}
export interface ObsProfile {
  frame_ns: number;
  sources: TimedSource[];
}
export const obsProfilerSetup = () => invoke<string>("obs_profiler_setup");
export const obsProfilerRead = () => invoke<ObsProfile | null>("obs_profiler_read");
export const appVersion = () => getVersion();
export interface Tool {
  exe: string;
  count: number;
  cpu_pct: number;
  ram_mb: number;
}
/** `null` la primera vez: aún no hay con qué comparar. */
export const toolsReport = () => invoke<Tool[] | null>("tools_report");
/** Versión publicada más nueva que esta, o `null`. */
/** Idioma elegido en el instalador. */
export const installerLang = () => invoke<"es" | "en" | null>("installer_lang");
export const newVersion = () => invoke<string | null>("new_version");
export const openLink = (name: "kofi" | "repo" | "releases" | "issues") => invoke<void>("open_link", { name });
export interface StutterHitch {
  at: string;
  kind: "stutter" | "judder" | "audio" | "desktop";
  ms: number;
  program: string | null;
  cause: string;
  who: string | null;
  sure_pct: number;
  others: [string, number][];
  evidence: { event: string; module: string; ms: number; at_ms: number }[];
}
export interface StutterFluency {
  frames: number;
  fps: number;
  low1: number | null;
  low01: number | null;
  worst_ms: number;
  lost_ms: number;
  minor: number;
  every_s: number | null;
}
export interface StutterReport {
  started: string;
  general: boolean;
  game: string | null;
  stutters: number;
  judder: number;
  audio: number;
  loading: number;
  worst_ms: number;
  fluency: StutterFluency | null;
  programs: { name: string; count: number; total_ms: number }[];
  background: { name: string; count: number; total_ms: number }[];
  causes: { id: string; count: number; total_ms: number; worst_ms: number; who: string | null }[];
  recent: StutterHitch[];
  partial: boolean;
}
export interface StutterOptions {
  general: boolean;
  preset: "conservative" | "balanced" | "competitive" | "forensic";
  audio: boolean;
  judder: boolean;
  loading: boolean;
}
export const stutterStart = (options: StutterOptions) => invoke<void>("stutter_start", { options });
export const stutterWindow = () => invoke<void>("stutter_window");
export const stutterStop = () => invoke<void>("stutter_stop");
export const stutterStatus = () => invoke<{ running: boolean; failed: boolean; report: StutterReport | null }>("stutter_status");
/** Media de unos 10 s durante un directo. */
export interface LivePoint {
  t: number;
  fps: number | null;
  fps_min: number | null;
  vr_fps: number | null;
  gpu: number | null;
  vram: number | null;
  core: number | null;
  temp: number | null;
  encoder: number | null;
  lag: number | null;
  skipped: number | null;
  dropped: number | null;
  scene: string | null;
  loads: { exe: string; gpu: number }[];
}
export interface LiveHitch {
  /** Segundos desde el comienzo del directo. */
  t: number;
  kind: StutterHitch["kind"];
  ms: number;
  cause: string;
  who: string | null;
  program: string | null;
}
export interface LiveReport {
  id: string;
  started: string;
  duration_s: number;
  game: string | null;
  setup: ObsSetup | null;
  points: LivePoint[];
  /** Tirones de ese rato. `null`: no se estaban vigilando. */
  hitches: { seconds: number; total: number; list: LiveHitch[] } | null;
}
export interface StreamReports {
  recording_s: number | null;
  list: Pick<LiveReport, "id" | "started" | "duration_s" | "game">[];
}
/** Lo que les funciona a varios equipos, publicado en GitHub. */
export interface CommunityRow {
  game: string;
  gpu: string;
  vr: boolean;
  height: number;
  fps: number;
  vertical: boolean;
  pcs: number;
  stable: number;
  game_fps: number | null;
  bitrate: number | null;
  family: EncoderFamily | null;
  preset: string | null;
  quality: string | null;
  /** Cuántos de esos equipos usan mods. */
  modded: number;
  up: number;
  down: number;
}
/** Lo mismo para solo jugar. */
export interface PlayRow extends Pick<CommunityRow, "game" | "gpu" | "vr" | "pcs" | "up" | "down"> {
  width: number;
  height: number;
  quality: NonNullable<GameSetup["quality"]>;
  upscale: NonNullable<GameSetup["upscale"]>;
  framegen: boolean;
  mods: NonNullable<GameSetup["mods"]>;
  game_fps: number;
  game_low: number | null;
  gpu_pct: number | null;
  /** Los del archivo del juego, si alguien publicó su prueba. */
  settings?: Record<string, string> | null;
}
export interface Community {
  gpu: string;
  updated: string;
  pcs: number;
  rows: CommunityRow[];
  play: PlayRow[];
}
/** Todo lo que sale del PC al compartir una prueba con directo. */
export interface ShareRecord {
  rid: string;
  game: string;
  gpu: string;
  vram_gb: number | null;
  cpu: string | null;
  ram_gb: number | null;
  headset: string | null;
  vr: boolean;
  height: number;
  fps: number;
  family: EncoderFamily;
  preset: string | null;
  bitrate: number | null;
  vertical: boolean;
  quality: string | null;
  game_fps: number | null;
  game_low: number | null;
  lag: number;
  skipped: number;
  vram_pct: number | null;
  gpu_pct: number | null;
  minutes: number;
  mods: string | null;
}
/** Y de una prueba de solo jugar. */
export interface PlayRecord extends Pick<ShareRecord, "rid" | "game" | "gpu" | "vram_gb" | "cpu" | "ram_gb" | "headset" | "vr" | "game_fps" | "game_low" | "vram_pct" | "gpu_pct" | "minutes" | "quality" | "mods"> {
  width: number;
  height: number;
  upscale: string;
  framegen: boolean;
  public: boolean;
  settings: Record<string, string> | null;
}
/** Una prueba de solo jugar, lista para decidir si se publica. */
export interface ShareLook {
  why: "stream" | "short" | "obs" | "nvidia" | "screen" | "fps" | null;
  setup: GameSetup;
  fps: number | null;
  settings: Record<string, string> | null;
  /** Son los que tiene el juego ahora, no los de la prueba. */
  now: boolean;
  public: boolean;
  sent: boolean;
  enabled: boolean;
}
export interface ShareStatus {
  available: boolean;
  /** `null`: aún no se ha preguntado. */
  enabled: boolean | null;
  /** Ya había aceptado, pero ahora se comparte algo más. */
  renew: boolean;
  sent: number;
  /** Por programa, en minúsculas. */
  quality: Record<string, string>;
  mods: Record<string, string>;
}
export const community = () => invoke<Community>("community");
export const shareStatus = () => invoke<ShareStatus>("share_status");
export const sharePreview = () => invoke<(ShareRecord | PlayRecord)[]>("share_preview");
export const shareSet = (on: boolean) => invoke<void>("share_set", { on });
export const shareDetails = (game: string, quality: string | null, mods: string | null) => invoke<void>("share_details", { game, quality, mods });
export const shareVote = (id: string, ok: boolean) => invoke<void>("share_vote", { id, ok });
export const profilesList = () => invoke<GameProfile[]>("profiles_list");
export const profileSave = (profile: GameProfile) => invoke<GameProfile>("profile_save", { profile });
export type Store = "steam" | "epic" | "gog" | "ubisoft" | "ea" | "xbox" | "battle_net" | "riot" | "rockstar" | "minecraft" | "windows" | "added";
export interface InstalledGame {
  id: string;
  name: string;
  store: Store;
  /** Última partida, en segundos desde 1970; solo Steam lo dice. */
  played: number | null;
  /** Lo añadió el usuario, a mano o con su carpeta. */
  added: "hand" | "folder" | null;
}
/** `null`: se cerró la ventana sin elegir. */
export const gameAdd = () => invoke<{ id: string; name: string; known: boolean } | null>("game_add");
export const gamesAddFolder = () => invoke<number | null>("games_add_folder");
/** Sin nombre, lo quita de la lista. */
export const gameAddedSet = (id: string, name: string | null) => invoke<void>("game_added_set", { id, name });
export const gamesInstalled = () => invoke<InstalledGame[]>("games_installed");
/** Imagen que Steam guardó en el PC; vacío si no hay. */
export const gameCover = (id: string, wide: boolean) => invoke<ArrayBuffer>("game_cover", { id, wide });
/** Programas de ese juego, el más probable primero. */
export const gamePrograms = (id: string) => invoke<string[]>("game_programs", { id });
export const nvidiaState = (game: string) => invoke<NvState>("nvidia_state", { game });
/** Devuelve cuántos ajustes cambió. */
export const nvidiaSet = (game: string, setup: NvSetup) => invoke<number>("nvidia_set", { game, setup });
/** Devuelve cuántos dejó como estaban porque se cambiaron fuera de la app. */
export const nvidiaRestore = (game: string, key: string | null) => invoke<number>("nvidia_restore", { game, key });

/** Valor de cada ajuste del archivo de un juego (claves en gamefile.ts). */
export type FileSetup = Record<string, string>;
export interface FileField {
  key: string;
  value: string;
  /** De menos a más. Vacío: es un número entre `min` y `max`. */
  options: string[];
  /** Valores habituales; se puede escribir otro. */
  suggest: string[];
  min: number;
  max: number;
  /** 0 es «sin límite» o «lo decide el juego». */
  zero: boolean;
}
export interface FileState {
  id: string;
  name: string;
  engine: "unreal" | "cyberpunk" | "plain";
  fields: FileField[];
  /** Los que puso la app y siguen así. */
  changed: string[];
  /** Los que puso la app y después cambiaron por otro lado. */
  lost: string[];
  /** Lleva antitrampas: solo se mira. */
  locked: boolean;
  read_only: boolean;
  running: boolean;
  vram_gb: number | null;
}
export interface FileList {
  /** Todos los sitios con ajustes, el principal delante. Sin nombre, el Registro de Windows. */
  files: { id: string; file: string | null; n: number }[];
  /** El del programa pedido. */
  current: string | null;
  /** Lo señaló el usuario. */
  by_hand: boolean;
  /** Juego de Unreal que aún no ha creado su archivo. */
  unopened: boolean;
  /** Guarda sus ajustes en el Registro de Windows. */
  registry: boolean;
  /** Se sabe en qué carpeta los guarda. */
  folder: boolean;
  /** Tiene página en PCGamingWiki. */
  guide: boolean;
}
/** `game`: el elegido en la biblioteca, para encontrarlo por su carpeta. */
export const gamefilesList = (exe: string | null, game: string | null) => invoke<FileList>("gamefiles_list", { exe, game });
/** Abre el explorador para señalar el archivo. `false` si se cierra sin elegir. */
export const gamefilesPick = (exe: string, game: string | null) => invoke<boolean>("gamefiles_pick", { exe, game });
export const gamefilesForget = (exe: string, game: string | null) => invoke<void>("gamefiles_forget", { exe, game });
export const gamefilesFolder = (exe: string, game: string | null) => invoke<void>("gamefiles_folder", { exe, game });
export const gamefilesGuide = (game: string) => invoke<void>("gamefiles_guide", { game });
export const gamefilesState = (id: string) => invoke<FileState>("gamefiles_state", { id });
/** Cuántos ajustes cambió. */
export const gamefilesSet = (id: string, setup: FileSetup) => invoke<number>("gamefiles_set", { id, setup });
/** Cuántos se dejaron igual porque cambiaron fuera de la app. */
export const gamefilesRestore = (id: string, key: string | null) => invoke<number>("gamefiles_restore", { id, key });

// ---------- Mods ----------

export type ModId = "optiscaler" | "enabler" | "renodx";
/** Juego de la biblioteca y su programa. */
export type ModGame = { game: string; exe: string };
/** `options` vacío: es un número. `auto`: lo que trae el mod. `custom`: se cambió desde el propio mod. */
export type ModField = { key: string; options: string[]; min: number; max: number; value: string };
export type ModCard = { id: ModId; state: "none" | "installed" | "broken" | "by_hand"; version: string; blocked: "not_64" | "other" | "no_addon" | null; fields: ModField[]; name: string; names: string[]; quality: string; general: boolean; extra: boolean };
export type Anticheat = { names: string; seen: boolean };
/** Una versión que se puede poner. `daily`: compilación de cada día, sin revisar. */
export type ModVersion = { id: string; name: string; date: string; size: number; daily: boolean };
export type GameMods = { craft: boolean; folder: string; anticheat: Anticheat | null; tech: string[]; running: boolean; gpu: string | null; screen: { hdr: boolean; peak: number | null } | null; mods: ModCard[] };
export type ModProgress = { phase: string; done: number; total: number };
export const modsState = (g: ModGame) => invoke<GameMods>("mods_state", g);
export const modsInstall = (g: ModGame, what: ModId, want: { values: Record<string, string>; name: string | null; accept: boolean; version: string | null }) => invoke<void>("mods_install", { ...g, what, want });
export const modsSet = (g: ModGame, what: ModId, values: Record<string, string>) => invoke<void>("mods_set", { ...g, what, values });
/** Cuántos archivos se dejaron porque ya no son los que puso la app. */
export const modsRemove = (g: ModGame, what: ModId) => invoke<number>("mods_remove", { ...g, what });
export const modsVersions = (g: ModGame) => invoke<{ id: ModId; list: ModVersion[] | null }[]>("mods_versions", g);
/** Todos los ajustes del archivo del mod. */
export const modsConfig = (g: ModGame, what: ModId) => invoke<ModSheet[]>("mods_config", { ...g, what });
export const modsConfigSet = (g: ModGame, what: ModId, values: Record<string, string>) => invoke<void>("mods_config_set", { ...g, what, values });
/** Lossless Scaling y Magpie: escalan cualquier juego desde fuera. */
export type Scaling = { lossless: "none" | "new" | "odd" | "ready"; lossless_on: boolean; profile: boolean; magpie: string | null; magpie_on: boolean };
export const scalingState = (g: ModGame) => invoke<Scaling>("scaling_state", g);
export const scalingConfig = (g: ModGame) => invoke<ModSheet[]>("scaling_config", g);
export const scalingConfigSet = (g: ModGame, values: Record<string, string>) => invoke<void>("scaling_config_set", { ...g, values });
export const scalingForget = (g: ModGame) => invoke<void>("scaling_forget", g);
export const scalingOpen = (what: "lossless" | "magpie") => invoke<void>("scaling_open", { what });
export const scalingPage = (what: "lossless" | "magpie") => invoke<void>("scaling_page", { what });
export const magpieVersions = () => invoke<ModVersion[]>("magpie_versions");
export const magpiePut = (version: string | null) => invoke<void>("magpie_put", { version });
export const magpieRemove = () => invoke<void>("magpie_remove");
export const modsProgress = () => invoke<ModProgress | null>("mods_progress");
export const modsCancel = () => invoke<void>("mods_cancel");
export const modsPage = (what: ModId) => invoke<void>("mods_page", { what });
export const modsFolder = (g: ModGame) => invoke<void>("mods_folder", g);

export type PackRow = { id: string; name: string; on: boolean; added: string; count: number; replaced: number; beaten_by: string[]; configs: string[]; picture: boolean; source: string; broken: boolean; used: { state: "off" | "wait" | "yes" | "no"; when: string; count: number; of: number } | null };
export type DiskKind = "network" | "usb" | "hdd" | "ssd" | "nvme";
export type ModPlace = { links: boolean; app: boolean; folder: string; game_disk: DiskKind | null; mods_disk: DiskKind | null; same: boolean; symlinks: boolean };
export type Packs = { place: ModPlace; profiles: { id: string; name: string; count: number }[]; active: string | null; mods: PackRow[]; changed: boolean; tools: KitTool[]; reloaded: ModManager | null; anticheat: Anticheat | null; craft: Craft | null };
/** Minecraft: los mods dependen de su versión y de su cargador. */
export type Craft = { kind: "java" | "bedrock" | "unopened"; version: string | null; loader: string | null };
export type PackPlace = { folder: string; sure: boolean; count: number; replaces: string[]; replaced: number; clashes: string[]; blocked: boolean };
export type PackPreview = { name: string; picture: boolean; parts: string[]; labels: string[]; part: string | null; places: PackPlace[]; programs: number; guided: boolean; needs: string | null; source: string; reloaded: boolean };
export type KitTool = { id: string; name: string; how: "inside" | "app" | "setup" | "page"; state: "none" | "put" | "off" | "there"; version: string | null; main: boolean; opens: boolean };
export type ReloadedMod = { id: string; name: string; author: string; version: string; on: boolean; missing: string[]; picture: boolean; codes: boolean; used_by: string[]; settings: boolean };
/** El gestor que ya lleva los mods de un juego. `loads`: cuándo los carga el juego. */
export type ModManager = { kind: "reloaded" | "samanager" | "hedge"; installed: boolean; loads: "always" | "with" | "no"; unreadable: boolean; mods: ReloadedMod[]; helpers: { id: string; name: string }[] };
export type ModItem = { key: string; name: string; help: string; group: string; kind: "bool" | "int" | "float" | "text" | "choice"; value: string; normal: string | null; auto: string; options: { value: string; name: string }[]; min: number | null; max: number | null };
export type ModSheet = { file: string; title: string; unreadable: boolean; items: ModItem[] };
export const reloadedConfig = (id: string) => invoke<ModSheet[]>("reloaded_config", { id });
export const reloadedConfigSet = (g: ModGame, id: string, file: string, values: Record<string, string>) => invoke<void>("reloaded_config_set", { ...g, id, file, values });
export const kitPut = (g: ModGame, id: string, accept: boolean) => invoke<void>("kit_put", { ...g, id, accept });
export const kitOpen = (g: ModGame, id: string) => invoke<void>("kit_open", { ...g, id });
/** Sin número, los apaga todos. */
export const reloadedSwitch = (g: ModGame, id: string | null, on: boolean, accept: boolean) => invoke<void>("reloaded_switch", { ...g, id, on, accept });
export const reloadedImage = (id: string) => invoke<ArrayBuffer>("reloaded_image", { id });
export type Shaders = { installed: boolean; listed: boolean; status: "unsupported" | "needs_recording" | "ready" | "warmed" | "stale"; count: number | null; seconds: number | null; bytes: number | null; recorder: boolean; can_record: boolean; recording: number; auto: boolean; recorders: number; first: boolean; stray: number };
export const shadersState = (game: string) => invoke<Shaders>("shaders_state", { game });
export const shadersWarm = (g: ModGame) => invoke<void>("shaders_warm", g);
export const shadersByHand = (g: ModGame) => invoke<void>("shaders_by_hand", g);
export const shadersRecord = (g: ModGame, on: boolean, accept: boolean) => invoke<void>("shaders_record", { ...g, on, accept });
export const launchWays = (game: string, exe: string | null) => invoke<{ mods: boolean }>("launch_ways", { game, exe });
export const launch = (game: string, exe: string | null, mods: boolean) => invoke<void>("launch", { game, exe, mods });
export const packsList = (g: ModGame) => invoke<Packs>("packs_list", g);
export const packsPick = (g: ModGame) => invoke<PackPreview | null>("packs_pick", g);
export const packsPreview = (g: ModGame, part: string | null) => invoke<PackPreview>("packs_preview", { ...g, part });
export const packsDrop = () => invoke<void>("packs_drop");
export const packsAdd = (g: ModGame, name: string, part: string | null, folder: string, accept: boolean) => invoke<void>("packs_add", { ...g, name, part, folder, accept });
export const packsDo = (g: ModGame, id: string, act: "on" | "off" | "earlier" | "later" | "remove" | "watch", accept: boolean) => invoke<void>("packs_do", { ...g, id, act, accept });
/** Cuántos archivos se dejaron porque ya no son los que puso la app. */
export const packsVanilla = (g: ModGame) => invoke<number>("packs_vanilla", g);
export const packsConfig = (g: ModGame, id: string, file: string) => invoke<void>("packs_config", { ...g, id, file });
export const packsPlacePick = (g: ModGame) => invoke<ModPlace | null>("packs_place_pick", g);
export const packsPlaceSet = (g: ModGame, links: boolean, to: "keep" | "app" | "picked") => invoke<void>("packs_place_set", { ...g, links, to });
export const packsDevelopers = () => invoke<void>("packs_developers");
export const packsWear = (g: ModGame, id: string, accept: boolean) => invoke<void>("packs_wear", { ...g, id, accept });
export const packsProfileNew = (g: ModGame, name: string, blank: boolean) => invoke<void>("packs_profile_new", { ...g, name, blank });
export const packsProfileDrop = (g: ModGame, id: string) => invoke<void>("packs_profile_drop", { ...g, id });
/** Vacía si no hay. Sin número, la del que se está añadiendo. */
export const packsImage = (g: ModGame, id: string) => invoke<ArrayBuffer>("packs_image", { ...g, id });
export const packsImagePick = (g: ModGame, id: string) => invoke<boolean>("packs_image_pick", { ...g, id });
export const packsTool = (id: string) => invoke<void>("packs_tool", { id });

export type ModFound = { id: number; name: string; summary: string; author: string; version: string; downloads: number; likes: number; updated: string; adult: boolean; slug: string | null; count: number; bytes: number; pic: boolean; needs: ModNeed[] };
/** Lo que pide un mod, según su página. */
export type ModNeed = { from: "nexus" | "gamebanana" | "tool" | "store" | "else"; id: number; tool: string | null; name: string; notes: string };
export type ModAbout = { summary: string; needs: ModNeed[] };
export const modNeeds = (game: string, called: string | null, site: string | null, sources: string[]) => invoke<{ site: string; mods: Record<string, ModAbout> }>("mod_needs", { game, called, site, sources });
export type ModPage = { games: { domain: string; name: string; mods: number }[]; sure: boolean; total: number; per: number; mods: ModFound[] };
export type ModShop = "nexus" | "gamebanana" | "modrinth";
export type CraftWhat = "mod" | "resourcepack" | "shader";
export const modsearch = (shop: ModShop, game: string, called: string | null, site: string | null, words: string, order: string, page: number, adult: boolean, bundles: boolean, what: CraftWhat | null = null) => invoke<ModPage>("modsearch", { shop, game, called, site, words, order, page, adult, bundles, what });
export type CraftItem = { id: number; name: string; version: string; file: string; bytes: number; needed: boolean; what: CraftWhat };
/** Qué se bajaría de Modrinth, con lo que ese mod necesita. */
export const modrinthPlan = (g: ModGame, id: number) => invoke<CraftItem[]>("packs_modrinth_plan", { ...g, id });
export const modrinthGet = (g: ModGame, id: number, accept: boolean) => invoke<number>("packs_modrinth", { ...g, id, accept });
/** Ver sin difuminar las imágenes de adultos. */
export const modsearchClear = (on: boolean) => invoke<void>("modsearch_clear", { on });
export type BananaFile = { id: number; name: string; bytes: number; note: string; updated: string; clean: boolean };
export const bananaFiles = (id: number) => invoke<BananaFile[]>("banana_files", { id });
export const packsBanana = (g: ModGame, id: number, file: number, name: string) => invoke<PackPreview>("packs_banana", { ...g, id, file, name });
/** Un mod que acaba de aparecer en Descargas. */
export type Arrived = { name: string; bytes: number; sure: boolean; old: boolean };
export const downloadsWatch = (id: number) => invoke<void>("downloads_watch", { id });
export const downloadsLook = () => invoke<Arrived | null>("downloads_look");
/** Archivos arrastrados a la ventana: aquí solo llegan sus nombres. */
export type Dragged = { phase: "over" | "drop" | "leave"; names: string[] };
export const onModDrag = (fn: (d: Dragged) => void) => listen<Dragged>("mod_drag", (e) => fn(e.payload));
export const packsDropped = (g: ModGame, at: number) => invoke<PackPreview>("packs_dropped", { ...g, at });
export const packsTake = (g: ModGame, name: string, site: string) => invoke<PackPreview>("packs_take", { ...g, name, site });
export const modsearchImage = (key: string) => invoke<ArrayBuffer>("modsearch_image", { key });
export type OwnSite = { id: string; name: string };
export const modsites = () => invoke<OwnSite[]>("modsites");
export const modsitesAdd = (address: string) => invoke<void>("modsites_add", { address });
export const modsitesRemove = (id: string) => invoke<void>("modsites_remove", { id });
export const modsearchOpen = (game: string, place: "workshop" | "gamebanana" | "nexus" | "moddb" | "curseforge" | "thunderstore" | "github" | "bedrock" | "mcpedl" | "curse_minecraft" | "fabric" | { modrinth: { id: number } } | { mod: { site: string; id: number } } | { files: { site: string; id: number } } | { banana: { id: number } } | { pack: { site: string; slug: string } } | { own: { id: string } }) => invoke<void>("modsearch_open", { game, place });

export const profileRemove = (id: string) => invoke<void>("profile_remove", { id });
export const shareLook = (id: string, game: string | null) => invoke<ShareLook>("share_look", { id, game });
export const sharePublish = (id: string, game: string | null, setup: GameSetup, on: boolean) => invoke<void>("share_publish", { id, game, setup, on });
export const shareRun = () => invoke<number>("share_run");
export const shareForget = () => invoke<void>("share_forget");
export const streamReports = () => invoke<StreamReports>("stream_reports");
export const streamReport = (id: string) => invoke<LiveReport>("stream_report", { id });
export const streamReportRemove = (id: string) => invoke<void>("stream_report_remove", { id });
export const obsHistory = () => invoke<StreamReport[]>("obs_history");
export const pcReport = () => invoke<PcReport>("pc_report");
export const obsReport = (scene: string | null) => invoke<ObsReport>("obs_report", { scene });
export const obsBackups = () => invoke<ObsBackup[]>("obs_backups");
export const obsBackup = (name: string) => invoke<ObsBackup>("obs_backup", { name });
export const obsApply = (change: CodecChange) => invoke<void>("obs_apply", { change });
export const obsRestore = (id: string) => invoke<void>("obs_restore", { id });

/** Termina la prueba y guarda lo medido; el resultado llega por `session_done`. */
export const finishSession = () => invoke<void>("finish_session");
export const cancelSession = () => invoke<void>("cancel_session");
export const getBaseline = () => invoke<Baseline | null>("get_baseline");
export const recentSessions = () => invoke<GameSession[]>("recent_sessions");
export const listSessions = (gameExe: string) =>
  invoke<GameSession[]>("list_sessions", { gameExe });
export const listWindowedProcesses = () =>
  invoke<WindowedProcess[]>("list_windowed_processes");

export const onSnapshot = (fn: (s: Snapshot) => void) =>
  listen<Snapshot>("snapshot", (e) => fn(e.payload));
export const onSessionDone = (fn: (r: Baseline | GameSession) => void) =>
  listen<Baseline | GameSession>("session_done", (e) => fn(e.payload));
export const onSessionError = (fn: (code: string) => void) =>
  listen<string>("session_error", (e) => fn(e.payload));

export const isGameSession = (r: Baseline | GameSession): r is GameSession => "id" in r;

/** Qué vista arrancó la sesión en curso, para llevarle los errores que llegan por evento. */
export const sessionOwner: { kind: "baseline" | "test" | null } = { kind: null };

const KNOWN_ERRORS = ["tune_write", "tune_value", "vrt_none", "vrt_format", "vrt_running", "vrt_value", "vrt_write", "add_not_game", "add_folder", "add_name", "add_failed", "mod_config", "ls_running", "ls_never", "ls_format", "ls_none", "mg_running", "share_need", "share_setup", "share_unfit", "share_refused", "sh_config", "sh_open", "kit_gone", "rl_open", "lm_open", "lm_unreadable", "ms_unreadable", "ms_value", "rl_missing", "sh_unknown", "sh_missing", "sh_failed", "sh_refused", "launch_own", "launch_failed", "launch_running", "mc_no_loader", "mc_no_version", "mc_no_match", "mc_not_mod", "mc_have", "mod_book", "mod_in_use", "mod_space", "mod_denied", "mod_failed", "mod_missing", "mod_name_taken", "mod_no_addon", "mod_changed", "mod_damaged", "mod_no_program", "mod_not_finished", "mod_blocked", "mod_latest", "mod_busy", "mod_anticheat", "mod_clash", "mod_rar", "mod_is_program", "mod_too_big", "mod_link_permission", "mod_link_disk", "mod_bad_folder", "mod_same_name", "mod_bad_site", "mod_bad_picture", "mod_unsafe", "mod_no_downloads", "games_failed", "game_gone", "nv_unknown", "gf_missing", "gf_failed", "gf_backup", "gf_running", "gf_locked", "gf_readonly", "gf_no_fields", "gf_off_limits", "nv_missing", "nv_failed", "nv_ambiguous", "nv_backup", "profiles_unreadable", "share_off", "not_tested", "network", "rejected", 
  "obs_not_connected",
  "session_running",
  "game_not_running",
  "baseline_too_short",
  "no_obs_samples",
  "obs_not_outputting",
  "unknown_headset",
  "no_headset",
  "not_available",
  "missing",
  "cancelled",
  "failed",
  "nothing_to_undo",
  "not_allowed",
  "not_running",
  "close_failed",
  "term_short",
  "network",
  "game_running",
  "changed_since",
  "invalid_value",
  "not_found",
  "exists",
  "io",
  "ambiguous_game",
  "missing_program",
  "test_too_short",
  "obs_open",
  "obs_busy",
  "obs_lost",
  "scene_changed",
  "canvas_changed",
  "tune_pending",
  "tune_profile",
  "replay_setup",
  "replay_failed",
  "resize_blocked",
  "no_vertical",
  "vertical_failed",
  "no_game",
];

/** Texto en español para un código de error; nunca devuelve el código ni el mensaje crudo. */
export function errorText(raw: unknown): string {
  const code = String(raw ?? "");
  if (code.startsWith("save_failed")) return t("err.save_failed");
  // Solo los dos nombres posibles: nada que venga de fuera se muestra tal cual.
  const extra = /^exists:((?:winhttp|version)\.dll\.disabled)$/.exec(code);
  if (extra) return t("err.exists_disabled").replaceAll("{archivo}", extra[1]);
  if (code.startsWith("exists:")) return t("err.exists");
  return KNOWN_ERRORS.includes(code) ? t("err." + code) : t("err.unknown");
}
