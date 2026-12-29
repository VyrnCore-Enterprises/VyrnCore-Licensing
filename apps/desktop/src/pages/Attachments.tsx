import { useState } from 'react';
import { describe, useApp } from '../api/client';
import { useSend } from '../api/hooks';
import { Alert, Button, Card } from '../ds';

async function toBase64(file: File) {
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = '';
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(binary);
}

export function Attachments({
  title,
  files,
  uploadPath,
  downloadPath,
  archivePath,
  writable,
}: {
  title: string;
  files: { id: string; file_name: string; size_bytes: number }[];
  uploadPath: string;
  downloadPath: (id: string) => string;
  archivePath?: (id: string) => string;
  writable: boolean;
}) {
  const { api, session } = useApp();
  const [saved, setSaved] = useState('');
  const send = useSend();
  const [failure, setFailure] = useState<unknown>(null);

  async function upload(input: HTMLInputElement) {
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    setFailure(null);
    if (file.size > 5 * 1024 * 1024) return setFailure(new Error('Il file supera 5 MB.'));
    send.mutate({
      method: 'POST',
      path: uploadPath,
      body: { file_name: file.name, content_type: file.type, data_base64: await toBase64(file) },
    });
  }

  async function download(id: string, fileName: string) {
    setFailure(null);
    try {
      const content = await api<{ content_type: string; data_base64: string }>('GET', downloadPath(id));
      setSaved(await session.saveFile(fileName, content.content_type, content.data_base64));
    } catch (error) {
      setFailure(error);
    }
  }

  const error = failure ?? send.error;
  return (
    <Card title={title}>
      <ul className="mb-4 space-y-2 text-sm">
        {files.map((file) => (
          <li key={file.id} className="flex flex-wrap items-center gap-3">
            <span>{file.file_name}</span>
            <span className="text-muted">{Math.ceil(file.size_bytes / 1024)} KB</span>
            <Button variant="secondary" onClick={() => download(file.id, file.file_name)}>Scarica</Button>
            {writable && archivePath && (
              <Button variant="danger" onClick={() => send.mutate({ method: 'PUT', path: archivePath(file.id), body: {} })}>Archivia</Button>
            )}
          </li>
        ))}
        {files.length === 0 && <li className="text-muted">Nessun allegato.</li>}
      </ul>
      {writable && (
        <label className="block text-sm">
          Carica un file (PNG, JPEG, WebP o PDF, massimo 5 MB)
          <input type="file" accept="image/png,image/jpeg,image/webp,application/pdf" className="mt-1 block" onChange={(e) => upload(e.target)} />
        </label>
      )}
      {saved && <Alert tone="success">{saved}</Alert>}
      {error ? <Alert>{describe(error)}</Alert> : null}
    </Card>
  );
}
