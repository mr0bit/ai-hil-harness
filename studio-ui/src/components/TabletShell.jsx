import React, { useState } from 'react';
import { Group, Panel, Separator } from 'react-resizable-panels';
import {
  Activity,
  Cpu,
  Rocket,
  Terminal,
} from 'lucide-react';

const PRIMARY_LEFT_TABS = [
  { id: 'bench', label: 'Bench', icon: Cpu },
  { id: 'dfu', label: 'Boot', icon: Rocket },
];

const SECONDARY_RIGHT_TABS = [
  { id: 'uart', label: 'UART', icon: Terminal },
  { id: 'logic', label: 'Logic', icon: Activity },
  { id: 'xds110', label: 'XDS110', icon: Cpu },
  { id: 'activity', label: 'MCP', icon: Activity },
];

export default function TabletShell({
  isPortrait,
  attachedCount = 0,
  renderWidget,
}) {
  const [leftTab, setLeftTab] = useState('bench');
  const [rightTab, setRightTab] = useState('uart');

  const orientation = isPortrait ? 'vertical' : 'horizontal';
  const sepClass = isPortrait ? 'flowos-sep-h tablet-sep-h' : 'flowos-sep-v tablet-sep-v';

  return (
    <div className="flex h-full min-h-0 min-w-0 flex-1 flex-col gap-2">
      {/* Compact switcher bar for secondary widgets */}
      <div className="flex shrink-0 items-center justify-between gap-2 overflow-x-auto pb-0.5">
        <div
          className="flex shrink-0 items-center gap-1 rounded-full p-1"
          style={{
            backgroundColor: 'var(--surface-card)',
            border: '1px solid var(--border-subtle)',
          }}
        >
          {PRIMARY_LEFT_TABS.map(({ id, label, icon: Icon }) => {
            const active = leftTab === id;
            return (
              <button
                key={id}
                type="button"
                onClick={() => setLeftTab(id)}
                className="inline-flex min-h-[34px] items-center gap-1.5 rounded-full px-3 text-[11.5px] font-medium transition"
                style={{
                  backgroundColor: active ? 'var(--accent-soft)' : 'transparent',
                  color: active ? 'var(--accent)' : 'var(--ink-secondary)',
                }}
              >
                <Icon className="h-3.5 w-3.5" />
                <span>{label}</span>
              </button>
            );
          })}
        </div>

        <div
          className="flex shrink-0 items-center gap-1 rounded-full p-1"
          style={{
            backgroundColor: 'var(--surface-card)',
            border: '1px solid var(--border-subtle)',
          }}
        >
          {SECONDARY_RIGHT_TABS.map(({ id, label, icon: Icon }) => {
            const active = rightTab === id;
            return (
              <button
                key={id}
                type="button"
                onClick={() => setRightTab(id)}
                className="inline-flex min-h-[34px] items-center gap-1.5 rounded-full px-3 text-[11.5px] font-medium transition"
                style={{
                  backgroundColor: active ? 'var(--accent-soft)' : 'transparent',
                  color: active ? 'var(--accent)' : 'var(--ink-secondary)',
                }}
              >
                <Icon className="h-3.5 w-3.5" />
                <span>{label}</span>
                {id === 'uart' && attachedCount > 0 && (
                  <span
                    className="rounded-full px-1.5 py-0.5 font-mono text-[9px] font-semibold leading-none"
                    style={{ backgroundColor: 'var(--accent)', color: '#ffffff' }}
                  >
                    {attachedCount}
                  </span>
                )}
              </button>
            );
          })}
        </div>
      </div>

      {/* 2-pane split without floating windows */}
      <div className="flex min-h-0 flex-1">
        <Group
          orientation={orientation}
          id={`tablet-split-${orientation}`}
          className="h-full min-h-0 w-full"
        >
          <Panel
            id="tablet-primary"
            defaultSize="52%"
            minSize={180}
            className="flex min-h-0 min-w-0 flex-col overflow-hidden"
          >
            <div
              className={`@container flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-[22px] ${
                leftTab === 'bench' ? 'stage-card p-1.5' : 'glass-card overflow-y-auto p-3'
              }`}
            >
              {renderWidget(leftTab)}
            </div>
          </Panel>

          <Separator
            id="tablet-sep"
            className={`flowos-sep tablet-sep ${sepClass}`}
          >
            <span className="flowos-sep-pill" aria-hidden="true" />
          </Separator>

          <Panel
            id="tablet-secondary"
            defaultSize="48%"
            minSize={180}
            className="flex min-h-0 min-w-0 flex-col overflow-hidden"
          >
            <div
              className={`@container flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-[22px] glass-card ${
                rightTab === 'uart'
                  ? 'p-0'
                  : rightTab === 'activity'
                    ? 'p-2'
                    : 'overflow-y-auto p-3'
              }`}
            >
              {renderWidget(rightTab)}
            </div>
          </Panel>
        </Group>
      </div>
    </div>
  );
}
