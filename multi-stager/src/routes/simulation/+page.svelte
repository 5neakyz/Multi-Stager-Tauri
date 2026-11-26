<script lang="ts">
  import { onDestroy } from 'svelte';
  import { availablePortsStore, keepValidSelections, refreshAvailablePorts } from '$lib/utils/ports';
  import { type SerialDataPayload, connectSerialPort, disconnectSerialPort, writeToComPort } from '$lib/serial';
  import { simulationStore, setSimulationRunning, clearSimulationState } from '$lib/stores/simulation';
  import Container from '$lib/components/Container.svelte';

  let availablePorts: string[] = [];
  let selectedPort = '';
  let portsLoading = true;
  let portsError = '';
  let deviceInputLog = '';
  let deviceOutputLog = '';
  let outputMessage = 'HELLO\n';

  let isSimulationRunning = false;
  let connectedPort = '';

  const unsubscribePorts = availablePortsStore.subscribe((state) => {
    availablePorts = state.ports;
    portsLoading = state.loading;
    portsError = state.error ?? '';

    if (state.initialized) {
      selectedPort = keepValidSelections([selectedPort], availablePorts)[0] ?? availablePorts[0] ?? '';
    }
  });

  const unsubscribeSession = simulationStore.subscribe((state) => {
    isSimulationRunning = state.isRunning;
    connectedPort = state.activePort;
  });

  onDestroy(() => {
    unsubscribePorts();
    unsubscribeSession();
  });

  function appendLog(log: 'input' | 'output', message: string) {
    const timestamp = new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
    if (log === 'input') {
      deviceInputLog = `${deviceInputLog}${timestamp} ${selectedPort || 'PORT'}: ${message}\n`;
    } else {
      deviceOutputLog = `${deviceOutputLog}${timestamp} ${selectedPort || 'PORT'}: ${message}\n`;
    }
  }

  async function stopEmulation() {
    if (connectedPort) {
      await disconnectSerialPort(connectedPort);
    }
    setSimulationRunning('', false);
    appendLog('input', 'Simulation stopped.');
  }

  async function startEmulation() {
    if (!selectedPort) return;

    if (connectedPort && connectedPort !== selectedPort) {
      await disconnectSerialPort(connectedPort);
    }

    deviceInputLog = '';
    appendLog('input', `Connecting to ${selectedPort}...`);

    const stopSession = await connectSerialPort(selectedPort, (payload: SerialDataPayload) => {
      const cleaned = payload.data.replace(/\r?\n$/, '');
      const byteData = Array.from(payload.data).map((char) => char.charCodeAt(0));
      const displayData = `b:${byteData} - Char: ${cleaned || '<empty line>'}`;
      appendLog('input', displayData);
    });

    setSimulationRunning(selectedPort, true);
    appendLog('input', `Connected to ${selectedPort}`);
    return stopSession;
  }

  async function toggleSimulation() {
    if (isSimulationRunning) {
      await stopEmulation();
      return;
    }

    await startEmulation();
  }

  function clearLog(type: string) {
    if (type === 'input') {
      deviceInputLog = '';
      appendLog('input', 'Log cleared. Waiting for new device data...');
    } else {
      deviceOutputLog = '';
      appendLog('output', 'Log cleared. Waiting for new device data...');
    }
  }

  async function sendOutput() {
    if (!selectedPort || !isSimulationRunning) return;

    const message = outputMessage.trimEnd();
    if (!message) return;

    try {
      await writeToComPort(connectedPort || selectedPort, `${message}\r\n`);
      appendLog('output', `TX: ${message}`);
      outputMessage = '';
    } catch (error) {
      appendLog('output', `TX ERROR: ${error instanceof Error ? error.message : String(error)}`);
    }
  }
</script>

<Container>
    <h1 class="text-center text-2xl">FOR TESTING PURPOSES ONLY</h1>
  <h1>Simulation</h1>
  <p>This simulates the behavior of a TU device.</p>
  {#if portsLoading}
    <p>Loading available ports...</p>
  {:else if portsError}
    <p>Error loading ports: {portsError}</p>
    <button type="button" on:click={() => refreshAvailablePorts(true)}>Retry</button>
  {:else}
    <div class="controls">
      <label>
        COM Port
        <select bind:value={selectedPort}>
          {#if availablePorts.length === 0}
            <option value="">No COM ports found</option>
          {:else}
            {#each availablePorts as port}
              <option value={port}>{port}</option>
            {/each}
          {/if}
        </select>
      </label>

      <button type="button" on:click={toggleSimulation} disabled={!selectedPort && !isSimulationRunning}>
        {isSimulationRunning ? 'Stop Simulation' : 'Start Simulation'}
      </button>
    </div>

    <p class="status">
      {isSimulationRunning ? `Connected to ${connectedPort}` : 'Not connected'}
    </p>
  {/if}
</Container>

<Container>
  <div class="terminal-header">
    <h2>Device Received Data</h2>
    <button type="button" class="secondary" on:click={() => clearLog('input')}>Clear</button>
  </div>

  <textarea readonly bind:value={deviceInputLog} placeholder="Device received data will appear here..."></textarea>
</Container>
<Container>
  <div class="terminal-header">
    <h2>Device Output Data</h2>
    <button type="button" class="secondary" on:click={() => clearLog('output')}>Clear</button>
  </div>

  <div class="output-controls">
    <input bind:value={outputMessage} placeholder="Type data to send to the COM port" />
    <button type="button" on:click={sendOutput} disabled={!isSimulationRunning || !selectedPort}>
      Send to Port
    </button>
  </div>

  <textarea readonly bind:value={deviceOutputLog} placeholder="Device output data will appear here..."></textarea>
</Container>
<style>
  .controls {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    flex-wrap: wrap;
    margin-top: 0.75rem;
  }

  label {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    font-weight: 600;
  }

  .terminal-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    margin-bottom: 0.75rem;
  }

  .status {
    margin: 0.75rem 0 0;
    font-weight: 600;
    color: var(--text);
  }

  .output-controls {
    display: flex;
    gap: 0.75rem;
    margin-bottom: 0.75rem;
    align-items: center;
  }

  input {
    flex: 1;
    min-width: 0;
    background: var(--bg);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 0.6rem 0.75rem;
  }

  h2 {
    margin: 0;
    font-size: 1.1rem;
  }

  textarea {
    width: 100%;
    min-height: 220px;
    resize: vertical;
    background: var(--bg);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 0.75rem;
    font-family: 'Courier New', monospace;
    line-height: 1.5;
  }

  .secondary {
    opacity: 0.9;
  }
</style>
