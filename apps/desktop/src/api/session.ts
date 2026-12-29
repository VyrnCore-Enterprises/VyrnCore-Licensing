/** How the UI signs in and reaches the Admin API. Tokens stay behind this interface. */
export interface Session {
  isSignedIn(): Promise<boolean>;
  signIn(): Promise<void>;
  signOut(): Promise<void>;
  request(
    method: string,
    path: string,
    body?: unknown,
    idempotencyKey?: string,
  ): Promise<{ status: number; body: unknown }>;
  /** Saves a file received from the API; returns what to tell the user. */
  saveFile(fileName: string, contentType: string, dataBase64: string): Promise<string>;
  /** What only the desktop shell can do. Absent in the browser used for development. */
  desktop?: Desktop;
}

export interface Connection {
  api_url: string;
  issuer: string;
  client_id: string;
}

export interface Desktop {
  /** A Windows notification, shown only if the user has them on. */
  notify(title: string, body: string): Promise<void>;
  serverReachable(): Promise<boolean>;
  /** Colours the window frame; null follows Windows. */
  setTheme(theme: 'light' | 'dark' | null): Promise<void>;
  /** The version waiting to be installed, if any. */
  updateAvailable(): Promise<string | null>;
  /** Installs it and restarts the application. */
  installUpdate(): Promise<void>;
  connection(): Promise<Connection>;
  /** Only while signed out: a token must never reach a server it was not issued for. */
  setConnection(connection: Connection): Promise<void>;
}
