import { get, writable } from 'svelte/store';
import { connectSerialPort, disconnectSerialPort, writeToComPort, type SerialDataPayload } from '$lib/serial';

export type SerialSessionState = {
  connectedPort: string;
  isRunning: boolean;
  serialStop: (() => Promise<void>) | null;
};

const initialState: SerialSessionState = {
  connectedPort: '',
  isRunning: false,
  serialStop: null,
};

export const serialSession = writable<SerialSessionState>(initialState);

export async function startSerialSession(
  portName: string,
  callback: (payload: SerialDataPayload) => void,
): Promise<() => Promise<void>> {
  const stopSession = await connectSerialPort(portName, callback);

  serialSession.set({
    connectedPort: portName,
    isRunning: true,
    serialStop: stopSession,
  });

  return stopSession;
}

export async function stopSerialSession(): Promise<void> {
  const current = get(serialSession);

  if (!current.connectedPort) {
    serialSession.set({
      connectedPort: '',
      isRunning: false,
      serialStop: null,
    });
    return;
  }

  try {
    await disconnectSerialPort(current.connectedPort);
  } finally {
    serialSession.set({
      connectedPort: '',
      isRunning: false,
      serialStop: null,
    });
  }
}

export async function sendToConnectedPort(data: string): Promise<void> {
  const current = get(serialSession);
  if (!current.connectedPort) return;

  await writeToComPort(current.connectedPort, data);
}
