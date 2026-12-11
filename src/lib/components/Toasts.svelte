<script lang="ts">
  // VS Code notification toasts (bottom-right, above the status bar).
  import { dismiss, toasts } from '$lib/state/notify.svelte';
</script>

<div class="toasts">
  {#each toasts as t (t.id)}
    <div class="toast {t.kind}">
      <i class="codicon {t.kind === 'error' ? 'codicon-error' : 'codicon-info'}"></i>
      <span class="msg selectable">{t.message}</span>
      <button class="icon-btn" title="Dismiss" aria-label="Dismiss" onclick={() => dismiss(t.id)}>
        <i class="codicon codicon-close"></i>
      </button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 12px;
    bottom: 34px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    z-index: 60;
    width: min(420px, 80vw);
  }
  .toast {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 8px 10px 12px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    border-radius: 4px;
    box-shadow: var(--shadow);
  }
  .toast .codicon:first-child {
    margin-top: 1px;
    color: var(--info);
  }
  .toast.error .codicon:first-child {
    color: var(--fail-fg);
  }
  .msg {
    flex: 1;
    word-break: break-word;
  }
</style>
