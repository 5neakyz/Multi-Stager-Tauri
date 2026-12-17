// Types mirrored from the Rust side (serde camelCase). See docs/03-ipc-contract.md.

export type Theme =
  | 'dark'
  | 'light'
  | 'system'
  // "Runner Terminal" schemes (docs/design.md), heavily inspired by Bungie's Marathon.
  | 'defaultrunner'
  | 'greenrunner'
  | 'purplerunner'
  | 'redrunner'
  | 'invertedrunner'
  | 'pinkrunner';
export type ViewMode = 'grid' | 'tabs' | 'dashboard';
export type SimModel = 'sg14' | 'ml12' | 'sg301' | 'ml30';
export type SimBehaviour =
  | 'normal'
  | 'needsCtrlX'
  | 'unresponsive'
  | 'noServer'
  | 'noGps'
  | 'onBattery';
/** Simulator timings: real-unit, or every wait × 0.2. */
export type SimSpeed = 'realistic' | 'fast';
/** The simulated unit's DVR: fitted, fitted with one camera in fault, or none. */
export type SimDvr = 'fitted' | 'cameraFault' | 'none';
/** The simulated DVR's storage drive (4000GB is reported ~107 s after it connects). */
export type SimStorage = 'gb1000' | 'gb4000' | 'none';

/** One simulated unit (Settings → Dev), served as port `SIM{id}`. */
export interface SimDevice {
  id: number;
  model: SimModel;
  behaviour: SimBehaviour;
  imei: string;
  dvr: SimDvr;
  dvrStorage: SimStorage;
}

/** One row of the DVR results CSV (`dvr_records.csv`, one row per passed DVR). */
export interface DvrResultRow {
  dateTime: string;
  dvrMac: string;
  imei: string;
  dvrType: string;
  dvrFw: string;
  storage: string;
  analogHub: string;
  battery: string;
  faultCode: string;
  camerasOk: string;
  supplyV: string;
  supplyA: string;
  timeToPass: string;
  check: string;
  port: string;
}

/** A log type with its own files (Logs view tabs). */
export type LogKind = 'app' | 'dev' | 'dvr' | 'power';

/** One file of a log: `name.log`, `.log.1` or `.log.2`. */
export interface LogFile {
  name: string;
  path: string;
  size: number;
  /** Unix ms of the last write. */
  modified: number;
  /** 0 = name.log, 1 = .log.1, 2 = .log.2. */
  index: number;
  /** Still being written (the view re-reads it). */
  live: boolean;
}

/** The DVR results CSV (`state://dvr-results`, complete). */
export interface DvrResults {
  path: string;
  rows: DvrResultRow[];
}

/** Result of typing in a terminal (`send_input`). */
export interface InputResult {
  /** Devices the keys were written to. */
  sent: number;
  /** Ports that would have received them but are locked by the DVR monitor. */
  locked: string[];
}
export type AfterRunScreen = 'none' | 'productionTest' | 'status' | 'systemInfo';
export type StepKind = 'cert' | 'firm' | 'pers' | 'ble' | 'custom';
export type DeviceState = 'probing' | 'ready' | 'unresponsive' | 'staging' | 'error';
export type Verdict = 'pass' | 'fail' | 'warn' | 'neutral';
export type Phase =
  | 'queued'
  | 'erasingConfig'
  | 'enteringDownload'
  | 'transferring'
  | 'installing'
  | 'awaitingResponsive'
  | 'stepDone'
  | 'postStaging'
  | 'passed'
  | 'failed'
  | 'cancelled';
/** What an auto stage slot is doing (auto sessions only). */
export type SlotState =
  | 'waiting'
  | 'booting'
  | 'checking'
  | 'noImei'
  | 'staging'
  | 'retrying'
  | 'done'
  | 'stopped';
export type LogLevel = 'info' | 'warn' | 'error' | 'input';
export type CommandGroup = 'quick' | 'maintenance';
export type CommandId =
  | 'main_menu'
  | 'view_config'
  | 'status_screen'
  | 'production_test'
  | 'system_info'
  | 'erase_config'
  | 'erase_reports'
  | 'erase_datastore'
  | 'erase_blockstore'
  | 'erase_debugs'
  | 'immediate_reset'
  | 'factory_reset'
  | 'reset_bluetooth_name';

export interface Step {
  id: string;
  kind: StepKind;
  label: string;
  path: string | null;
  enabled: boolean;
}

export interface StepView extends Step {
  fileName: string | null;
  fileSize: number | null;
  fileExists: boolean;
  detail: string | null;
}

export interface Settings {
  theme: Theme;
  viewMode: ViewMode;
  activeView: string;
  activeDevice: string | null;
  broadcast: boolean;
  selectedPorts: string[];
  steps: Step[];
  eraseBeforeFirmOrPers: boolean;
  /** After-staging tasks, in run order. */
  postStaging: CommandId[];
  afterRunScreen: AfterRunScreen;
  simulatorEnabled: boolean;
  simulatedDevices: SimDevice[];
  simulatorSpeed: SimSpeed;
  /** Custom records folder (tracker + DVR results CSVs); null = shared default (ProgramData). */
  recordsDir: string | null;
  /** Custom log folder; null = shared default (ProgramData). */
  logDir: string | null;
  /** Show the Logs view in the activity bar. */
  showLogs: boolean;
  /** Show the Tracker view in the activity bar. */
  showTracker: boolean;
  /** Show the Dev Log view (recording is started there and not saved). */
  devLog: boolean;
  /** Show the Power Supply view (bench Tenma supply). */
  powerSupply: boolean;
  /** Show the DVR Monitor view. */
  dvrMonitor: boolean;
  /** Setup → DVR update: the DVR firmware package (.deb). Not part of staging. */
  dvrFirmware: string | null;
  /** Last values used in the Power Supply view. */
  power: PowerConfig;
  /** Show the Auto button in the Devices toolbar. */
  autoStage: boolean;
  /** Auto stage: check in on a slot after this many seconds of silence (2–60). */
  autoSilenceSecs: number;
  /** Connect opens ports and marks them Ready without the alive check. */
  skipAliveCheck: boolean;
  nextCustomId: number;
}

/** Power Supply view form values, kept in settings.json. */
export interface PowerConfig {
  port: string | null;
  voltage: string;
  onMinutes: number;
  offMinutes: number;
  /** The IO board's port (last connected). */
  ioPort: string | null;
}

/** Bench IO board, a USB-OPTO-RLY88 (`state://io`). */
export interface IoView {
  connected: boolean;
  /** Port while connected (or of the last attempt). */
  port: string | null;
  /** Board software version, while connected. */
  version: number | null;
  /** Channels 1–8; empty until read. */
  channels: boolean[];
  message: string;
  error: boolean;
}

export type CyclePhase = 'starting' | 'on' | 'off' | 'stopping' | 'interrupting';

export interface CycleView {
  phase: CyclePhase;
  /** When the current ON / OFF phase ends (Unix ms). */
  phaseEndsAt: number | null;
  onMinutes: number;
  offMinutes: number;
  /** Full ON+OFF cycles finished. */
  completed: number;
}

/** Bench power supply state (`state://power`). */
export interface PowerView {
  busy: boolean;
  /** Connected: the meter runs and operations are allowed, on `port`. */
  connected: boolean;
  port: string | null;
  /** Last known output state; null until read. */
  output: boolean | null;
  /** Last known setpoint, e.g. "5.00". */
  setpoint: string | null;
  message: string;
  error: boolean;
  cycle: CycleView | null;
  /** Latest meter reading (VOUT1? / IOUT1?); null when not reading. */
  reading: PowerReading | null;
  /** Why the last meter reading failed. */
  readingError: string | null;
}

/** What the supply measured. */
export interface PowerReading {
  millivolts: number;
  milliamps: number;
  /** Unix ms. */
  at: number;
}

export type SettingsPatch = Partial<
  Pick<
    Settings,
    | 'theme'
    | 'viewMode'
    | 'activeView'
    | 'broadcast'
    | 'eraseBeforeFirmOrPers'
    | 'postStaging'
    | 'afterRunScreen'
    | 'simulatorEnabled'
    | 'simulatorSpeed'
    | 'showLogs'
    | 'showTracker'
    | 'devLog'
    | 'powerSupply'
    | 'dvrMonitor'
    | 'autoStage'
    | 'autoSilenceSecs'
    | 'skipAliveCheck'
  >
> & { activeDevice?: string };

export interface PortInfo {
  name: string;
  description: string;
  simulated: boolean;
  usbVid: number | null;
  usbPid: number | null;
  serialNumber: string | null;
}

export interface ScreenFields {
  imei: string | null;
  iccid: string | null;
  serverIp: string | null;
  serverConnection: string | null;
  gprs: string | null;
  gps: string | null;
  fwVersion: string | null;
  family: string | null;
  /** Status screen `BT name`, e.g. SG14-221780. */
  btName: string | null;
  /** Status screen `Num Sats`. */
  numSats: string | null;
}

export interface Verdicts {
  fwVersion: Verdict | null;
  serverIp: Verdict | null;
  serverConnection: Verdict | null;
  gprs: Verdict | null;
  gps: Verdict | null;
  /** pass = last 6 digits match the IMEI's last 6. */
  btName: Verdict | null;
}

export interface DeviceView {
  port: string;
  simulated: boolean;
  state: DeviceState;
  detail: string | null;
  fields: ScreenFields;
  verdicts: Verdicts;
  pushedFirmware: string | null;
  pushedPersonality: string | null;
  /** Simulated ports only: whether a unit is plugged in (Pull / Insert). */
  simUnitPresent: boolean | null;
}

export interface RunStep {
  id: string;
  kind: StepKind;
  label: string;
  fileName: string;
  size: number;
}

export interface RunDevice {
  port: string;
  phase: Phase;
  stepIndex: number | null;
  sent: number;
  total: number;
  ok: boolean | null;
  message: string | null;
  failedStepId: string | null;
  /** After-staging task in progress (phase `postStaging`). */
  action: string | null;
  /** Auto sessions: what the slot is doing. */
  slot: SlotState | null;
  /** Auto sessions: IMEI of the unit in the slot. */
  imei: string | null;
  /** Staged OK and all checks (FW, server IP, server, GPS) went green: Passed.
   *  Normal runs and auto sessions. */
  verified: boolean;
  /** Auto sessions, units in this slot: passed (all green), failed staging,
   *  staged but left without ever going all green. */
  unitsPassed: number;
  unitsFailed: number;
  unitsUnverified: number;
}

export interface RunView {
  id: number;
  running: boolean;
  startedAt: number;
  finishedAt: number | null;
  steps: RunStep[];
  devices: RunDevice[];
  skipped: string[];
  sent: number;
  total: number;
  /** An auto session (runs until stopped; units swapped per slot). */
  auto: boolean;
  /** Auto session: Stop pressed, slots still staging are finishing. */
  stopping: boolean;
}

export interface TrackerRow {
  dateTime: string;
  imei: string;
  iccid: string;
  firmware: string;
  personality: string;
  serverIp: string;
  serverConnection: string;
  gprs: string;
  gps: string;
  /** Firmware version read from the unit's screen (not the pushed file). */
  fwVersion: string;
  btName: string;
  numSats: string;
  /** Passed, Staged, Failed, Cancelled or N/A (empty in rows from older versions). */
  stageResult: string;
  /** Seconds from the start of staging to all checks green. */
  timeToPass: string;
}

export interface LogEntry {
  seq: number;
  time: string;
  level: LogLevel;
  source: string;
  message: string;
}

/** Dev log entry (Settings → Dev → Record dev log). */
export type DevLogKind = 'app' | 'tx' | 'rx' | 'parse';
export interface DevLogEntry {
  seq: number;
  time: string;
  kind: DevLogKind;
  /** Only for `app` entries. */
  level: LogLevel | null;
  source: string;
  /** May span several lines (a recorded screen). */
  message: string;
}

/** Dev log recording state (`state://devlog`). */
export interface DevLogStatus {
  recording: boolean;
  /** The file being written; null while not recording. */
  path: string | null;
}

export interface CommandView {
  id: CommandId;
  label: string;
  group: CommandGroup;
  destructive: boolean;
  description: string;
  keys: string;
}

export interface AppSnapshot {
  version: string;
  dataDir: string;
  logPath: string | null;
  trackerPath: string;
  recordsDir: string;
  settings: Settings;
  steps: StepView[];
  ports: PortInfo[];
  devices: DeviceView[];
  connecting: boolean;
  run: RunView | null;
  tracker: TrackerRow[];
  logs: LogEntry[];
  devLogStatus: DevLogStatus;
  devLogs: DevLogEntry[];
  commands: CommandView[];
  power: PowerView;
  io: IoView;
  dvr: DvrView[];
  dvrChanges: DvrChange[];
  dvrFirmware: DvrFirmwareView;
  dvrUpdates: DvrUpdateView[];
  backup: BackupStatus;
}

/** Records backup to a network folder (`state://backup`). Times are ms since the epoch. */
export interface BackupStatus {
  enabled: boolean;
  networkPath: string | null;
  /** `bench-{n}` folder on the share; null until first contact. */
  bench: number | null;
  lastSuccess: number | null;
  lastAttempt: number | null;
  lastError: string | null;
  /** What the last successful run did. */
  lastMessage: string | null;
  nextRun: number | null;
  running: boolean;
  consecutiveFailures: number;
  /** The records folder itself is on a network drive. */
  recordsOnNetwork: boolean;
}

// ---- DVR monitor (Settings → Dev → Enable DVR monitor) ----

export interface DvrCamera {
  /** Front, Right, Rear, Left, DFC, Load, Cam 7, Cam 8. */
  pos: string;
  detected: boolean;
  uid: string | null;
  status: string | null;
  err: string | null;
  model: string | null;
}

/** One parsed DVR Commissioning frame (`ESC 9 e o`). */
export interface DvrSnapshot {
  /** [1, "Standard"]. */
  dvrType: [number, string] | null;
  mac: string | null;
  /** Raw hex code (e.g. "A1") and the bracketed flags. */
  status: { code: string; flags: string[] } | null;
  battery: { code: string; mv: number | null; state: string | null } | null;
  fault: { code: number; text: string | null } | null;
  fwVersion: string | null;
  analogHub: string | null;
  storage: string | null;
  vehicleId: string | null;
  lastServerSecs: number | null;
  /** Always the 8 slots, in screen order. */
  cameras: DvrCamera[];
}

export type DvrSeverity = 'ok' | 'transient' | 'warn' | 'fault' | 'noPower';
export interface DvrFaultInfo {
  name: string;
  meaning: string;
  severity: DvrSeverity;
}

export type DvrPhase = 'idle' | 'entering' | 'watching' | 'paused' | 'error';

/** The pass check of one power-on (or of the start of monitoring). */
export interface DvrCheck {
  label: string;
  /** null while the window is open. */
  passed: boolean | null;
  text: string;
  /** Unix ms when the window closes. */
  endsAt: number;
}

/** DVR monitor state of one port (`state://dvr`, the complete list). */
export interface DvrView {
  port: string;
  monitoring: boolean;
  once: boolean;
  phase: DvrPhase;
  message: string;
  error: boolean;
  imei: string | null;
  snapshot: DvrSnapshot | null;
  fault: DvrFaultInfo | null;
  /** Unix ms of the last frame. */
  lastAt: number | null;
  firstOkAt: number | null;
  /** The log being written (dvr-monitor.log) while monitoring. */
  file: string | null;
  /** Typed keys reach the unit while monitoring (unlocked by the operator). */
  unlocked: boolean;
  /** Bench power: null = unknown. */
  power: boolean | null;
  cycle: number | null;
  check: DvrCheck | null;
  gapAlarm: boolean;
  staleMs: number;
}

export type DvrChangeKind = 'info' | 'change' | 'power' | 'gap' | 'pass' | 'fail';
/** New change lines (`dvr://change`). */
export interface DvrChange {
  seq: number;
  port: string;
  time: string;
  kind: DvrChangeKind;
  lines: string[];
}

export interface PathsView {
  logPath: string | null;
  trackerPath: string;
  recordsDir: string;
}

export interface TerminalChunk {
  port: string;
  offset: number;
  data: string; // base64
}

/** Setup → DVR update: the chosen package (`state://dvr-firmware`). */
export interface DvrFirmwareView {
  path: string | null;
  fileName: string | null;
  fileSize: number | null;
  fileExists: boolean;
  /** Package version (`2.18-9`), from the file name or the package. */
  version: string | null;
}

export type DvrUpdatePhase =
  | 'pushing'
  | 'storing'
  | 'connecting'
  | 'opening'
  | 'updating'
  | 'rebooting'
  | 'passed'
  | 'failed'
  | 'cancelled';

/** One port's DVR firmware update (`state://dvr-update`). */
export interface DvrUpdateView {
  port: string;
  active: boolean;
  phase: DvrUpdatePhase;
  message: string;
  fileName: string;
  version: string | null;
  /** Package bytes acknowledged by the tracker / package size. */
  sent: number;
  total: number;
  /** The update screen's State number and text (ESC 9 e u). */
  dvrState: number | null;
  dvrStateText: string | null;
  /** Tracker → DVR: bytes sent / package size. */
  dvrProgress: [number, number] | null;
  startingVersion: string | null;
  currentVersion: string | null;
  startedAt: number;
  finishedAt: number | null;
}
