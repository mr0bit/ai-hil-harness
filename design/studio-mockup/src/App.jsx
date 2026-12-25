import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  CheckCircle2,
  Copy,
  Cpu,
  ExternalLink,
  GripHorizontal,
  Maximize2,
  Minus,
  Palette,
  PanelBottom,
  Power,
  RotateCcw,
  Settings,
  Terminal,
  Usb,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import TopBar from './components/TopBar';
import BenchTwin from './components/BenchTwin';
import BenchTwinCanvas from './components/BenchTwinCanvas';
import BootStudio from './components/BootStudio';
import UartWorkspace from './components/UartWorkspace';
import LogicWorkspace from './components/LogicWorkspace';
import Xds110Panel from './components/Xds110Panel';
import FloatingWindow from './components/FloatingWindow';
import ActivityDrawer, { ActivityBody } from './components/ActivityDrawer';
import CommandPalette from './components/CommandPalette';
import SettingsSidebar from './components/SettingsSidebar';
import {
  DEFAULT_THEME,
  THEME_MAP,
  THEME_STORAGE_KEY,
  THEMES,
} from './data/themes';
import {
  SPLIT_SIDE_LABELS,
  SPLIT_SIDE_PHRASES,
  collectLeaves,
  computeLocalDropSide,
  computeOuterDropSide,
  containsLeaf,
  makeLeaf,
  pruneTree,
  removeFromTree,
  splitLeaf,
  splitRoot,
} from './utils/dockTree';
import {
  BOARD_INFO,
  DFU_STAGES,
  HELLO_WORLD_STEPS,
  INITIAL_I2C_TRANSACTIONS,
  INITIAL_PORTS,
  INITIAL_TIMELINE,
  MCP_ENDPOINT_CONFIG,
  MOCK_UART_RESPONSES,
  nowTimestamp,
} from './data/mockBench';

const WINDOW_DEFAULTS = {
  bench: {
    pos: { x: 48, y: 20 },
    size: { width: 860, height: 500 },
  },
  uart: {
    pos: { x: 42, y: 18 },
    size: { width: 760, height: 470 },
  },
  dfu: {
    pos: { x: 76, y: 26 },
    size: { width: 880, height: 520 },
  },
  logic: {
    pos: { x: 56, y: 20 },
    size: { width: 900, height: 520 },
  },
  xds110: {
    pos: { x: 220, y: 64 },
    size: { width: 520, height: 340 },
  },
  activity: {
    pos: { x: 64, y: 120 },
    size: { width: 820, height: 380 },
  },
};

const WIDGET_SHORT_LABELS = {
  bench: 'HW Bench Twin',
  uart: 'UART PTY',
  dfu: 'USB DFU',
  logic: 'Logic / I2C',
  xds110: 'XDS110',
  activity: 'MCP Activity',
};

function computeLocalDropTarget(clientX, clientY, stageRect, paneRects) {
  if (!paneRects || paneRects.length === 0) {
    const outerSide = computeOuterDropSide(clientX, clientY, stageRect, true);
    return outerSide ? { targetId: '__root__', side: outerSide } : null;
  }

  // Hit-test every visible pinned pane (cached on drag start -> O(n), zero layout reads)
  for (let i = 0; i < paneRects.length; i += 1) {
    const entry = paneRects[i];
    const r = entry.rect;
    if (
      clientX >= r.left &&
      clientX <= r.right &&
      clientY >= r.top &&
      clientY <= r.bottom
    ) {
      return {
        targetId: entry.id,
        side: computeLocalDropSide(clientX, clientY, r),
      };
    }
  }

  // Outer stage border quick-pin fallback
  const edgeSide = computeOuterDropSide(clientX, clientY, stageRect, false);
  if (edgeSide) {
    return { targetId: '__root__', side: edgeSide };
  }
  return null;
}

function sameDropTarget(a, b) {
  if (a === b) return true;
  if (!a || !b) return false;
  return a.targetId === b.targetId && a.side === b.side;
}

export default function App() {
  const [ports, setPorts] = useState(INITIAL_PORTS);
  const [events, setEvents] = useState(INITIAL_TIMELINE);
  const [transactions, setTransactions] = useState(INITIAL_I2C_TRANSACTIONS);
  const [activeSignal, setActiveSignal] = useState(null);
  const [activeCores, setActiveCores] = useState([]);
  const [toast, setToast] = useState(null);

  // Command palette state
  const [paletteOpen, setPaletteOpen] = useState(false);

  // Settings sidebar & live theme state (0ms CSS var swap)
  const [themeId, setThemeId] = useState(() => {
    try {
      const saved = window.localStorage.getItem(THEME_STORAGE_KEY);
      if (saved && THEME_MAP[saved]) return saved;
    } catch {
      // ignore storage errors
    }
    return DEFAULT_THEME;
  });
  const [settingsPinned, setSettingsPinned] = useState(() => {
    try {
      return window.localStorage.getItem('ai-hil:settings-pinned') === 'true';
    } catch {
      return false;
    }
  });
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [compactMode, setCompactMode] = useState(() => {
    try {
      return window.localStorage.getItem('ai-hil:compact-mode') === 'true';
    } catch {
      return false;
    }
  });
  const [zoom, setZoom] = useState(() => {
    try {
      const saved = Number(window.localStorage.getItem('ai-hil:ui-zoom'));
      if (Number.isFinite(saved) && saved >= 70 && saved <= 150) {
        return Math.round(saved / 10) * 10;
      }
    } catch {
      // ignore storage errors
    }
    return 100;
  });
  const zoomScale = zoom / 100;
  const zoomScaleRef = useRef(zoomScale);
  zoomScaleRef.current = zoomScale;
  const zoomRef = useRef(zoom);
  zoomRef.current = zoom;
  const [confirmColdReset, setConfirmColdReset] = useState(() => {
    try {
      const saved = window.localStorage.getItem('ai-hil:confirm-cold-reset');
      return saved === null ? true : saved === 'true';
    } catch {
      return true;
    }
  });
  const [layoutResetKey, setLayoutResetKey] = useState(0);

  // Bottom MCP Activity Drawer state
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [drawerMode, setDrawerMode] = useState('timeline');

  // Floating, minimized & recursive split-tree docked interface widgets state
  const [openWindows, setOpenWindows] = useState({});
  const [minimizedFloating, setMinimizedFloating] = useState({});
  const [minimizedPinned, setMinimizedPinned] = useState({});
  const [dockTree, setDockTree] = useState(() => makeLeaf('bench'));
  const [windowZ, setWindowZ] = useState({});
  const [windowPositions, setWindowPositions] = useState({});
  const topZRef = useRef(50);

  // Drag-to-split / unpin state (rects & coords stay strictly in refs for 120fps)
  const stageRef = useRef(null);
  const stageRectRef = useRef(null);
  const paneRectsRef = useRef([]);
  const localDropRef = useRef(null);
  const pinnedDragRef = useRef(null);
  const dragGhostRef = useRef(null);
  const [activeDrag, setActiveDrag] = useState(null); // { id, fromPinned } | null
  const [localDropTarget, setLocalDropTarget] = useState(null); // { targetId, side } | null

  const [dfuState, setDfuState] = useState({
    running: false,
    stageIndex: -1,
    progress: 0,
    elapsedMs: 0,
    completed: false,
  });

  const [helloState, setHelloState] = useState({
    running: false,
    stepIndex: -1,
    elapsedMs: 0,
    completed: false,
  });

  const eventCounterRef = useRef(200);
  const toastTimerRef = useRef(null);

  const showToast = useCallback((message) => {
    setToast(message);
    if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    toastTimerRef.current = setTimeout(() => setToast(null), 2400);
  }, []);

  // Sync theme & compact labels onto <html> for instant 0ms CSS custom property updates
  const faviconSvgRef = useRef(null);
  useEffect(() => {
    document.documentElement.dataset.theme = themeId;
    try {
      window.localStorage.setItem(THEME_STORAGE_KEY, themeId);
    } catch {
      // ignore storage errors
    }

    const accent = THEME_MAP[themeId]?.swatch?.accent || '#F05832';
    const applyFavicon = (svgText) => {
      const recolored = svgText.replace(/fill="#111EC5"/i, `fill="${accent}"`);
      let link = document.querySelector('link[rel="icon"]');
      if (!link) {
        link = document.createElement('link');
        link.rel = 'icon';
        link.type = 'image/svg+xml';
        document.head.appendChild(link);
      }
      link.href = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(recolored)}`;
    };

    if (faviconSvgRef.current) {
      applyFavicon(faviconSvgRef.current);
    } else {
      fetch('/hil-harness-logo.svg')
        .then((r) => r.text())
        .then((svgText) => {
          faviconSvgRef.current = svgText;
          applyFavicon(svgText);
        })
        .catch(() => {});
    }
  }, [themeId]);

  useEffect(() => {
    document.documentElement.dataset.compact = compactMode ? 'true' : 'false';
    try {
      window.localStorage.setItem('ai-hil:compact-mode', String(compactMode));
    } catch {
      // ignore storage errors
    }
  }, [compactMode]);

  useEffect(() => {
    try {
      window.localStorage.setItem('ai-hil:ui-zoom', String(zoom));
    } catch {
      // ignore storage errors
    }
  }, [zoom]);

  const handleZoomIn = useCallback(() => {
    const next = Math.min(150, zoomRef.current + 10);
    setZoom(next);
    showToast(`Zoom ${next}%`);
  }, [showToast]);

  const handleZoomOut = useCallback(() => {
    const next = Math.max(70, zoomRef.current - 10);
    setZoom(next);
    showToast(`Zoom ${next}%`);
  }, [showToast]);

  const handleZoomReset = useCallback(() => {
    setZoom(100);
    showToast('Zoom 100%');
  }, [showToast]);

  const handleToggleCompactMode = useCallback(() => {
    setCompactMode((prev) => {
      const next = !prev;
      showToast(next ? 'Compact Mode enabled' : 'Compact Mode disabled');
      return next;
    });
  }, [showToast]);

  useEffect(() => {
    try {
      window.localStorage.setItem('ai-hil:settings-pinned', String(settingsPinned));
    } catch {
      // ignore storage errors
    }
  }, [settingsPinned]);

  useEffect(() => {
    try {
      window.localStorage.setItem(
        'ai-hil:confirm-cold-reset',
        String(confirmColdReset)
      );
    } catch {
      // ignore storage errors
    }
  }, [confirmColdReset]);

  const handleSelectTheme = useCallback(
    (nextId) => {
      if (!THEME_MAP[nextId]) return;
      setThemeId(nextId);
      showToast(`Theme: ${THEME_MAP[nextId].fullName}`);
    },
    [showToast]
  );

  const handleToggleSettings = useCallback(() => {
    if (settingsPinned) {
      setSettingsPinned(false);
      setSettingsOpen(false);
      return;
    }
    setSettingsOpen((o) => !o);
  }, [settingsPinned]);

  const handleToggleSettingsPin = useCallback(() => {
    setSettingsPinned((prev) => {
      const next = !prev;
      setSettingsOpen(true);
      showToast(next ? 'Settings pinned beside bench' : 'Settings unpinned to drawer');
      return next;
    });
  }, [showToast]);

  const handleCloseSettings = useCallback(() => {
    setSettingsPinned(false);
    setSettingsOpen(false);
  }, []);

  const handleResetLayout = useCallback(() => {
    try {
      window.localStorage.removeItem('ai-hil:bench-outer-layout');
    } catch {
      // ignore storage errors
    }
    setDockTree(makeLeaf('bench'));
    setMinimizedPinned({});
    setLayoutResetKey((k) => k + 1);
    showToast('Bench layout reset to default');
  }, [showToast]);

  const handleCloseFloating = useCallback(() => {
    setOpenWindows({});
    setMinimizedFloating({});
    showToast('Closed all floating windows');
  }, [showToast]);

  const pushEvent = useCallback(
    ({ source = 'gui', tool, summary, durationMs, tone, params, result }) => {
      const id = `evt-${eventCounterRef.current++}`;
      const normalizedTone =
        tone === 'error'
          ? 'error'
          : tone === 'slow' || tone === 'warn' || (durationMs ?? 0) > 1000
            ? 'slow'
            : tone === 'ok' || tone === 'info'
              ? 'ok'
              : (durationMs ?? 0) > 1000
                ? 'slow'
                : 'ok';
      const entry = {
        id,
        ts: nowTimestamp(),
        source,
        tool,
        summary,
        durationMs,
        tone: normalizedTone,
        status: normalizedTone,
        params,
        result,
      };
      setEvents((prev) => [entry, ...prev]);
    },
    []
  );

  const appendPortLog = useCallback((portId, text, type = 'rx') => {
    const ts = nowTimestamp();
    setPorts((prev) =>
      prev.map((p) =>
        p.id === portId ? { ...p, logs: [...p.logs, { ts, text, type }] } : p
      )
    );
  }, []);

  const pulseSignal = useCallback((signal, ms = 1200) => {
    setActiveSignal(signal);
    setTimeout(() => {
      setActiveSignal((curr) => (curr === signal ? null : curr));
    }, ms);
  }, []);

  const dockTreeRef = useRef(dockTree);
  dockTreeRef.current = dockTree;

  const visiblePinnedIds = useMemo(
    () => collectLeaves(dockTree).filter((id) => !minimizedPinned[id]),
    [dockTree, minimizedPinned]
  );

  const visibleTree = useMemo(
    () => pruneTree(dockTree, visiblePinnedIds),
    [dockTree, visiblePinnedIds]
  );

  const cacheDropTargets = useCallback((excludeId) => {
    const stageEl = stageRef.current;
    stageRectRef.current = stageEl?.getBoundingClientRect() ?? null;
    if (!stageEl) {
      paneRectsRef.current = [];
      return;
    }
    const nodes = stageEl.querySelectorAll('[data-pane-id]');
    const cached = [];
    nodes.forEach((el) => {
      const id = el.getAttribute('data-pane-id');
      if (id && id !== excludeId) {
        cached.push({ id, rect: el.getBoundingClientRect() });
      }
    });
    paneRectsRef.current = cached;
  }, []);

  // Floating window helpers
  const focusWindow = useCallback((winId) => {
    topZRef.current += 1;
    setWindowZ((prev) => ({ ...prev, [winId]: topZRef.current }));
  }, []);

  const openWindow = useCallback(
    (winId, customPos = null) => {
      setDockTree((prev) => removeFromTree(prev, winId));
      setMinimizedPinned((prev) => {
        if (!prev[winId]) return prev;
        const next = { ...prev };
        delete next[winId];
        return next;
      });
      setMinimizedFloating((prev) => {
        if (!prev[winId]) return prev;
        const next = { ...prev };
        delete next[winId];
        return next;
      });
      if (customPos) {
        setWindowPositions((prev) => ({ ...prev, [winId]: customPos }));
      }
      setOpenWindows((prev) => ({ ...prev, [winId]: true }));
      if (winId === 'activity') {
        setDrawerOpen(false);
      }
      focusWindow(winId);
    },
    [focusWindow]
  );

  const closeWindow = useCallback((winId) => {
    setOpenWindows((prev) => ({ ...prev, [winId]: false }));
    setMinimizedFloating((prev) => {
      if (!prev[winId]) return prev;
      const next = { ...prev };
      delete next[winId];
      return next;
    });
  }, []);

  const minimizeFloating = useCallback(
    (winId) => {
      const label = WIDGET_SHORT_LABELS[winId] ?? winId.toUpperCase();
      setMinimizedFloating((prev) => ({ ...prev, [winId]: true }));
      showToast(`Minimized ${label}`);
    },
    [showToast]
  );

  const minimizePinned = useCallback(
    (winId) => {
      const label = WIDGET_SHORT_LABELS[winId] ?? winId.toUpperCase();
      setMinimizedPinned((prev) => ({ ...prev, [winId]: true }));
      showToast(`Minimized ${label}`);
    },
    [showToast]
  );

  const restoreWidget = useCallback(
    (winId) => {
      const label = WIDGET_SHORT_LABELS[winId] ?? winId.toUpperCase();
      if (minimizedFloating[winId]) {
        setMinimizedFloating((prev) => {
          const next = { ...prev };
          delete next[winId];
          return next;
        });
        focusWindow(winId);
        showToast(`Restored ${label}`);
        return;
      }
      if (minimizedPinned[winId]) {
        setMinimizedPinned((prev) => {
          const next = { ...prev };
          delete next[winId];
          return next;
        });
        showToast(`Restored ${label}`);
        return;
      }
      // If closed completely, re-pin into the split tree (or center if empty)
      setDockTree((prev) => {
        if (containsLeaf(prev, winId)) return prev;
        if (!prev) return makeLeaf(winId);
        const target = containsLeaf(prev, 'bench')
          ? 'bench'
          : collectLeaves(prev)[0];
        return splitLeaf(prev, target, winId, 'bottom');
      });
      setOpenWindows((prev) => ({ ...prev, [winId]: false }));
      showToast(`Restored ${label}`);
    },
    [focusWindow, minimizedFloating, minimizedPinned, showToast]
  );

  const pinSplit = useCallback(
    (winId, targetId, side = 'bottom', silent = false) => {
      const label = WIDGET_SHORT_LABELS[winId] ?? winId.toUpperCase();
      const targetLabel =
        targetId && targetId !== '__root__'
          ? WIDGET_SHORT_LABELS[targetId] ?? targetId.toUpperCase()
          : 'stage';

      setOpenWindows((prev) => ({ ...prev, [winId]: false }));
      if (winId === 'activity') {
        setDrawerOpen(false);
      }
      setMinimizedFloating((prev) => {
        if (!prev[winId]) return prev;
        const next = { ...prev };
        delete next[winId];
        return next;
      });
      setMinimizedPinned((prev) => {
        if (!prev[winId]) return prev;
        const next = { ...prev };
        delete next[winId];
        return next;
      });

      setDockTree((prev) => {
        if (!prev) return makeLeaf(winId);
        if (!targetId || targetId === '__root__') {
          return splitRoot(prev, winId, side);
        }
        return splitLeaf(prev, targetId, winId, side);
      });

      if (!silent) {
        const phrase = SPLIT_SIDE_PHRASES[side] ?? 'next to';
        if (!targetId || targetId === '__root__') {
          showToast(`Pinned ${label} to outer ${side}`);
        } else {
          showToast(`Split ${label} ${phrase} ${targetLabel}`);
        }
      }
    },
    [showToast]
  );

  const dockWidgetOneClick = useCallback(
    (winId) => {
      const current = dockTreeRef.current;
      const visible = collectLeaves(current).filter((id) => !minimizedPinned[id]);
      const target =
        visible.includes('bench') && winId !== 'bench'
          ? 'bench'
          : visible.find((id) => id !== winId) ?? '__root__';
      const defaultSide = winId === 'bench' ? 'left' : 'bottom';
      pinSplit(winId, target, defaultSide);
    },
    [minimizedPinned, pinSplit]
  );

  const undockWidget = useCallback(
    (winId, pointer = null) => {
      const label = WIDGET_SHORT_LABELS[winId] ?? winId.toUpperCase();
      let targetPos = null;
      if (pointer && stageRectRef.current) {
        const scale = zoomScaleRef.current || 1;
        const def = WINDOW_DEFAULTS[winId]?.size ?? { width: 640, height: 420 };
        const rect = stageRectRef.current;
        const viewW = window.innerWidth / scale;
        const viewH = window.innerHeight / scale;
        const w = Math.min(def.width, viewW - 24);
        const relX = (pointer.clientX - rect.left) / scale - w / 2;
        const relY = (pointer.clientY - rect.top) / scale - 24;
        targetPos = {
          x: Math.max(8, Math.min(viewW - 220, Math.round(relX))),
          y: Math.max(4, Math.min(viewH - 160, Math.round(relY))),
        };
      }
      setDockTree((prev) => removeFromTree(prev, winId));
      setMinimizedPinned((prev) => {
        if (!prev[winId]) return prev;
        const next = { ...prev };
        delete next[winId];
        return next;
      });
      setMinimizedFloating((prev) => {
        if (!prev[winId]) return prev;
        const next = { ...prev };
        delete next[winId];
        return next;
      });
      if (targetPos) {
        setWindowPositions((prev) => ({ ...prev, [winId]: targetPos }));
      }
      setOpenWindows((prev) => ({ ...prev, [winId]: true }));
      if (winId === 'activity') {
        setDrawerOpen(false);
      }
      focusWindow(winId);
      showToast(`Floating ${label}`);
    },
    [focusWindow, showToast]
  );

  const closePinnedWidget = useCallback((winId) => {
    setDockTree((prev) => removeFromTree(prev, winId));
    setMinimizedPinned((prev) => {
      if (!prev[winId]) return prev;
      const next = { ...prev };
      delete next[winId];
      return next;
    });
  }, []);

  const toggleDockWidget = useCallback(
    (winId) => {
      if (containsLeaf(dockTreeRef.current, winId)) {
        closePinnedWidget(winId);
        return;
      }
      dockWidgetOneClick(winId);
    },
    [closePinnedWidget, dockWidgetOneClick]
  );

  const handleDockActivityToBar = useCallback(() => {
    setDockTree((prev) => removeFromTree(prev, 'activity'));
    setOpenWindows((prev) => ({ ...prev, activity: false }));
    setMinimizedPinned((prev) => {
      if (!prev.activity) return prev;
      const next = { ...prev };
      delete next.activity;
      return next;
    });
    setMinimizedFloating((prev) => {
      if (!prev.activity) return prev;
      const next = { ...prev };
      delete next.activity;
      return next;
    });
    setDrawerOpen(false);
    showToast('Docked MCP Activity to bottom bar');
  }, [showToast]);

  const handlePinActivityToGrid = useCallback(() => {
    setDrawerOpen(false);
    dockWidgetOneClick('activity');
  }, [dockWidgetOneClick]);

  // Floating window drag -> localized pane split detection (120fps, zero per-frame layout reads)
  const handleFloatingDragStart = useCallback(
    (winId) => {
      cacheDropTargets(winId);
      localDropRef.current = null;
      setActiveDrag({ id: winId, fromPinned: false });
      setLocalDropTarget(null);
    },
    [cacheDropTargets]
  );

  const handleFloatingDragMove = useCallback((_winId, e) => {
    const next = computeLocalDropTarget(
      e.clientX,
      e.clientY,
      stageRectRef.current,
      paneRectsRef.current
    );
    if (!sameDropTarget(next, localDropRef.current)) {
      localDropRef.current = next;
      setLocalDropTarget(next);
    }
  }, []);

  const handleFloatingDragEnd = useCallback(
    (winId, e, finalPos) => {
      const target = computeLocalDropTarget(
        e.clientX,
        e.clientY,
        stageRectRef.current,
        paneRectsRef.current
      );
      localDropRef.current = null;
      stageRectRef.current = null;
      paneRectsRef.current = [];
      setActiveDrag(null);
      setLocalDropTarget(null);

      if (target) {
        pinSplit(winId, target.targetId, target.side);
        return true;
      }
      if (finalPos) {
        setWindowPositions((prev) => ({ ...prev, [winId]: finalPos }));
      }
      return false;
    },
    [pinSplit]
  );

  // Pinned pane header drag-out to split onto another pane or float in open space (~20px threshold)
  const handlePinnedPointerDown = useCallback(
    (winId) => (e) => {
      if (e.target.closest('button')) return;
      cacheDropTargets(winId);
      localDropRef.current = null;
      pinnedDragRef.current = {
        id: winId,
        startX: e.clientX,
        startY: e.clientY,
        thresholdPassed: false,
      };
    },
    [cacheDropTargets]
  );

  useEffect(() => {
    const onMove = (e) => {
      const drag = pinnedDragRef.current;
      if (!drag) return;

      if (!drag.thresholdPassed) {
        const dist = Math.hypot(
          e.clientX - drag.startX,
          e.clientY - drag.startY
        );
        if (dist < 20) return;
        drag.thresholdPassed = true;
        setActiveDrag({ id: drag.id, fromPinned: true });
      }

      if (dragGhostRef.current) {
        const scale = zoomScaleRef.current || 1;
        dragGhostRef.current.style.opacity = '1';
        dragGhostRef.current.style.transform = `translate3d(${(e.clientX + 12) / scale}px, ${(e.clientY - 14) / scale}px, 0)`;
      }

      const next = computeLocalDropTarget(
        e.clientX,
        e.clientY,
        stageRectRef.current,
        paneRectsRef.current
      );
      if (!sameDropTarget(next, localDropRef.current)) {
        localDropRef.current = next;
        setLocalDropTarget(next);
      }
    };

    const onUp = (e) => {
      const drag = pinnedDragRef.current;
      if (!drag) return;
      pinnedDragRef.current = null;

      if (dragGhostRef.current) {
        dragGhostRef.current.style.opacity = '0';
      }

      if (drag.thresholdPassed) {
        const target = computeLocalDropTarget(
          e.clientX,
          e.clientY,
          stageRectRef.current,
          paneRectsRef.current
        );
        if (target && target.targetId !== drag.id) {
          pinSplit(drag.id, target.targetId, target.side);
        } else if (!target) {
          undockWidget(drag.id, { clientX: e.clientX, clientY: e.clientY });
        }
        localDropRef.current = null;
        setActiveDrag(null);
        setLocalDropTarget(null);
      }

      stageRectRef.current = null;
      paneRectsRef.current = [];
    };

    window.addEventListener('pointermove', onMove, { passive: true });
    window.addEventListener('pointerup', onUp);
    return () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
    };
  }, [pinSplit, undockWidget]);

  // Global keyboard shortcuts: Ctrl+K / Cmd+K / Ctrl+Shift+P / Ctrl+± / Ctrl+0
  useEffect(() => {
    const onKeyDown = (e) => {
      const mod = e.ctrlKey || e.metaKey;
      if (!mod) return;
      if (e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setPaletteOpen((open) => !open);
      } else if (e.shiftKey && e.key.toLowerCase() === 'p') {
        e.preventDefault();
        setPaletteOpen(true);
      } else if (e.key === '+' || e.key === '=' || e.code === 'NumpadAdd') {
        e.preventDefault();
        handleZoomIn();
      } else if (e.key === '-' || e.key === '_' || e.code === 'NumpadSubtract') {
        e.preventDefault();
        handleZoomOut();
      } else if (e.key === '0' || e.code === 'Numpad0') {
        e.preventDefault();
        handleZoomReset();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [handleZoomIn, handleZoomOut, handleZoomReset]);

  // Copy MCP endpoint config
  const handleCopyMcp = useCallback(() => {
    const json = JSON.stringify(MCP_ENDPOINT_CONFIG, null, 2);
    navigator.clipboard?.writeText(json).catch(() => {});
    pushEvent({
      source: 'gui',
      tool: 'mcp_copy_config',
      summary: 'Copied MCP endpoint config JSON to clipboard',
      durationMs: 4,
      tone: 'info',
      params: { board: BOARD_INFO.id },
      result: { copied: true, url: 'http://127.0.0.1:8765/mcp' },
    });
    showToast('Copied MCP endpoint config JSON');
  }, [pushEvent, showToast]);

  // Warm / Cold resets
  const triggerReset = useCallback(
    (kind) => {
      const isWarm = kind === 'warm';
      pulseSignal(kind, 1300);
      setActiveCores(['RBL']);

      appendPortLog(
        'COM9',
        isWarm
          ? '[Firmata COM6] Warm reset pulse D2 → J9.25 (RESETz · 150ms)'
          : '[Firmata COM6] Cold PORz pulse D3 → J9.28 (MCU_PORz · 300ms)',
        'warn'
      );

      setTimeout(
        () => {
          appendPortLog(
            'COM9',
            '01000000011a0000616d3632780000000000000047502020',
            'rx'
          );
          appendPortLog('COM9', 'C', 'info');
          setActiveCores([]);
        },
        isWarm ? 650 : 950
      );

      pushEvent({
        source: 'gui',
        tool: 'firmata_pulse_reset',
        summary: isWarm
          ? 'Warm reset pulse on D2 → J9.25 (150 ms)'
          : 'Cold PORz reset pulse on D3 → J9.28 (300 ms)',
        durationMs: isWarm ? 164 : 318,
        tone: 'ok',
        params: {
          port: BOARD_INFO.firmataPort,
          pin: isWarm ? 'D2' : 'D3',
          target: isWarm ? 'J9.25 (RESETz)' : 'J9.28 (MCU_PORz)',
          pulse_ms: isWarm ? 150 : 300,
        },
        result: { level_before: 'HIGH', level_after: 'HIGH', ack: true },
      });

      showToast(isWarm ? 'Warm reset pulsed (D2)' : 'Cold PORz reset pulsed (D3)');
    },
    [appendPortLog, pulseSignal, pushEvent, showToast]
  );

  const handleInspectBlock = useCallback(
    (block) => {
      pulseSignal(block, 1100);
      if (block === 'xds110') {
        openWindow('xds110');
        pushEvent({
          source: 'gui',
          tool: 'xds110_probe_status',
          summary: `Checked XDS110 (${BOARD_INFO.xdsSerial}) JTAG link health`,
          durationMs: 28,
          tone: 'info',
          params: { serial: BOARD_INFO.xdsSerial },
          result: { connected: true, voltage_mv: 3302, target: 'AM62x GP' },
        });
      } else {
        openWindow('uart');
        pushEvent({
          source: 'gui',
          tool: 'uart_enumerate',
          summary: 'FT4232H quad interface healthy (COM9–COM12)',
          durationMs: 19,
          tone: 'info',
          params: { chip: 'FT4232H' },
          result: { ports: ['COM9', 'COM10', 'COM11', 'COM12'] },
        });
      }
    },
    [openWindow, pulseSignal, pushEvent]
  );

  // DFU Simulation
  const handleRunDfu = useCallback(
    ({ dirPath, resetMode }) => {
      if (dfuState.running) return;
      setDfuState({
        running: true,
        stageIndex: 0,
        progress: 8,
        elapsedMs: 0,
        completed: false,
      });
      setHelloState((s) => ({ ...s, completed: false }));
      appendPortLog(
        'COM9',
        `[DFU] Starting RAM boot from ${dirPath} (reset=${resetMode})`,
        'info'
      );
      pushEvent({
        source: 'gui',
        tool: 'dfu_send_directory',
        summary: `Started 4-stage USB DFU transfer (reset: ${resetMode})`,
        durationMs: 4500,
        tone: 'warn',
        params: { board: BOARD_INFO.id, dir: dirPath, reset_mode: resetMode },
        result: { status: 'started', stages: DFU_STAGES.map((s) => s.file) },
      });

      const startTime = Date.now();
      const timer = setInterval(() => {
        setDfuState((prev) =>
          prev.running ? { ...prev, elapsedMs: Date.now() - startTime } : prev
        );
      }, 100);

      let offset = 0;
      const coreMap = [['RBL'], ['R5F', 'RBL'], ['A53', 'R5F'], ['A53']];
      DFU_STAGES.forEach((stage, idx) => {
        setTimeout(() => {
          setActiveCores(coreMap[idx] ?? ['A53']);
          setDfuState((prev) => ({
            ...prev,
            stageIndex: idx,
            progress: Math.round(((idx + 0.35) / DFU_STAGES.length) * 100),
          }));
        }, offset);

        offset += stage.durationMs;

        setTimeout(() => {
          appendPortLog(
            'COM9',
            stage.logLine,
            idx === DFU_STAGES.length - 1 ? 'prompt' : 'rx'
          );
          if (idx === DFU_STAGES.length - 1) {
            clearInterval(timer);
            setActiveCores(['A53']);
            setDfuState({
              running: false,
              stageIndex: DFU_STAGES.length,
              progress: 100,
              elapsedMs: Date.now() - startTime,
              completed: true,
            });
            pushEvent({
              source: 'mcp-http',
              tool: 'dfu_boot_complete',
              summary: 'U-Boot RAM firmware booted — => prompt ready',
              durationMs: Date.now() - startTime,
              tone: 'ok',
              params: { board: BOARD_INFO.id },
              result: { prompt: '=> ', status: 'ok' },
            });
            showToast('U-Boot RAM firmware booted — => prompt ready');
          } else {
            setDfuState((prev) => ({
              ...prev,
              progress: Math.round(((idx + 1) / DFU_STAGES.length) * 100),
            }));
          }
        }, offset);
      });
    },
    [appendPortLog, dfuState.running, pushEvent, showToast]
  );

  const handleQuickDfu = useCallback(() => {
    handleRunDfu({ dirPath: 'C:\\builds\\am62x\\u-boot-dfu', resetMode: 'Auto' });
  }, [handleRunDfu]);

  // Hello World Simulation
  const handleRunHello = useCallback(() => {
    if (helloState.running) return;
    setHelloState({
      running: true,
      stepIndex: 0,
      elapsedMs: 0,
      completed: false,
    });
    setDfuState((s) => ({ ...s, completed: false }));
    pulseSignal('warm', 900);
    pushEvent({
      source: 'gui',
      tool: 'uart_boot_hello_world',
      summary: 'Started 5-step UART Hello World verification pipeline',
      durationMs: 4400,
      tone: 'warn',
      params: { board: BOARD_INFO.id, port: 'COM9', reset_pin: 'D2' },
      result: { status: 'running' },
    });

    const startTime = Date.now();
    const timer = setInterval(() => {
      setHelloState((prev) =>
        prev.running ? { ...prev, elapsedMs: Date.now() - startTime } : prev
      );
    }, 100);

    let offset = 0;
    const coreMap = [['RBL'], ['RBL'], ['R5F'], ['R5F', 'M4F'], ['R5F', 'M4F']];
    HELLO_WORLD_STEPS.forEach((step, idx) => {
      setTimeout(() => {
        setActiveCores(coreMap[idx] ?? []);
        setHelloState((prev) => ({ ...prev, stepIndex: idx }));
      }, offset);

      offset += step.durationMs;

      setTimeout(() => {
        appendPortLog(
          'COM9',
          step.logLine,
          idx === HELLO_WORLD_STEPS.length - 1 ? 'pass' : 'rx'
        );
        if (idx === HELLO_WORLD_STEPS.length - 1) {
          clearInterval(timer);
          setHelloState({
            running: false,
            stepIndex: HELLO_WORLD_STEPS.length,
            elapsedMs: Date.now() - startTime,
            completed: true,
          });
          pushEvent({
            source: 'mcp-http',
            tool: 'uart_expect',
            summary: 'Verified "Hello World!" banner on COM9 (PASS)',
            durationMs: Date.now() - startTime,
            tone: 'ok',
            params: { port: 'COM9', pattern: 'Hello World!' },
            result: { matched: true, status: 'PASS' },
          });
          showToast('Hello World verified on COM9 (PASS)');
        }
      }, offset);
    });
  }, [appendPortLog, helloState.running, pulseSignal, pushEvent, showToast]);

  // UART controls
  const handleToggleAttach = useCallback(
    (portId) => {
      setPorts((prev) =>
        prev.map((p) => {
          if (p.id !== portId) return p;
          const next = !p.attached;
          pushEvent({
            source: 'gui',
            tool: next ? 'uart_attach' : 'uart_yield',
            summary: `${next ? 'Attached writer to' : 'Yielded'} ${portId} (${p.role})`,
            durationMs: 14,
            tone: 'info',
            params: { port: portId },
            result: { attached: next, mode: next ? 'ATTACHED' : 'OBSERVER' },
          });
          showToast(next ? `Attached to ${portId}` : `Yielded ${portId} to observer`);
          return { ...p, attached: next };
        })
      );
    },
    [pushEvent, showToast]
  );

  const handleYieldAll = useCallback(() => {
    setPorts((prev) => prev.map((p) => ({ ...p, attached: false })));
    pushEvent({
      source: 'gui',
      tool: 'uart_yield_all',
      summary: 'Released all UART writer locks back to observer mode',
      durationMs: 11,
      tone: 'info',
      params: { ports: ['COM9', 'COM10', 'COM11', 'COM12'] },
      result: { attached_count: 0 },
    });
    showToast('All UART ports yielded');
  }, [pushEvent, showToast]);

  const handleSendCommand = useCallback(
    (portId, cmd) => {
      if (!cmd) {
        appendPortLog(portId, '=> ', 'prompt');
        return;
      }
      appendPortLog(portId, cmd, 'tx');
      const key = cmd.toLowerCase();
      const lines = MOCK_UART_RESPONSES[key] ?? [
        `Unknown command '${cmd}' - try 'help'`,
      ];
      setTimeout(() => {
        lines.forEach((line) => appendPortLog(portId, line, 'rx'));
      }, 90);
      pushEvent({
        source: 'gui',
        tool: 'uart_write',
        summary: `Sent "${cmd}" to ${portId}`,
        durationMs: 22,
        tone: 'info',
        params: { port: portId, command: cmd },
        result: { bytes_written: cmd.length + 2 },
      });
    },
    [appendPortLog, pushEvent]
  );

  const handleInterruptPort = useCallback(
    (portId, raw = '') => {
      appendPortLog(portId, `${raw}^C`, 'warn');
      pushEvent({
        source: 'gui',
        tool: 'uart_sigint',
        summary: `Sent Ctrl+C (SIGINT) to ${portId}`,
        durationMs: 8,
        tone: 'info',
        params: { port: portId },
        result: { interrupted: true },
      });
    },
    [appendPortLog, pushEvent]
  );

  const handleClearPort = useCallback((portId) => {
    setPorts((prev) =>
      prev.map((p) => (p.id === portId ? { ...p, logs: [] } : p))
    );
  }, []);

  const handleCycleEol = useCallback((portId) => {
    const order = ['CRLF', 'LF', 'CR'];
    setPorts((prev) =>
      prev.map((p) => {
        if (p.id !== portId) return p;
        const next = order[(order.indexOf(p.eol) + 1) % order.length];
        return { ...p, eol: next };
      })
    );
  }, []);

  const handleKillBusy = useCallback(
    (portId) => {
      pushEvent({
        source: 'gui',
        tool: 'uart_kill_busy',
        summary: `Checked and cleared busy holder on ${portId}`,
        durationMs: 48,
        tone: 'warn',
        params: { port: portId },
        result: { cleared: true, holder_pid: null },
      });
      showToast(`Cleared busy holder check on ${portId}`);
    },
    [pushEvent, showToast]
  );

  // Logic Analyzer actions
  const handleLogicCapture = useCallback(
    (cfg) => {
      pushEvent({
        source: 'gui',
        tool: 'logic_capture',
        summary: `Captured ${cfg.duration} @ ${cfg.rate} (${cfg.mode}, trig ${cfg.trigger})`,
        durationMs: 540,
        tone: 'info',
        params: { host: BOARD_INFO.logicHost, ...cfg },
        result: { samples: 50000, channels: ['CH0:SCL', 'CH1:SDA'] },
      });
      showToast(`Logic capture refreshed (${cfg.rate})`);
    },
    [pushEvent, showToast]
  );

  const handleReadI2c = useCallback(() => {
    const temp = (28.5 + Math.random() * 1.6).toFixed(2);
    setTransactions((prev) =>
      prev.map((tx) =>
        tx.id === 6 ? { ...tx, note: `TMP102 Temp Sensor · ${temp} °C` } : tx
      )
    );
    pushEvent({
      source: 'mcp-http',
      tool: 'logic_read_i2c',
      summary: `Decoded ${transactions.length} I2C frames (TMP102 ${temp} °C)`,
      durationMs: 182,
      tone: 'ok',
      params: { host: BOARD_INFO.logicHost, scl: 'CH0', sda: 'CH1' },
      result: { frames: transactions.length, ack: 6, nack: 1, temp_c: Number(temp) },
    });
    showToast(`I2C decoded · ${transactions.length} transactions`);
  }, [pushEvent, showToast, transactions.length]);

  // XDS110 actions
  const handleXdsAction = useCallback(
    (coreId, action) => {
      pushEvent({
        source: 'gui',
        tool: `xds110_${action}`,
        summary: `${action.toUpperCase()} core ${coreId} via XDS110 (${BOARD_INFO.xdsSerial})`,
        durationMs: action === 'reset' ? 142 : 34,
        tone: action === 'reset' ? 'warn' : 'info',
        params: { serial: BOARD_INFO.xdsSerial, core: coreId, action },
        result: { ok: true, state: action === 'halt' ? 'Halted' : 'Running' },
      });
      showToast(`XDS110: ${coreId} ${action}`);
    },
    [pushEvent, showToast]
  );

  // Command Palette commands
  const commands = useMemo(
    () => [
      {
        id: 'open-bench',
        label: 'Open / Restore HW Bench Twin',
        category: 'Interface',
        meta: 'SK-AM62',
        icon: Cpu,
        run: () => restoreWidget('bench'),
      },
      {
        id: 'open-uart',
        label: 'Open UART Terminal (COM9–COM12)',
        category: 'Interface',
        meta: 'PTY',
        icon: Terminal,
        run: () => openWindow('uart'),
      },
      {
        id: 'open-dfu',
        label: 'Open USB DFU Boot',
        category: 'Interface',
        meta: 'RAM boot',
        icon: Usb,
        run: () => openWindow('dfu'),
      },
      {
        id: 'open-logic',
        label: 'Open Logic / I2C Analyzer',
        category: 'Interface',
        meta: 'Saleae',
        icon: Activity,
        run: () => openWindow('logic'),
      },
      {
        id: 'open-xds',
        label: 'Open XDS110 Probe',
        category: 'Interface',
        meta: BOARD_INFO.xdsSerial,
        icon: Cpu,
        run: () => openWindow('xds110'),
      },
      {
        id: 'pin-activity',
        label: 'Pin MCP Activity to Split Grid',
        category: 'MCP Activity',
        meta: containsLeaf(dockTree, 'activity') ? 'Pinned' : 'Pin',
        icon: Activity,
        run: handlePinActivityToGrid,
      },
      {
        id: 'float-activity',
        label: 'Float MCP Activity Window',
        category: 'MCP Activity',
        meta: openWindows.activity ? 'Floating' : 'Float',
        icon: Activity,
        run: () => openWindow('activity'),
      },
      ...(containsLeaf(dockTree, 'activity') || openWindows.activity
        ? [
            {
              id: 'dock-activity-bar',
              label: 'Dock MCP Activity to Bottom Bar',
              category: 'MCP Activity',
              meta: 'Dock',
              icon: PanelBottom,
              run: handleDockActivityToBar,
            },
          ]
        : []),
      {
        id: 'reset-warm',
        label: 'Trigger Warm Reset (D2)',
        category: 'Hardware Action',
        meta: 'RESETz',
        icon: RotateCcw,
        run: () => triggerReset('warm'),
      },
      {
        id: 'reset-cold',
        label: 'Trigger Cold Reset (D3)',
        category: 'Hardware Action',
        meta: 'PORz',
        icon: Power,
        run: () => triggerReset('cold'),
      },
      {
        id: 'toggle-console',
        label: 'Toggle Activity Console',
        category: 'MCP Activity',
        meta: 'Console',
        icon: Terminal,
        run: () => {
          setDrawerMode('console');
          setDrawerOpen((prev) => (drawerMode === 'console' ? !prev : true));
        },
      },
      {
        id: 'toggle-timeline',
        label: 'Toggle Activity Timeline',
        category: 'MCP Activity',
        meta: 'Timeline',
        icon: Activity,
        run: () => {
          setDrawerMode('timeline');
          setDrawerOpen((prev) => (drawerMode === 'timeline' ? !prev : true));
        },
      },
      {
        id: 'copy-mcp',
        label: 'Copy MCP Endpoint JSON',
        category: 'Config',
        meta: 'Clipboard',
        icon: Copy,
        run: handleCopyMcp,
      },
      {
        id: 'open-settings',
        label: 'Open Settings',
        category: 'Preferences',
        meta: settingsPinned ? 'Pinned' : 'Sidebar',
        icon: Settings,
        run: () => setSettingsOpen(true),
      },
      {
        id: 'toggle-compact-mode',
        label: 'Toggle Compact Mode',
        category: 'View',
        meta: compactMode ? 'On' : 'Off',
        icon: Maximize2,
        run: handleToggleCompactMode,
      },
      {
        id: 'zoom-in',
        label: 'Zoom In',
        category: 'View',
        meta: 'Ctrl++',
        icon: ZoomIn,
        run: handleZoomIn,
      },
      {
        id: 'zoom-out',
        label: 'Zoom Out',
        category: 'View',
        meta: 'Ctrl+-',
        icon: ZoomOut,
        run: handleZoomOut,
      },
      {
        id: 'zoom-reset',
        label: 'Reset Zoom',
        category: 'View',
        meta: `${zoom}% → 100%`,
        icon: RotateCcw,
        run: handleZoomReset,
      },
      ...THEMES.map((t) => ({
        id: `theme-${t.id}`,
        label: `Theme: ${t.fullName}`,
        category: 'Appearance',
        meta: t.id === themeId ? 'Active' : t.name,
        icon: Palette,
        run: () => handleSelectTheme(t.id),
      })),
    ],
    [
      compactMode,
      dockTree,
      drawerMode,
      handleCopyMcp,
      handleDockActivityToBar,
      handlePinActivityToGrid,
      handleSelectTheme,
      handleToggleCompactMode,
      handleZoomIn,
      handleZoomOut,
      handleZoomReset,
      openWindow,
      openWindows.activity,
      restoreWidget,
      settingsPinned,
      themeId,
      triggerReset,
      zoom,
    ]
  );

  const attachedCount = ports.filter((p) => p.attached).length;
  const floatingCount = Object.values(openWindows).filter(Boolean).length;
  const activityIsWindow =
    containsLeaf(dockTree, 'activity') || Boolean(openWindows.activity);

  const widgetMeta = {
    bench: {
      title: 'HW Bench Twin',
      icon: Cpu,
      statusLabel: dfuState.running
        ? `Booting ${dfuState.progress}%`
        : helloState.running
          ? 'Verifying'
          : activeSignal === 'warm' || activeSignal === 'cold'
            ? 'Resetting'
            : 'SK-AM62',
      statusTone:
        dfuState.running ||
        helloState.running ||
        activeSignal === 'warm' ||
        activeSignal === 'cold'
          ? 'orange'
          : 'green',
      render: (embedded = true) => (
        <BenchTwinCanvas
          embedded={embedded}
          activeSignal={activeSignal}
          activeCores={activeCores}
          dfuState={dfuState}
          helloState={helloState}
          confirmColdReset={confirmColdReset}
          onTriggerPin={triggerReset}
          onInspectBlock={handleInspectBlock}
        />
      ),
    },
    uart: {
      title: 'UART PTY Terminal · FT4232H',
      icon: Terminal,
      statusLabel: attachedCount > 0 ? `${attachedCount} Attached` : 'Observer',
      statusTone: attachedCount > 0 ? 'orange' : 'green',
      render: () => (
        <UartWorkspace
          compact
          ports={ports}
          onToggleAttach={handleToggleAttach}
          onSendCommand={handleSendCommand}
          onInterrupt={handleInterruptPort}
          onClear={handleClearPort}
          onCycleEol={handleCycleEol}
          onKillBusy={handleKillBusy}
        />
      ),
    },
    dfu: {
      title: 'USB DFU Boot Studio',
      icon: Usb,
      statusLabel: dfuState.running ? `Booting ${dfuState.progress}%` : 'Ready',
      statusTone: dfuState.running ? 'orange' : 'green',
      render: () => (
        <BootStudio
          dfuState={dfuState}
          onRunDfu={handleRunDfu}
          helloState={helloState}
          onRunHello={handleRunHello}
        />
      ),
    },
    logic: {
      title: 'Saleae Logic / I2C Analyzer',
      icon: Activity,
      statusLabel: 'CH0/CH1',
      statusTone: 'blue',
      render: () => (
        <LogicWorkspace
          transactions={transactions}
          onCapture={handleLogicCapture}
          onReadI2c={handleReadI2c}
        />
      ),
    },
    xds110: {
      title: 'XDS110 JTAG Probe',
      icon: Cpu,
      statusLabel: BOARD_INFO.xdsSerial,
      statusTone: 'green',
      render: () => <Xds110Panel onAction={handleXdsAction} />,
    },
    activity: {
      title: 'MCP Activity',
      icon: Activity,
      statusLabel: 'Live',
      statusTone: 'green',
      render: () => (
        <ActivityBody
          events={events}
          mode={drawerMode}
          onSetMode={setDrawerMode}
          showHeader
          onDockToBar={handleDockActivityToBar}
        />
      ),
    },
  };

  const renderPinnedPane = (wid) => {
    const meta = widgetMeta[wid];
    if (!meta) return null;
    const Icon = meta.icon;
    const pillClass =
      meta.statusTone === 'orange'
        ? 'bg-[#FCECE7] text-[#C83D1A]'
        : meta.statusTone === 'blue'
          ? 'bg-[#E5EFFC] text-[#2F5FA3]'
          : 'bg-[#E6F3E4] text-[#346238]';
    const isBeingDragged = Boolean(activeDrag?.fromPinned && activeDrag?.id === wid);
    const isBench = wid === 'bench';
    const isActivity = wid === 'activity';

    return (
      <div
        className={`flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-[22px] animate-fade-in transition-opacity ${
          isBench ? 'stage-card' : 'glass-card'
        } ${isBeingDragged ? 'opacity-50 ring-2 ring-[#F05832]/40' : ''}`}
      >
        <div
          onPointerDown={handlePinnedPointerDown(wid)}
          title="Drag onto another pane to split, or into open space to float"
          className="pinned-pane-header flex h-10 shrink-0 cursor-grab select-none items-center justify-between gap-2 border-b border-[#1C1F1B]/[0.06] bg-white/65 px-3.5 active:cursor-grabbing"
        >
          <div className="flex min-w-0 items-center gap-2">
            <GripHorizontal className="h-3.5 w-3.5 shrink-0 text-[#9A9E96]" />
            <span className="pinned-pane-icon flex h-5 w-5 shrink-0 items-center justify-center rounded-md bg-[#1C1F1B] text-white">
              <Icon className="h-3 w-3" strokeWidth={2} />
            </span>
            <span className="pinned-pane-title truncate text-[12px] font-semibold text-[#1C1F1B]">
              {meta.title}
            </span>
            <span
              className={`inline-flex shrink-0 items-center rounded-full px-2 py-0.5 font-mono text-[9.5px] font-semibold ${pillClass}`}
            >
              {meta.statusLabel}
            </span>
          </div>
          <div className="flex shrink-0 items-center gap-0.5">
            {isActivity && (
              <button
                type="button"
                onClick={handleDockActivityToBar}
                title="Dock back to bottom MCP Activity bar"
                aria-label="Dock MCP Activity to bottom bar"
                className="pinned-pane-btn inline-flex h-6 w-6 items-center justify-center rounded-full text-[#5E625B] transition hover:bg-[#1C1F1B]/[0.07] hover:text-[#1C1F1B]"
              >
                <PanelBottom className="h-3 w-3" />
              </button>
            )}
            <button
              type="button"
              onClick={() => minimizePinned(wid)}
              title="Minimize pane"
              aria-label={`Minimize ${meta.title}`}
              className="pinned-pane-btn inline-flex h-6 w-6 items-center justify-center rounded-full text-[#5E625B] transition hover:bg-[#1C1F1B]/[0.07] hover:text-[#1C1F1B]"
            >
              <Minus className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => undockWidget(wid)}
              title="Undock to floating window"
              aria-label={`Float ${meta.title}`}
              className="pinned-pane-btn inline-flex h-6 w-6 items-center justify-center rounded-full text-[#5E625B] transition hover:bg-[#1C1F1B]/[0.07] hover:text-[#1C1F1B]"
            >
              <ExternalLink className="h-3 w-3" />
            </button>
            <button
              type="button"
              onClick={() => closePinnedWidget(wid)}
              title="Close pane"
              aria-label={`Close ${meta.title}`}
              className="pinned-pane-btn inline-flex h-6 w-6 items-center justify-center rounded-full text-[#5E625B] transition hover:bg-[#FCECE7] hover:text-[#C83D1A]"
            >
              <X className="h-3 w-3" />
            </button>
          </div>
        </div>
        <div
          className={`pinned-pane-body @container flex min-h-0 min-w-0 flex-1 flex-col overflow-x-hidden ${
            isBench
              ? 'overflow-hidden p-1.5'
              : isActivity
                ? 'overflow-hidden p-3'
                : 'overflow-y-auto p-3'
          }`}
        >
          {meta.render(true)}
        </div>
      </div>
    );
  };

  // Minimized restore chips (both floating & pinned widgets)
  const minimizedItems = [
    ...Object.keys(minimizedFloating)
      .filter((id) => minimizedFloating[id] && openWindows[id])
      .map((id) => ({ id, kind: 'floating' })),
    ...collectLeaves(dockTree)
      .filter((id) => minimizedPinned[id])
      .map((id) => ({ id, kind: 'pinned' })),
  ];

  return (
    <div
      className="flowos-canvas flex flex-col overflow-hidden text-[#1C1F1B]"
      style={{
        zoom: zoomScale,
        width: '100%',
        height: `${100 / zoomScale}vh`,
      }}
    >
      {/* Compact Serene TopBar */}
      <TopBar
        onOpenPalette={() => setPaletteOpen(true)}
        onCopyMcp={handleCopyMcp}
        onOpenWindow={openWindow}
        attachedCount={attachedCount}
        onYieldAll={handleYieldAll}
        settingsOpen={settingsOpen}
        settingsPinned={settingsPinned}
        onToggleSettings={handleToggleSettings}
      />

      {/* Main Single-Page Zero-Scroll Workspace (flex row when Settings is pinned) */}
      <div className="main-shell flex min-h-0 w-full flex-1 gap-3 px-5 pb-3 pt-2 lg:px-6">
        <main className="main-content flex min-h-0 min-w-0 flex-1 flex-col gap-3">
          {/* Compact Title Row */}
          <div className="page-title-row flex shrink-0 items-baseline justify-between gap-4">
            <div className="flex flex-wrap items-baseline gap-x-3 gap-y-0.5">
              <h1 className="page-title text-[28px] font-light leading-tight tracking-[-0.03em] text-[#1C1F1B] sm:text-[32px]">
                Bench Setup
              </h1>
              <p className="page-subtitle text-[13px] font-normal text-[#686C64]">
                Hardware twin, EVM plugin controls, and live MCP visibility
              </p>
            </div>
          </div>

          {/* Main Stage: Recursive Split Tree + Right Plugin Panel + Floating Windows Layer */}
          <div className="relative flex min-h-0 flex-1 flex-col gap-2.5">
            <BenchTwin
              key={layoutResetKey}
              activeSignal={activeSignal}
              dfuState={dfuState}
              helloState={helloState}
              openWindows={openWindows}
              minimizedFloating={minimizedFloating}
              minimizedPinned={minimizedPinned}
              dockTree={dockTree}
              visibleTree={visibleTree}
              attachedCount={attachedCount}
              confirmColdReset={confirmColdReset}
              renderPinnedPane={renderPinnedPane}
              stageRef={stageRef}
              activeDrag={activeDrag}
              localDropTarget={localDropTarget}
              onTriggerPin={triggerReset}
              onOpenWindow={openWindow}
              onToggleDock={toggleDockWidget}
              onRestoreWidget={restoreWidget}
              onQuickDfu={handleQuickDfu}
              onRunHello={handleRunHello}
            />

          {/* Floating Liquid-Glass Interface Windows */}
          {['bench', 'uart', 'dfu', 'logic', 'xds110', 'activity'].map((wid) => {
            if (!openWindows[wid]) return null;
            const meta = widgetMeta[wid];
            const def = WINDOW_DEFAULTS[wid];
            return (
              <FloatingWindow
                key={wid}
                id={wid}
                title={meta.title}
                icon={meta.icon}
                statusLabel={meta.statusLabel}
                statusTone={meta.statusTone}
                zIndex={windowZ[wid] ?? 50}
                zoomScale={zoomScale}
                defaultPos={windowPositions[wid] ?? def.pos}
                defaultSize={def.size}
                minimized={Boolean(minimizedFloating[wid])}
                onFocus={focusWindow}
                onMinimize={minimizeFloating}
                onDock={dockWidgetOneClick}
                onClose={closeWindow}
                onDragStart={handleFloatingDragStart}
                onDragMove={handleFloatingDragMove}
                onDragEnd={handleFloatingDragEnd}
              >
                {meta.render(true)}
              </FloatingWindow>
            );
          })}

          {/* Slim Minimized Window Restore Pill Tray */}
          {minimizedItems.length > 0 && (
            <div
              role="region"
              aria-label="Minimized windows"
              className="flex shrink-0 flex-wrap items-center gap-1.5 px-1 animate-fade-in"
            >
              <span className="mr-1 font-mono text-[9.5px] font-semibold uppercase tracking-wider text-[#7A7E76]">
                Minimized
              </span>
              {minimizedItems.map(({ id, kind }) => {
                const meta = widgetMeta[id];
                if (!meta) return null;
                const Icon = meta.icon;
                const shortLabel = WIDGET_SHORT_LABELS[id] ?? meta.title;
                return (
                  <button
                    key={`${kind}-${id}`}
                    type="button"
                    onClick={() => restoreWidget(id)}
                    className="minimized-pill inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-medium text-[#1C1F1B]"
                  >
                    <Icon className="h-3 w-3 text-[#F05832]" strokeWidth={2} />
                    <span>{shortLabel}</span>
                    <span className="font-mono text-[9.5px] text-[#7A7E76]">
                      · {kind === 'pinned' ? 'Pinned' : 'Float'} · Restore
                    </span>
                  </button>
                );
              })}
            </div>
          )}

          {/* Slim Bottom MCP Activity Toggle Bar + Overlay Drawer (hidden when pinned/floating) */}
          {!activityIsWindow && (
            <ActivityDrawer
              events={events}
              open={drawerOpen}
              mode={drawerMode}
              onToggleOpen={setDrawerOpen}
              onSetMode={setDrawerMode}
              onPinToGrid={handlePinActivityToGrid}
            />
          )}
          </div>
        </main>

        {/* Pinned Settings Sidebar (docked right-hand flex column, zero overlap) */}
        {settingsPinned && (
          <SettingsSidebar
            open={true}
            pinned={true}
            themeId={themeId}
            compactMode={compactMode}
            zoom={zoom}
            confirmColdReset={confirmColdReset}
            floatingCount={floatingCount}
            onTogglePin={handleToggleSettingsPin}
            onClose={handleCloseSettings}
            onSelectTheme={handleSelectTheme}
            onResetLayout={handleResetLayout}
            onCloseFloating={handleCloseFloating}
            onToggleCompactMode={handleToggleCompactMode}
            onToggleConfirmColdReset={setConfirmColdReset}
            onZoomIn={handleZoomIn}
            onZoomOut={handleZoomOut}
            onZoomReset={handleZoomReset}
          />
        )}
      </div>

      {/* Unpinned Settings Overlay Drawer */}
      {!settingsPinned && settingsOpen && (
        <SettingsSidebar
          open={settingsOpen}
          pinned={false}
          themeId={themeId}
          compactMode={compactMode}
          zoom={zoom}
          confirmColdReset={confirmColdReset}
          floatingCount={floatingCount}
          onTogglePin={handleToggleSettingsPin}
          onClose={handleCloseSettings}
          onSelectTheme={handleSelectTheme}
          onResetLayout={handleResetLayout}
          onCloseFloating={handleCloseFloating}
          onToggleCompactMode={handleToggleCompactMode}
          onToggleConfirmColdReset={setConfirmColdReset}
          onZoomIn={handleZoomIn}
          onZoomOut={handleZoomOut}
          onZoomReset={handleZoomReset}
        />
      )}

      {/* Global VS Code-Style Command Palette */}
      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        commands={commands}
      />

      {/* Cursor-following pill while dragging a pinned pane out (zero React re-renders) */}
      <div
        ref={dragGhostRef}
        aria-hidden="true"
        style={{ opacity: 0, transform: 'translate3d(-9999px, -9999px, 0)' }}
        className="dock-drag-ghost fixed left-0 top-0 z-[95] inline-flex items-center gap-2 rounded-full px-3 py-1.5 text-[11.5px] font-semibold text-[#1C1F1B]"
      >
        <GripHorizontal className="h-3.5 w-3.5 text-[#F05832]" />
        <span>
          {activeDrag?.fromPinned
            ? `${WIDGET_SHORT_LABELS[activeDrag.id] ?? activeDrag.id} · ${
                localDropTarget
                  ? localDropTarget.targetId === '__root__'
                    ? `Outer ${localDropTarget.side}`
                    : `${SPLIT_SIDE_LABELS[localDropTarget.side]} on ${
                        WIDGET_SHORT_LABELS[localDropTarget.targetId] ??
                        localDropTarget.targetId
                      }`
                  : 'Release to float'
              }`
            : ''}
        </span>
      </div>

      {/* Sleek Liquid-Glass Toast Notification */}
      {toast && (
        <div
          role="status"
          className="liquid-glass fixed bottom-16 right-6 z-[90] inline-flex items-center gap-2 rounded-full px-4 py-2 text-[12px] font-medium text-[#1C1F1B] animate-fade-in"
        >
          <CheckCircle2 className="h-4 w-4 text-[#157A3D]" />
          <span>{toast}</span>
        </div>
      )}
    </div>
  );
}
