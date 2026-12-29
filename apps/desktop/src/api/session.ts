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
}
