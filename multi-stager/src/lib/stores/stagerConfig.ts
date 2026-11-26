import { invoke } from '@tauri-apps/api/core';

export type StagerConfig = {
  selectedPorts: string[];
  SelectedPorts?: string[];
  pushCertificate: boolean;
  pushFirmware: boolean;
  pushPersonality: boolean;
  pushBLE: boolean;
  certificatePath: string;
  firmwarePath: string;
  personalityPath: string;
  BLEPath?: string;
  blePath?: string;
};

export const initialStagerConfig: StagerConfig = {
  selectedPorts: [],
  SelectedPorts: [],
  pushCertificate: false,
  pushFirmware: false,
  pushPersonality: false,
  pushBLE: false,
  certificatePath: '',
  firmwarePath: '',
  personalityPath: '',
  BLEPath: '',
  blePath: '',
};

export class StagerConfigStore {
  selectedPorts: string[] = [];
  SelectedPorts: string[] = [];
  pushCertificate = false;
  pushFirmware = false;
  pushPersonality = false;
  pushBLE = false;
  certificatePath = '';
  firmwarePath = '';
  personalityPath = '';
  BLEPath = '';
  blePath = '';

  constructor(initialConfig: Partial<StagerConfig> = {}) {
    this.apply(initialConfig);
  }

  apply(patch: Partial<StagerConfig>): void {
    const merged = { ...this.toJSON(), ...patch };
    this.selectedPorts = merged.selectedPorts ?? merged.SelectedPorts ?? [];
    this.SelectedPorts = this.selectedPorts;
    this.pushCertificate = merged.pushCertificate ?? false;
    this.pushFirmware = merged.pushFirmware ?? false;
    this.pushPersonality = merged.pushPersonality ?? false;
    this.pushBLE = merged.pushBLE ?? false;
    this.certificatePath = merged.certificatePath ?? '';
    this.firmwarePath = merged.firmwarePath ?? '';
    this.personalityPath = merged.personalityPath ?? '';
    this.BLEPath = merged.BLEPath ?? merged.blePath ?? '';
    this.blePath = this.BLEPath;
  }

  toJSON(): StagerConfig {
    return {
      selectedPorts: [...this.selectedPorts],
      SelectedPorts: [...this.SelectedPorts],
      pushCertificate: this.pushCertificate,
      pushFirmware: this.pushFirmware,
      pushPersonality: this.pushPersonality,
      pushBLE: this.pushBLE,
      certificatePath: this.certificatePath,
      firmwarePath: this.firmwarePath,
      personalityPath: this.personalityPath,
      BLEPath: this.BLEPath,
      blePath: this.blePath,
    };
  }

  async load(): Promise<StagerConfig> {
    try {
      const config = await invoke<StagerConfig>('get_stager_config');
      this.apply(config);
      return this.toJSON();
    } catch (error) {
      console.error('Failed to load stager config from Rust:', error);
      this.apply(initialStagerConfig);
      return this.toJSON();
    }
  }

  async save(): Promise<void> {
    const payload = this.toJSON();
    await invoke('save_stager_config', { config: payload });
  }
}

export const stagerConfig = new StagerConfigStore();

export function getStagerConfig(): StagerConfig {
  return stagerConfig.toJSON();
}

export function updateStagerConfig(patch: Partial<StagerConfig>) {
  stagerConfig.apply(patch);
}

export function setStagerConfig(newConfig: StagerConfig) {
  stagerConfig.apply(newConfig);
}

export async function loadStagerConfig() {
  return stagerConfig.load();
}

export async function saveStagerConfig() {
  await stagerConfig.save();
}
