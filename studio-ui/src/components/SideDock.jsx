import React from 'react';
import {
  AlertTriangle,
  Box,
  LayoutGrid,
  Radio,
  SlidersHorizontal,
} from 'lucide-react';

const DOCK_ITEMS = [
  { id: 'bench', label: 'Bench Operations', icon: LayoutGrid },
  { id: 'boot', label: 'Boot Studio', icon: Box },
  { id: 'uart', label: 'UART Consoles', icon: Radio },
  { id: 'logic', label: 'Logic & I2C', icon: SlidersHorizontal },
  { id: 'timeline', label: 'Events & Alerts', icon: AlertTriangle },
];

export default function SideDock({ activeTab, onTabChange, attachedCount }) {
  return (
    <aside
      aria-label="Primary navigation"
      className="fixed bottom-4 left-1/2 z-30 flex -translate-x-1/2 flex-row items-center gap-1.5 rounded-full p-2 liquid-glass lg:bottom-auto lg:left-6 lg:top-1/2 lg:w-[60px] lg:-translate-y-1/2 lg:translate-x-0 lg:flex-col lg:py-2.5 lg:px-0"
    >
      {DOCK_ITEMS.map(({ id, label, icon: Icon }) => {
        const active = activeTab === id;
        return (
          <div key={id} className="group relative flex items-center justify-center">
            <button
              type="button"
              onClick={() => onTabChange(id)}
              aria-label={label}
              aria-current={active ? 'page' : undefined}
              className={`relative flex h-11 w-11 items-center justify-center rounded-full transition-all duration-200 ${
                active
                  ? 'btn-signal text-white'
                  : 'text-[#4D514B] hover:bg-white/75 hover:text-[#1C1F1B]'
              }`}
            >
              <Icon className="h-[19px] w-[19px]" strokeWidth={active ? 2 : 1.75} />
              {id === 'uart' && attachedCount > 0 && (
                <span
                  className={`absolute -right-0.5 -top-0.5 flex h-4 min-w-4 items-center justify-center rounded-full px-1 font-mono text-[9.5px] font-semibold shadow-sm ${
                    active
                      ? 'bg-[#1C1F1B] text-white'
                      : 'bg-[#F05832] text-white'
                  }`}
                >
                  {attachedCount}
                </span>
              )}
            </button>

            {/* Hover tooltip pill (desktop) */}
            <span className="pointer-events-none absolute left-[calc(100%+14px)] hidden whitespace-nowrap rounded-full px-3 py-1.5 text-[11.5px] font-medium text-[#1C1F1B] opacity-0 transition-all duration-150 group-hover:translate-x-0.5 group-hover:opacity-100 liquid-glass lg:block">
              {label}
            </span>
          </div>
        );
      })}
    </aside>
  );
}
