import { invoke } from '@tauri-apps/api/core';
import type { Connection, Session } from './session';

/** Desktop: the Rust core runs the login and holds the tokens. */
export const tauriSession: Session = {
  isSignedIn: () => invoke<boolean>('auth_status'),
  signIn: () => invoke('auth_sign_in'),
  signOut: () => invoke('auth_sign_out'),
  saveFile: async (fileName, _contentType, dataBase64) =>
    `File salvato in ${await invoke<string>('save_file', { fileName, dataBase64 })}`,
  request: (method, path, body, idempotencyKey) =>
    invoke('api_request', {
      method,
      path,
      body: body ?? null,
      idempotencyKey: idempotencyKey ?? null,
    }),
  desktop: {
    notify: (title, body) => invoke('notify', { title, body }),
    serverReachable: () => invoke<boolean>('server_status'),
    setTheme: (theme) => invoke('set_theme', { theme }),
    updateAvailable: () => invoke<string | null>('update_available'),
    installUpdate: () => invoke('install_update'),
    connection: () => invoke<Connection>('get_connection'),
    setConnection: (connection) => invoke('set_connection', { connection }),
  },
};
