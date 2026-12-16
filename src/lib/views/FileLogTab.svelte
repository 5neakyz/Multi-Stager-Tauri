<script lang="ts">
  // Logs → DVR monitor / Power: a log that is only on disk. Pick one of its
  // files (`.log`, `.log.1`, `.log.2`) and read it; the newest is re-read
  // while it is being written.
  import LogFilePicker from '$lib/components/LogFilePicker.svelte';
  import LogFileView from '$lib/components/LogFileView.svelte';
  import { ui } from '$lib/state/ui.svelte';
  import type { LogFile, LogKind } from '$lib/types';

  let { kind, empty }: { kind: LogKind; empty: string } = $props();
  let files = $state<LogFile[]>([]);
</script>

{#snippet picker()}
  <LogFilePicker {kind} bind:selected={ui.logFile[kind].file} bind:files />
{/snippet}

<LogFileView {kind} {files} view={ui.logFile[kind]} left={picker} {empty} />
