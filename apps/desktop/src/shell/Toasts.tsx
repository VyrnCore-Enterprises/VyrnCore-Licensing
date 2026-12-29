import { CircleCheck, CircleX, Info, X } from 'lucide-react';
import { createContext, useCallback, useContext, useRef, useState, type ReactNode } from 'react';

export type ToastKind = 'success' | 'error' | 'info';
interface Toast {
  id: number;
  kind: ToastKind;
  text: string;
}

const ToastContext = createContext<(text: string, kind?: ToastKind) => void>(() => {});
export const useToast = () => useContext(ToastContext);

const icons = { success: CircleCheck, error: CircleX, info: Info };
const colours = { success: 'text-success', error: 'text-danger', info: 'text-cyan' };

/** Short confirmations in the corner. Errors also stay next to the form that caused them. */
export function Toasts({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const next = useRef(0);
  const drop = (id: number) => setToasts((all) => all.filter((t) => t.id !== id));
  const show = useCallback((text: string, kind: ToastKind = 'success') => {
    const id = ++next.current;
    setToasts((all) => [...all.slice(-3), { id, kind, text }]);
    setTimeout(() => drop(id), kind === 'error' ? 8000 : 4000);
  }, []);

  return (
    <ToastContext.Provider value={show}>
      {children}
      <div aria-live="polite" className="fixed right-4 bottom-4 z-50 flex w-80 flex-col gap-2">
        {toasts.map((toast) => {
          const Icon = icons[toast.kind];
          return (
            <div key={toast.id} className="arrive flex items-start gap-3 rounded-lg border border-line bg-raised p-3 text-sm shadow-xl shadow-black/40">
              <Icon size={18} aria-hidden className={`mt-0.5 shrink-0 ${colours[toast.kind]}`} />
              <span className="flex-1">{toast.text}</span>
              <button type="button" aria-label="Chiudi avviso" onClick={() => drop(toast.id)} className="text-muted hover:text-text">
                <X size={16} aria-hidden />
              </button>
            </div>
          );
        })}
      </div>
    </ToastContext.Provider>
  );
}
