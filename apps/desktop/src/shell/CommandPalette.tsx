import { useEffect, useRef, useState } from 'react';
import { useNavigate } from 'react-router';
import type { Destination } from './navigation';

/** Ctrl+K: type where to go. */
export function CommandPalette({ destinations, onClose }: { destinations: Destination[]; onClose: () => void }) {
  const [text, setText] = useState('');
  const [selected, setSelected] = useState(0);
  const navigate = useNavigate();
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);
  const matches = destinations.filter((d) => d.label.toLowerCase().includes(text.trim().toLowerCase()));
  const go = (destination?: Destination) => {
    if (!destination) return;
    navigate(destination.to);
    onClose();
  };

  return (
    <div className="fixed inset-0 z-40 bg-black/60 p-4 pt-[12vh]" onMouseDown={onClose}>
      <div role="dialog" aria-modal="true" aria-label="Vai a" className="arrive mx-auto max-w-md overflow-hidden rounded-lg border border-line bg-surface shadow-2xl" onMouseDown={(e) => e.stopPropagation()}>
        <input
          ref={input}
          aria-label="Cerca una sezione"
          placeholder="Cerca una sezione…"
          value={text}
          className="w-full border-b border-line bg-transparent px-4 py-3 outline-none"
          onChange={(e) => {
            setText(e.target.value);
            setSelected(0);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Escape') onClose();
            if (e.key === 'Enter') go(matches[selected]);
            if (e.key === 'ArrowDown') {
              e.preventDefault();
              setSelected((i) => Math.min(i + 1, matches.length - 1));
            }
            if (e.key === 'ArrowUp') {
              e.preventDefault();
              setSelected((i) => Math.max(i - 1, 0));
            }
          }}
        />
        <ul className="max-h-80 overflow-auto p-1.5">
          {matches.map((d, i) => (
            <li key={d.to}>
              <button type="button" onMouseEnter={() => setSelected(i)} onClick={() => go(d)} className={`flex w-full items-center gap-3 rounded-md px-3 py-2 text-left text-sm ${i === selected ? 'bg-raised' : ''}`}>
                <d.icon size={17} aria-hidden className="text-muted" />
                {d.label}
              </button>
            </li>
          ))}
          {matches.length === 0 && <li className="px-3 py-2 text-sm text-muted">Nessuna sezione con questo nome.</li>}
        </ul>
      </div>
    </div>
  );
}
