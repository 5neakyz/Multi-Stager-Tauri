import { writable } from 'svelte/store';

export type SimulationState = {
  activePort: string;
  isRunning: boolean;
};

const initialState: SimulationState = {
  activePort: '',
  isRunning: false,
};

export const simulationStore = writable<SimulationState>(initialState);

export function setSimulationRunning(port: string, running: boolean) {
  simulationStore.set({
    activePort: running ? port : '',
    isRunning: running,
  });
}

export function clearSimulationState() {
  simulationStore.set(initialState);
}

export function getSimulationState() {
  return simulationStore;
}
