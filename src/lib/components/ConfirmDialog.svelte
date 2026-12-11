<script lang="ts">
  // VS Code style modal dialog (used for destructive actions, N-9).
  import { closeConfirm, confirmState } from '$lib/state/ui.svelte';

  let okBtn = $state<HTMLButtonElement>();

  $effect(() => {
    if (confirmState.open) queueMicrotask(() => okBtn?.focus());
  });

  function onKey(e: KeyboardEvent) {
    if (!confirmState.open) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      closeConfirm(false);
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#if confirmState.open && confirmState.req}
  {@const req = confirmState.req}
  <div class="backdrop" role="presentation" onclick={() => closeConfirm(false)}></div>
  <div class="dialog" role="alertdialog" aria-modal="true" aria-labelledby="dlg-title">
    <div class="body">
      <i class="codicon {req.danger ? 'codicon-warning v-warn' : 'codicon-info'} icon"></i>
      <div>
        <div id="dlg-title" class="title">{req.title}</div>
        <div class="message">{req.message}</div>
        {#if req.detail}<div class="detail muted">{req.detail}</div>{/if}
      </div>
    </div>
    <div class="actions">
      <button class="btn secondary" onclick={() => closeConfirm(false)}>Cancel</button>
      <button
        bind:this={okBtn}
        class="btn"
        class:danger={req.danger}
        onclick={() => closeConfirm(true)}>{req.confirmLabel ?? 'OK'}</button
      >
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.3);
    z-index: 50;
  }
  .dialog {
    position: fixed;
    top: 18%;
    left: 50%;
    transform: translateX(-50%);
    width: min(460px, 90vw);
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    box-shadow: var(--shadow);
    z-index: 51;
    padding: 16px;
  }
  .body {
    display: flex;
    gap: 14px;
  }
  .icon {
    font-size: 32px !important;
    color: var(--info);
  }
  .icon.v-warn {
    color: var(--warn-fg);
  }
  .title {
    font-weight: 600;
    color: var(--fg-strong);
    margin-bottom: 6px;
  }
  .message {
    white-space: pre-line;
  }
  .detail {
    margin-top: 6px;
    white-space: pre-line;
    font-size: 12px;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 18px;
  }
</style>
