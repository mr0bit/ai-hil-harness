import React, { useEffect, useRef, useState } from 'react';
import {
  GripHorizontal,
  Maximize2,
  Minimize2,
  Minus,
  PanelBottom,
  X,
} from 'lucide-react';

const MIN_W = 340;
const MIN_H = 240;

export default function FloatingWindow({
  id,
  title,
  icon: Icon,
  statusLabel,
  statusTone = 'green',
  zIndex = 40,
  zoomScale = 1,
  defaultPos = { x: 40, y: 18 },
  defaultSize = { width: 700, height: 440 },
  minimized = false,
  onFocus,
  onMinimize,
  onDock,
  onClose,
  onDragStart,
  onDragMove,
  onDragEnd,
  children,
}) {
  const [pos, setPos] = useState(defaultPos);
  const [size, setSize] = useState(defaultSize);
  const [maximized, setMaximized] = useState(false);

  const windowRef = useRef(null);
  const posRef = useRef(defaultPos);
  const sizeRef = useRef(defaultSize);
  const dragRef = useRef(null);
  const resizeRef = useRef(null);

  const callbacksRef = useRef({ onDragStart, onDragMove, onDragEnd, zoomScale });
  callbacksRef.current = { onDragStart, onDragMove, onDragEnd, zoomScale };

  useEffect(() => {
    const onMove = (e) => {
      const scale = callbacksRef.current.zoomScale || 1;
      if (dragRef.current) {
        const { startX, startY, origX, origY } = dragRef.current;
        const viewW = window.innerWidth / scale;
        const viewH = window.innerHeight / scale;
        const nextX = Math.max(
          8,
          Math.min(viewW - 220, origX + (e.clientX - startX) / scale)
        );
        const nextY = Math.max(
          4,
          Math.min(viewH - 160, origY + (e.clientY - startY) / scale)
        );
        posRef.current = { x: nextX, y: nextY };
        if (windowRef.current) {
          windowRef.current.style.transform = `translate3d(${nextX}px, ${nextY}px, 0)`;
        }
        callbacksRef.current.onDragMove?.(id, e);
        return;
      }

      if (resizeRef.current) {
        const { startX, startY, origW, origH, axis } = resizeRef.current;
        const viewW = window.innerWidth / scale;
        const viewH = window.innerHeight / scale;
        const maxW = Math.max(MIN_W, viewW - posRef.current.x - 16);
        const maxH = Math.max(MIN_H, viewH - posRef.current.y - 76);

        let nextW = origW;
        let nextH = origH;

        if (axis === 'right' || axis === 'corner') {
          nextW = Math.max(
            MIN_W,
            Math.min(maxW, origW + (e.clientX - startX) / scale)
          );
        }
        if (axis === 'bottom' || axis === 'corner') {
          nextH = Math.max(
            MIN_H,
            Math.min(maxH, origH + (e.clientY - startY) / scale)
          );
        }

        sizeRef.current = { width: nextW, height: nextH };
        if (windowRef.current) {
          windowRef.current.style.width = `${nextW}px`;
          windowRef.current.style.height = `${nextH}px`;
        }
      }
    };

    const onUp = (e) => {
      if (dragRef.current) {
        dragRef.current = null;
        if (windowRef.current) {
          windowRef.current.style.willChange = 'auto';
        }
        const snapped = callbacksRef.current.onDragEnd?.(id, e, posRef.current);
        if (!snapped) {
          setPos(posRef.current);
        }
      }
      if (resizeRef.current) {
        resizeRef.current = null;
        if (windowRef.current) {
          windowRef.current.style.willChange = 'auto';
        }
        setSize(sizeRef.current);
      }
    };

    window.addEventListener('pointermove', onMove, { passive: true });
    window.addEventListener('pointerup', onUp);
    return () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
    };
  }, [id]);

  const handleDragStart = (e) => {
    if (maximized) return;
    if (e.target.closest('button')) return;
    onFocus?.(id);
    if (windowRef.current) {
      windowRef.current.style.willChange = 'transform';
    }
    dragRef.current = {
      startX: e.clientX,
      startY: e.clientY,
      origX: posRef.current.x,
      origY: posRef.current.y,
    };
    callbacksRef.current.onDragStart?.(id, e);
  };

  const handleResizeStart = (axis) => (e) => {
    if (maximized) return;
    e.stopPropagation();
    e.preventDefault();
    onFocus?.(id);
    if (windowRef.current) {
      const scale = callbacksRef.current.zoomScale || 1;
      const rect = windowRef.current.getBoundingClientRect();
      sizeRef.current = { width: rect.width / scale, height: rect.height / scale };
      windowRef.current.style.willChange = 'width, height';
    }
    resizeRef.current = {
      axis,
      startX: e.clientX,
      startY: e.clientY,
      origW: sizeRef.current.width,
      origH: sizeRef.current.height,
    };
  };

  const pillClass =
    statusTone === 'orange'
      ? 'bg-[#FCECE7] text-[#C83D1A]'
      : statusTone === 'blue'
        ? 'bg-[#E5EFFC] text-[#2F5FA3]'
        : 'bg-[#E6F3E4] text-[#346238]';

  const windowStyle = maximized
    ? {
        inset: '8px 8px 60px 8px',
        zIndex,
        transform: 'none',
      }
    : {
        left: 0,
        top: 0,
        transform: `translate3d(${pos.x}px, ${pos.y}px, 0)`,
        width: `min(${size.width}px, calc(${100 / zoomScale}vw - 24px))`,
        height: `min(${size.height}px, calc(${100 / zoomScale}vh - 110px))`,
        zIndex,
      };

  return (
    <div
      ref={windowRef}
      style={windowStyle}
      onMouseDown={() => onFocus?.(id)}
      className={`floating-window-glass absolute flex flex-col overflow-hidden rounded-[22px] animate-fade-in ${
        minimized ? 'hidden' : ''
      }`}
    >
      {/* Draggable Header Bar */}
      <div
        onPointerDown={handleDragStart}
        className={`floating-window-header flex h-11 shrink-0 select-none items-center justify-between gap-2 border-b border-[#1C1F1B]/[0.07] bg-white/55 px-3.5 ${
          maximized ? 'cursor-default' : 'cursor-grab active:cursor-grabbing'
        }`}
      >
        <div className="flex min-w-0 items-center gap-2">
          <GripHorizontal className="h-3.5 w-3.5 shrink-0 text-[#9A9E96]" />
          {Icon && (
            <span className="floating-window-icon flex h-6 w-6 shrink-0 items-center justify-center rounded-lg bg-[#1C1F1B] text-white">
              <Icon className="h-3 w-3" strokeWidth={1.9} />
            </span>
          )}
          <span className="floating-window-title truncate text-[13px] font-semibold tracking-[-0.01em] text-[#1C1F1B]">
            {title}
          </span>
          {statusLabel && (
            <span
              className={`inline-flex shrink-0 items-center rounded-full px-2 py-0.5 font-mono text-[10px] font-semibold ${pillClass}`}
            >
              {statusLabel}
            </span>
          )}
        </div>

        <div className="flex items-center gap-1">
          {onMinimize && (
            <button
              type="button"
              onClick={() => onMinimize(id)}
              title="Minimize window"
              aria-label="Minimize window"
              className="floating-window-btn inline-flex h-7 w-7 items-center justify-center rounded-full text-[#5E625B] transition hover:bg-[#1C1F1B]/[0.07] hover:text-[#1C1F1B]"
            >
              <Minus className="h-3.5 w-3.5" />
            </button>
          )}
          {onDock && (
            <button
              type="button"
              onClick={() => onDock(id)}
              title="Dock into dashboard grid"
              aria-label="Dock into dashboard grid"
              className="floating-window-btn inline-flex h-7 w-7 items-center justify-center rounded-full text-[#5E625B] transition hover:bg-[#1C1F1B]/[0.07] hover:text-[#1C1F1B]"
            >
              <PanelBottom className="h-3.5 w-3.5" />
            </button>
          )}
          <button
            type="button"
            onClick={() => setMaximized((m) => !m)}
            title={maximized ? 'Restore window' : 'Maximize window'}
            aria-label={maximized ? 'Restore window' : 'Maximize window'}
            className="floating-window-btn inline-flex h-7 w-7 items-center justify-center rounded-full text-[#5E625B] transition hover:bg-[#1C1F1B]/[0.07] hover:text-[#1C1F1B]"
          >
            {maximized ? (
              <Minimize2 className="h-3.5 w-3.5" />
            ) : (
              <Maximize2 className="h-3.5 w-3.5" />
            )}
          </button>
          <button
            type="button"
            onClick={() => onClose?.(id)}
            title="Close window"
            aria-label="Close window"
            className="floating-window-btn inline-flex h-7 w-7 items-center justify-center rounded-full text-[#5E625B] transition hover:bg-[#FCECE7] hover:text-[#C83D1A]"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* Scrollable / Flex-ready Window Body */}
      <div className="floating-window-body @container flex min-h-0 min-w-0 flex-1 flex-col overflow-x-hidden overflow-y-auto p-3.5">
        {children}
      </div>

      {/* Edge & Corner Resize Handles (disabled when maximized) */}
      {!maximized && (
        <>
          <div
            onPointerDown={handleResizeStart('right')}
            aria-hidden="true"
            className="absolute bottom-4 right-0 top-11 w-2 cursor-ew-resize"
          />
          <div
            onPointerDown={handleResizeStart('bottom')}
            aria-hidden="true"
            className="absolute bottom-0 left-4 right-4 h-2 cursor-ns-resize"
          />
          <button
            type="button"
            onPointerDown={handleResizeStart('corner')}
            title="Resize window"
            aria-label="Resize window"
            className="group absolute bottom-0 right-0 flex h-5 w-5 cursor-nwse-resize items-end justify-end rounded-br-[22px] p-1 focus:outline-none"
          >
            <svg
              width="9"
              height="9"
              viewBox="0 0 9 9"
              className="text-[#8B8F87] transition group-hover:text-[#1C1F1B]"
              fill="none"
            >
              <path
                d="M8.2 1.5L1.5 8.2M8.2 5L5 8.2"
                stroke="currentColor"
                strokeWidth="1.25"
                strokeLinecap="round"
              />
            </svg>
          </button>
        </>
      )}
    </div>
  );
}
