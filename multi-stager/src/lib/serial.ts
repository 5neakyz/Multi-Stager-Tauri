import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export type SerialDataPayload = {
  port: string;
  data: string;
};

const activeSessions = new Map<string, () => Promise<void>>();

export async function openComPort(portName: string, baudRate = 115200): Promise<void> {
  await invoke('open_com_port', { portName, baudRate });
}

export async function closeComPort(portName: string): Promise<void> {
  await invoke('close_com_port', { portName });
}

export async function writeToComPort(portName: string, data: string): Promise<void> {
  await invoke('write_to_com_port', { portName, data });
}

export async function disconnectSerialPort(portName: string): Promise<void> {
  const stopSession = activeSessions.get(portName);
  if (!stopSession) return;

  await stopSession();
  activeSessions.delete(portName);
}

export async function listenForSerialData(
  callback: (payload: SerialDataPayload) => void,
  portName?: string,
): Promise<() => void> {
  const unlisten = await listen<SerialDataPayload>('serial-data', (event) => {
    if (!portName || event.payload.port === portName) {
      callback(event.payload);
    }
  });

  return () => {
    void unlisten();
  };
}

export async function connectSerialPort(
  portName: string,
  callback: (payload: SerialDataPayload) => void,
  baudRate = 115200,
): Promise<() => Promise<void>> {
  const existingStop = activeSessions.get(portName);
  if (existingStop) {
    return existingStop;
  }

  const stopListening = await listenForSerialData(callback, portName);
  await openComPort(portName, baudRate);

  const stopSession = async () => {
    stopListening();
    await closeComPort(portName);
    activeSessions.delete(portName);
  };

  activeSessions.set(portName, stopSession);
  return stopSession;
}
