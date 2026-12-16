// Unlocking operator keys on a DVR-monitored unit (shared by the DVR Monitor
// view and the device terminals). Single keys on the DVR Commissioning
// screen are live DVR commands, so unlocking always asks first.
import { api } from '$lib/api';
import { confirm } from '$lib/state/ui.svelte';

export async function unlockDvrKeys(port: string): Promise<boolean> {
  const ok = await confirm({
    title: `Unlock keys on ${port}?`,
    message:
      'Keys you type in the terminal will go straight to the DVR Commissioning screen, while the monitor keeps recording.',
    detail:
      'Single keys there are live DVR commands: Q decommissions the DVR, H decommissions the analog hub, Shift + a number decommissions a camera, s shuts the DVR down. While unlocked the monitor sends no keys of its own and will not re-open the screen if you leave it. Lock again when you are done.',
    confirmLabel: 'Unlock keys',
    danger: true,
  });
  if (ok) await api.dvrSetUnlocked(port, true);
  return ok;
}
