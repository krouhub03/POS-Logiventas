import { ReactNode } from "react";

export interface ModalHeaderProps {
  title: ReactNode;
  icon?: ReactNode;
  onClose?: () => void;
  subtitle?: ReactNode;
  rightContent?: ReactNode;
}

export function ModalHeader({ title, icon, onClose, subtitle, rightContent }: ModalHeaderProps) {
  return (
    <div className="shrink-0 px-6 py-4 bg-slate-50 dark:bg-slate-950/80 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between gap-4">
      <div className="flex items-center gap-3 min-w-0">
        {icon && <span className="text-xl flex-shrink-0">{icon}</span>}
        <div className="min-w-0">
          <h2 className="text-base font-bold text-slate-900 dark:text-white leading-tight truncate">
            {title}
          </h2>
          {subtitle && (
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5 truncate">
              {subtitle}
            </p>
          )}
        </div>
      </div>

      <div className="flex items-center gap-3 shrink-0">
        {rightContent}
        {onClose && (
          <button
            type="button"
            onClick={onClose}
            className="text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 transition-colors rounded-lg p-1 text-base font-bold cursor-pointer"
            title="Cerrar (Esc)"
          >
            ✕
          </button>
        )}
      </div>
    </div>
  );
}
