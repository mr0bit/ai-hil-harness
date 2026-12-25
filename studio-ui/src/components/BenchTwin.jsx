import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { Group, Panel, Separator } from 'react-resizable-panels';
import {
  Activity,
  ArrowUpRight,
  Cpu,
  LayoutPanelTop,
  Power,
  RotateCcw,
  Sparkles,
  Terminal,
  Usb,
} from 'lucide-react';
import { BOARD_INFO as DEFAULT_BOARD_INFO, DFU_STAGES, HELLO_WORLD_STEPS } from '../data/mockBench';
import { SPLIT_SIDE_LABELS, containsLeaf } from '../utils/dockTree';

const OUTER_LAYOUT_KEY = 'ai-hil:bench-outer-layout';

function readSavedOuterLayout() {
  try {
    const raw = window.localStorage.getItem(OUTER_LAYOUT_KEY);
    if (!raw) return undefined;
    const parsed = JSON.parse(raw);
    if (
      parsed &&
      typeof parsed['bench-main'] === 'number' &&
      typeof parsed['bench-sidebar'] === 'number'
    ) {
      return parsed;
    }
  } catch {
    // ignore storage errors
  }
  return undefined;
}

function ResizeHandle({ orientation = 'vertical', id }) {
  const isVertical = orientation === 'vertical';
  return (
    <Separator
      id={id}
      className={`flowos-sep ${isVertical ? 'flowos-sep-v' : 'flowos-sep-h'}`}
    >
      <span className="flowos-sep-pill" aria-hidden="true" />
    </Separator>
  );
}

function LocalSplitOverlay({ side, label }) {
  const rectClass =
    side === 'top'
      ? 'inset-x-0 top-0 h-1/2'
      : side === 'bottom'
        ? 'inset-x-0 bottom-0 h-1/2'
        : side === 'left'
          ? 'inset-y-0 left-0 w-1/2'
          : 'inset-y-0 right-0 w-1/2';

  return (
    <div
      aria-hidden="true"
      className={`local-split-preview absolute z-[68] flex items-center justify-center rounded-[18px] transition-all duration-100 ${rectClass}`}
    >
      <span className="rounded-full bg-[#F05832] px-3 py-1 font-mono text-[10.5px] font-semibold tracking-tight text-white shadow-sm">
        {label ?? SPLIT_SIDE_LABELS[side] ?? 'Split'}
      </span>
    </div>
  );
}

export default function BenchTwin({
  boardInfo = DEFAULT_BOARD_INFO,
  portCount = 4,
  activeSignal,
  dfuState,
  helloState,
  openWindows = {},
  minimizedFloating = {},
  minimizedPinned = {},
  dockTree = null,
  visibleTree = null,
  attachedCount = 0,
  renderPinnedPane,
  stageRef = null,
  activeDrag = null,
  localDropTarget = null,
  onTriggerPin,
  onOpenWindow,
  onToggleDock,
  onRestoreWidget,
  onQuickDfu,
  onRunHello,
  confirmColdReset = true,
}) {
  const [coldArmed, setColdArmed] = useState(false);

  useEffect(() => {
    if (!coldArmed) return;
    const t = setTimeout(() => setColdArmed(false), 3500);
    return () => clearTimeout(t);
  }, [coldArmed]);

  const isWarm = activeSignal === 'warm';
  const isCold = activeSignal === 'cold';
  const isDfuRunning = Boolean(dfuState?.running);
  const isHelloRunning = Boolean(helloState?.running);
  const isBooting = isDfuRunning || isHelloRunning;
  const showProgress = isBooting;
  const dfuPct = isDfuRunning ? dfuState.progress ?? 0 : 0;
  const activePct = isDfuRunning
    ? dfuPct
    : isHelloRunning
      ? Math.min(
          99,
          Math.round(
            ((Math.max(0, helloState.stepIndex ?? 0) + 0.5) /
              HELLO_WORLD_STEPS.length) *
              100
          )
        )
      : 0;
  const phaseCaption = isDfuRunning
    ? DFU_STAGES[
        Math.min(Math.max(0, dfuState.stageIndex ?? 0), DFU_STAGES.length - 1)
      ]?.file ?? 'dfu'
    : isHelloRunning
      ? HELLO_WORLD_STEPS[
          Math.min(
            Math.max(0, helloState.stepIndex ?? 0),
            HELLO_WORLD_STEPS.length - 1
          )
        ]?.label ?? 'uart'
      : '';

  const handleColdClick = () => {
    if (confirmColdReset && !coldArmed) {
      setColdArmed(true);
      return;
    }
    setColdArmed(false);
    onTriggerPin?.('cold');
  };

  const statusLabel = isDfuRunning
    ? 'Booting'
    : isHelloRunning
      ? 'Verifying'
      : isWarm || isCold
        ? 'Resetting'
        : 'Active';

  const statusClass =
    isDfuRunning || isHelloRunning || isWarm || isCold
      ? 'bg-[#FCECE7] text-[#C83D1A]'
      : 'bg-[#E6F3E4] text-[#157A3D]';

  const benchInTree = containsLeaf(dockTree, 'bench');
  const benchMinimized = Boolean(
    (benchInTree && minimizedPinned.bench) ||
      (openWindows.bench && minimizedFloating.bench)
  );
  const benchMeta = benchMinimized
    ? `${boardInfo.shortName} · Minimized`
    : benchInTree
      ? `${boardInfo.shortName} · Pinned`
      : openWindows.bench
        ? `${boardInfo.shortName} · Floating`
        : `${boardInfo.shortName} · Closed`;

  const activityInTree = containsLeaf(dockTree, 'activity');
  const activityMinimized = Boolean(
    (activityInTree && minimizedPinned.activity) ||
      (openWindows.activity && minimizedFloating.activity)
  );
  const activityMeta = activityMinimized
    ? 'Live · Minimized'
    : activityInTree
      ? 'Live · Pinned'
      : openWindows.activity
        ? 'Live · Floating'
        : 'Live · Dock';

  const interfaces = [
    {
      id: 'bench',
      label: 'Bench Twin',
      meta: benchMeta,
      icon: Cpu,
      dotColor:
        isDfuRunning || isHelloRunning || isWarm || isCold
          ? '#F05832'
          : benchMinimized
            ? '#8B8F87'
            : '#157A3D',
    },
    {
      id: 'uart',
      label: 'UART PTY',
      meta: `${portCount} ports · ${attachedCount} attached`,
      icon: Terminal,
      dotColor: attachedCount > 0 ? '#F05832' : '#157A3D',
    },
    {
      id: 'dfu',
      label: 'USB DFU',
      meta: isDfuRunning ? `Booting · ${dfuPct}%` : 'Ready',
      icon: Usb,
      dotColor: isDfuRunning ? '#F05832' : '#157A3D',
    },
    {
      id: 'logic',
      label: 'Logic / I2C',
      meta: 'CH0/CH1 · Idle',
      icon: Activity,
      dotColor: '#0B6BC4',
    },
    {
      id: 'xds110',
      label: 'XDS110',
      meta: boardInfo.xdsSerial,
      icon: Cpu,
      dotColor: '#157A3D',
    },
    {
      id: 'activity',
      label: 'MCP Activity',
      meta: activityMeta,
      icon: Activity,
      dotColor: activityMinimized ? '#8B8F87' : '#157A3D',
    },
  ];

  const actions = [
    {
      id: 'warm',
      label: 'Warm Reset',
      sub: isWarm ? 'Pulsing D2…' : 'D2 · RESETz',
      icon: RotateCcw,
      variant: isWarm ? 'green' : 'default',
      disabled: isWarm,
      onClick: () => onTriggerPin?.('warm'),
    },
    {
      id: 'cold',
      label: 'Cold Reset',
      sub: isCold ? 'Pulsing D3…' : coldArmed ? 'Click again' : 'D3 · PORz',
      icon: Power,
      variant: coldArmed || isCold ? 'orange' : 'default',
      disabled: isCold,
      onClick: handleColdClick,
    },
    {
      id: 'dfu',
      label: 'DFU Boot',
      sub: isDfuRunning ? `Sending ${dfuPct}%` : 'USB RAM',
      icon: Usb,
      variant: isDfuRunning
        ? 'green'
        : !isHelloRunning && !isWarm && !isCold && !coldArmed
          ? 'green'
          : 'default',
      disabled: isDfuRunning,
      onClick: () => onQuickDfu?.(),
    },
    {
      id: 'uart-boot',
      label: 'UART Boot',
      sub: isHelloRunning ? 'Verifying…' : 'Hello World',
      icon: Sparkles,
      variant: isHelloRunning ? 'green' : 'default',
      disabled: isHelloRunning,
      onClick: () => onRunHello?.(),
    },
  ];

  const savedOuterLayout = useMemo(() => readSavedOuterLayout(), []);
  const handleOuterLayoutChanged = useCallback((layout) => {
    try {
      window.localStorage.setItem(OUTER_LAYOUT_KEY, JSON.stringify(layout));
    } catch {
      // ignore storage errors
    }
  }, []);

  const renderTreeNode = (node) => {
    if (!node) return null;

    if (node.type === 'leaf') {
      const isDropTarget =
        Boolean(activeDrag) &&
        localDropTarget?.targetId === node.id &&
        activeDrag.id !== node.id;

      return (
        <div
          data-pane-id={node.id}
          className="relative flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
        >
          {renderPinnedPane?.(node.id)}
          {isDropTarget && <LocalSplitOverlay side={localDropTarget.side} />}
        </div>
      );
    }

    const [leftNode, rightNode] = node.children;
    const isHorizontalSplit = node.orientation === 'horizontal';

    return (
      <Group
        key={node.id}
        id={node.id}
        orientation={node.orientation}
        className="h-full min-h-0 w-full"
      >
        <Panel
          id={`${node.id}-a`}
          defaultSize="50%"
          minSize={96}
          className="flex min-h-0 min-w-0 flex-col overflow-hidden"
        >
          {renderTreeNode(leftNode)}
        </Panel>
        <ResizeHandle
          orientation={isHorizontalSplit ? 'vertical' : 'horizontal'}
          id={`sep-${node.id}`}
        />
        <Panel
          id={`${node.id}-b`}
          defaultSize="50%"
          minSize={96}
          className="flex min-h-0 min-w-0 flex-col overflow-hidden"
        >
          {renderTreeNode(rightNode)}
        </Panel>
      </Group>
    );
  };

  const isRootDrop =
    Boolean(activeDrag) && localDropTarget?.targetId === '__root__';

  return (
    <section className="flex h-full min-h-0 min-w-0 flex-1">
      <Group
        orientation="horizontal"
        id="bench-outer"
        defaultLayout={savedOuterLayout}
        onLayoutChanged={handleOuterLayoutChanged}
        className="h-full min-h-0 w-full"
      >
        {/* LEFT / CENTER: Recursive Binary Split Tree Stage */}
        <Panel
          id="bench-main"
          defaultSize="77%"
          minSize={320}
          className="flex min-h-0 min-w-0 flex-col"
        >
          <div
            ref={stageRef}
            className="relative flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-[26px]"
          >
            {visibleTree ? (
              renderTreeNode(visibleTree)
            ) : (
              <div className="stage-card flex h-full min-h-0 w-full flex-col items-center justify-center gap-3 rounded-[26px] p-6 text-center">
                <div className="flex h-11 w-11 items-center justify-center rounded-2xl bg-white/90 text-[#5E625B] shadow-sm">
                  <Cpu className="h-5 w-5" strokeWidth={1.7} />
                </div>
                <div>
                  <div className="text-[14px] font-semibold text-[#1C1F1B]">
                    No pinned panes visible
                  </div>
                  <p className="mt-0.5 text-[12px] text-[#6D7269]">
                    Drag a floating window here to pin it, or restore the Bench Twin.
                  </p>
                </div>
                <div className="flex flex-wrap items-center justify-center gap-2">
                  <button
                    type="button"
                    onClick={() => onRestoreWidget?.('bench')}
                    className="btn-signal inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-[12px] font-semibold"
                  >
                    <Cpu className="h-3.5 w-3.5" />
                    <span>Restore HW Bench Twin</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => onToggleDock?.('uart')}
                    className="glass-pill inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-[12px] font-medium text-[#1C1F1B] transition hover:bg-white"
                  >
                    <Terminal className="h-3.5 w-3.5" />
                    <span>Pin UART PTY</span>
                  </button>
                </div>
              </div>
            )}

            {/* Outer edge quick-pin preview (empty stage or pointer near border) */}
            {isRootDrop && (
              <div
                aria-hidden="true"
                className="pointer-events-none absolute inset-0 z-[70] overflow-hidden rounded-[26px]"
              >
                <LocalSplitOverlay
                  side={localDropTarget.side}
                  label={
                    visibleTree
                      ? `Pin · Outer ${localDropTarget.side[0].toUpperCase()}${localDropTarget.side.slice(1)}`
                      : 'Release to Pin'
                  }
                />
              </div>
            )}
          </div>
        </Panel>

        <ResizeHandle orientation="vertical" id="sep-outer" />

        {/* ================================================================= */}
        {/* RIGHT-SIDE LIQUID-GLASS BOARD PLUGIN PANEL (2 CLEAR SECTIONS)     */}
        {/* ================================================================= */}
        <Panel
          id="bench-sidebar"
          defaultSize="23%"
          minSize={252}
          maxSize={480}
          className="flex min-h-0 min-w-0 flex-col"
        >
          <aside className="bench-sidebar @container liquid-glass flex h-full min-h-0 min-w-0 flex-col gap-3 overflow-x-hidden overflow-y-auto rounded-[26px] p-3.5 @xs:p-4">
            {/* Compact Header */}
            <div className="bench-sidebar-header flex items-start justify-between gap-2 border-b border-[#1C1F1B]/[0.06] pb-3">
              <div className="min-w-0">
                <div className="font-mono text-[9.5px] font-semibold uppercase tracking-wider text-[#6D7269]">
                  Board Plugin · {boardInfo.shortName}
                </div>
                <div className="mt-0.5 flex items-center gap-2">
                  <span className="bench-sidebar-title truncate text-[16px] font-semibold tracking-[-0.015em] text-[#1C1F1B]">
                    {boardInfo.shortName} EVM
                  </span>
                  <span
                    className={`inline-flex shrink-0 items-center rounded-full px-2 py-0.5 text-[10px] font-semibold ${statusClass}`}
                  >
                    {statusLabel}
                  </span>
                </div>
                <div className="mt-0.5 font-mono text-[10px] text-[#7A7E76]">
                  {boardInfo.bootMode} · {boardInfo.firmataPort || 'No Reset'}
                </div>
              </div>

              {showProgress && (
                <div className="shrink-0 text-right animate-fade-in">
                  <div className="font-doto text-[28px] font-semibold leading-none text-[#1C1F1B]">
                    {activePct}
                    <span className="ml-0.5 font-sans text-[11px] font-medium text-[#686C64]">
                      %
                    </span>
                  </div>
                  <div className="mt-0.5 font-mono text-[9.5px] text-[#8B8F87]">
                    {phaseCaption}
                  </div>
                </div>
              )}
            </div>

            {/* SECTION 1: INTERFACES */}
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between px-0.5">
                <span className="font-mono text-[10px] font-semibold uppercase tracking-wider text-[#7A7E76]">
                  Interfaces
                </span>
                <span className="font-mono text-[9.5px] text-[#8B8F87]">
                  float or pin split
                </span>
              </div>

              <div className="bench-interface-list space-y-1.5">
                {interfaces.map((item) => {
                  const Icon = item.icon;
                  const isOpen = Boolean(openWindows[item.id]);
                  const isDocked = containsLeaf(dockTree, item.id);
                  const isMin = Boolean(
                    (isDocked && minimizedPinned[item.id]) ||
                      (isOpen && minimizedFloating[item.id])
                  );
                  return (
                    <div
                      key={item.id}
                      className={`bench-interface-row group flex w-full items-center justify-between gap-1.5 rounded-2xl border px-2.5 py-2 transition ${
                        isDocked && !isMin
                          ? 'border-[#F05832]/30 bg-white/95 shadow-sm ring-1 ring-[#F05832]/20'
                          : isOpen && !isMin
                            ? 'border-[#1C1F1B]/15 bg-white/95 shadow-sm ring-1 ring-[#F05832]/30'
                            : isMin
                              ? 'border-dashed border-[#1C1F1B]/18 bg-white/50'
                              : 'border-white/85 bg-white/62 hover:bg-white/90'
                      }`}
                    >
                      <button
                        type="button"
                        onClick={() =>
                          isMin
                            ? onRestoreWidget?.(item.id)
                            : onOpenWindow?.(item.id)
                        }
                        title={
                          isMin
                            ? `Restore ${item.label}`
                            : `Open ${item.label} floating window`
                        }
                        className="flex min-w-0 flex-1 items-center gap-2.5 text-left"
                      >
                        <span
                          className={`bench-interface-icon flex h-8 w-8 shrink-0 items-center justify-center rounded-xl transition ${
                            (isOpen || isDocked) && !isMin
                              ? 'bg-[#1C1F1B] text-white'
                              : 'bg-[#EFEFE8]/90 text-[#3B3F39] group-hover:bg-[#1C1F1B] group-hover:text-white'
                          }`}
                        >
                          <Icon className="h-3.5 w-3.5" strokeWidth={1.85} />
                        </span>
                        <div className="min-w-0">
                          <div className="flex items-center gap-1.5">
                            <span className="bench-interface-label truncate text-[12.5px] font-semibold text-[#1C1F1B]">
                              {item.label}
                            </span>
                            <span
                              className="h-1.5 w-1.5 shrink-0 rounded-full"
                              style={{ backgroundColor: item.dotColor }}
                            />
                          </div>
                          <div className="bench-interface-meta truncate font-mono text-[10px] text-[#6D7269]">
                            {item.meta}
                          </div>
                        </div>
                      </button>

                      <div className="flex shrink-0 items-center gap-1">
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            if (isDocked && isMin) {
                              onRestoreWidget?.(item.id);
                            } else {
                              onToggleDock?.(item.id);
                            }
                          }}
                          title={
                            isDocked && isMin
                              ? `Restore pinned ${item.label}`
                              : isDocked
                                ? `Unpin ${item.label}`
                                : `Pin ${item.label} into split grid`
                          }
                          aria-label={
                            isDocked && isMin
                              ? `Restore pinned ${item.label}`
                              : isDocked
                                ? `Unpin ${item.label}`
                                : `Pin ${item.label} into split grid`
                          }
                          className={`bench-interface-action-btn flex h-6 w-6 items-center justify-center rounded-lg transition ${
                            isDocked
                              ? 'bg-[#FCECE7] text-[#F05832]'
                              : 'bg-[#F4F4EE] text-[#5E625B] hover:bg-white hover:text-[#1C1F1B]'
                          }`}
                        >
                          <LayoutPanelTop className="h-3.5 w-3.5" strokeWidth={1.85} />
                        </button>
                        <button
                          type="button"
                          onClick={() => onOpenWindow?.(item.id)}
                          title={`Pop out ${item.label} floating window`}
                          aria-label={`Pop out ${item.label} floating window`}
                          className={`bench-interface-action-btn flex h-6 w-6 items-center justify-center rounded-lg transition ${
                            isOpen
                              ? 'bg-[#FCECE7] text-[#F05832]'
                              : 'bg-[#F4F4EE] text-[#5E625B] hover:bg-white hover:text-[#1C1F1B]'
                          }`}
                        >
                          <ArrowUpRight className="h-3.5 w-3.5" strokeWidth={1.9} />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>

            {/* SECTION 2: ACTIONS */}
            <div className="mt-auto flex flex-col gap-1.5 pt-1">
              <div className="flex items-center justify-between px-0.5">
                <span className="font-mono text-[10px] font-semibold uppercase tracking-wider text-[#7A7E76]">
                  Actions
                </span>
                <span className="font-mono text-[9.5px] text-[#8B8F87]">
                  hardware control
                </span>
              </div>

              <div className="bench-action-grid grid grid-cols-2 gap-2">
                {actions.map((act) => {
                  const Icon = act.icon;
                  const isGreen = act.variant === 'green';
                  const isOrange = act.variant === 'orange';
                  const isFeatured = isGreen || isOrange;

                  return (
                    <button
                      key={act.id}
                      type="button"
                      disabled={act.disabled}
                      onClick={act.onClick}
                      className={`bench-action-tile group flex min-h-[96px] min-w-0 flex-col justify-between overflow-hidden rounded-2xl p-2.5 text-left transition active:scale-[0.98] disabled:opacity-80 @xs:min-h-[104px] @xs:p-3 ${
                        isGreen
                          ? 'bg-[#1DA75A] text-white shadow-[0_10px_24px_-8px_rgba(29,167,90,0.55)] hover:bg-[#19964F]'
                          : isOrange
                            ? 'bg-[#F05832] text-white shadow-[0_10px_24px_-8px_rgba(240,88,50,0.55)] hover:bg-[#E04A24]'
                            : 'border border-white/90 bg-white/82 text-[#1C1F1B] shadow-[0_6px_18px_-12px_rgba(28,30,24,0.14)] hover:bg-white'
                      }`}
                    >
                      <div className="flex w-full min-w-0 items-start justify-between gap-1">
                        <Icon
                          className={`h-4 w-4 shrink-0 ${
                            isFeatured
                              ? 'text-white'
                              : 'text-[#3B3F39] group-hover:text-[#1C1F1B]'
                          } ${act.id === 'warm' && isWarm ? 'animate-spin' : ''}`}
                          strokeWidth={1.75}
                        />
                        <span
                          className={`flex h-6 w-6 shrink-0 items-center justify-center rounded-lg transition ${
                            isFeatured
                              ? 'bg-white/20 text-white'
                              : 'bg-[#F3F3ED] text-[#4D514B] group-hover:bg-[#E9E9E1]'
                          }`}
                        >
                          <ArrowUpRight className="h-3.5 w-3.5" strokeWidth={1.9} />
                        </span>
                      </div>

                      <div className="mt-2.5 min-w-0">
                        <div
                          className={`bench-action-label truncate text-[12.5px] font-semibold leading-tight tracking-[-0.01em] @xs:text-[13px] ${
                            isFeatured ? 'text-white' : 'text-[#1C1F1B]'
                          }`}
                        >
                          {act.label}
                        </div>
                        <div
                          className={`bench-action-sub mt-0.5 truncate font-mono text-[10px] leading-tight ${
                            isFeatured ? 'text-white/85' : 'text-[#7A7E76]'
                          }`}
                        >
                          {act.sub}
                        </div>
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>
          </aside>
        </Panel>
      </Group>
    </section>
  );
}
