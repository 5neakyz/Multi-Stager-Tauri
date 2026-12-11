// Transient UI notifications (VS Code style toasts, bottom-right).
// Purely presentational: losing a toast on reload is fine, so this is the one
// piece of state that lives only in the webview.

export interface Toast {
  id: number;
  kind: 'error' | 'info';
  message: string;
}

export const toasts = $state<Toast[]>([]);
let nextId = 1;

export function notify(message: string, kind: Toast['kind'] = 'info', ms = 5000) {
  const id = nextId++;
  toasts.push({ id, kind, message });
  setTimeout(() => dismiss(id), ms);
}

export function notifyError(message: string) {
  notify(message, 'error', 8000);
}

export function dismiss(id: number) {
  const i = toasts.findIndex((t) => t.id === id);
  if (i >= 0) toasts.splice(i, 1);
}
