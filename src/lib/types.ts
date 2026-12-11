// Types mirrored from the Rust side (serde camelCase). See docs/03-ipc-contract.md.

export type Theme = 'dark' | 'light' | 'system';
export type ViewMode = 'grid' | 'tabs';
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
  simulatorCount: number;
  trackerPath: string | null;
  /** Custom log folder; null = shared default (ProgramData). */
  logDir: string | null;
  nextCustomId: number;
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
    | 'simulatorCount'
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
}

export interface LogEntry {
  seq: number;
  time: string;
  level: LogLevel;
  source: string;
  message: string;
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
  settings: Settings;
  steps: StepView[];
  ports: PortInfo[];
  devices: DeviceView[];
  connecting: boolean;
  run: RunView | null;
  tracker: TrackerRow[];
  logs: LogEntry[];
  commands: CommandView[];
}

export interface PathsView {
  logPath: string | null;
  trackerPath: string;
}

export interface TerminalChunk {
  port: string;
  offset: number;
  data: string; // base64
}
