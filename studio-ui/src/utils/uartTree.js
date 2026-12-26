// Recursive binary split + tab-group tree helpers for UartWorkspace.
// Leaf node:  { type: 'leaf', id: string, tabs: string[], activeTab: string }
// Split node: { type: 'split', id: string, orientation: 'horizontal' | 'vertical', children: [node, node] }

let seq = 1;

function nextId(prefix = 'u') {
  return `${prefix}-${Date.now().toString(36)}-${seq++}`;
}

export function makeUartLeaf(tabs, activeTab = null, id = null) {
  const unique = [];
  for (const t of tabs) {
    if (t && !unique.includes(t)) unique.push(t);
  }
  const active = unique.includes(activeTab) ? activeTab : unique[0] ?? null;
  return {
    type: 'leaf',
    id: id || nextId('uleaf'),
    tabs: unique,
    activeTab: active,
  };
}

export function buildDefaultUartTree(portIds = []) {
  if (!portIds || portIds.length === 0) return null;
  return makeUartLeaf(portIds, portIds[0], 'uleaf-root');
}

export function collectUartTabs(tree) {
  if (!tree) return [];
  if (tree.type === 'leaf') return [...tree.tabs];
  return [...collectUartTabs(tree.children[0]), ...collectUartTabs(tree.children[1])];
}

export function collectUartLeaves(tree) {
  if (!tree) return [];
  if (tree.type === 'leaf') return [tree];
  return [...collectUartLeaves(tree.children[0]), ...collectUartLeaves(tree.children[1])];
}

export function findLeafById(tree, leafId) {
  if (!tree) return null;
  if (tree.type === 'leaf') return tree.id === leafId ? tree : null;
  return findLeafById(tree.children[0], leafId) || findLeafById(tree.children[1], leafId);
}

export function findLeafByTab(tree, tabId) {
  if (!tree) return null;
  if (tree.type === 'leaf') return tree.tabs.includes(tabId) ? tree : null;
  return findLeafByTab(tree.children[0], tabId) || findLeafByTab(tree.children[1], tabId);
}

export function removeTabFromTree(tree, tabId) {
  if (!tree) return null;
  if (tree.type === 'leaf') {
    if (!tree.tabs.includes(tabId)) return tree;
    const nextTabs = tree.tabs.filter((t) => t !== tabId);
    if (nextTabs.length === 0) return null;
    const nextActive = tree.activeTab === tabId ? nextTabs[0] : tree.activeTab;
    return { ...tree, tabs: nextTabs, activeTab: nextActive };
  }
  const left = removeTabFromTree(tree.children[0], tabId);
  const right = removeTabFromTree(tree.children[1], tabId);
  if (!left && !right) return null;
  if (!left) return right;
  if (!right) return left;
  if (left === tree.children[0] && right === tree.children[1]) return tree;
  return { ...tree, children: [left, right] };
}

export function setLeafActiveTab(tree, leafId, tabId) {
  if (!tree) return null;
  if (tree.type === 'leaf') {
    if (tree.id !== leafId || !tree.tabs.includes(tabId) || tree.activeTab === tabId) {
      return tree;
    }
    return { ...tree, activeTab: tabId };
  }
  const left = setLeafActiveTab(tree.children[0], leafId, tabId);
  const right = setLeafActiveTab(tree.children[1], leafId, tabId);
  if (left === tree.children[0] && right === tree.children[1]) return tree;
  return { ...tree, children: [left, right] };
}

export function groupTabIntoLeaf(tree, targetLeafId, tabId) {
  if (!tree) return makeUartLeaf([tabId], tabId);
  const targetBefore = findLeafById(tree, targetLeafId);
  if (targetBefore && targetBefore.tabs.includes(tabId)) {
    return setLeafActiveTab(tree, targetLeafId, tabId);
  }
  const cleaned = removeTabFromTree(tree, tabId);
  if (!cleaned) return makeUartLeaf([tabId], tabId);

  if (!findLeafById(cleaned, targetLeafId)) {
    // Target leaf collapsed (e.g. it only held the dragged tab); attach to first leaf
    const first = collectUartLeaves(cleaned)[0];
    if (!first) return makeUartLeaf([tabId], tabId);
    return groupTabIntoLeaf(cleaned, first.id, tabId);
  }

  function walk(node) {
    if (node.type === 'leaf') {
      if (node.id === targetLeafId) {
        return {
          ...node,
          tabs: node.tabs.includes(tabId) ? node.tabs : [...node.tabs, tabId],
          activeTab: tabId,
        };
      }
      return node;
    }
    const left = walk(node.children[0]);
    const right = walk(node.children[1]);
    if (left === node.children[0] && right === node.children[1]) return node;
    return { ...node, children: [left, right] };
  }

  return walk(cleaned);
}

function wrapUartPair(targetNode, tabId, side) {
  const newLeaf = makeUartLeaf([tabId], tabId);
  const orientation = side === 'left' || side === 'right' ? 'horizontal' : 'vertical';
  const before = side === 'left' || side === 'top';
  return {
    type: 'split',
    id: nextId(`usplit-${orientation === 'horizontal' ? 'h' : 'v'}`),
    orientation,
    children: before ? [newLeaf, targetNode] : [targetNode, newLeaf],
  };
}

export function splitLeafWithTab(tree, targetLeafId, tabId, side = 'right') {
  if (side === 'center') {
    return groupTabIntoLeaf(tree, targetLeafId, tabId);
  }
  const targetBefore = findLeafById(tree, targetLeafId);
  if (targetBefore && targetBefore.tabs.length === 1 && targetBefore.tabs[0] === tabId) {
    return tree;
  }

  const cleaned = removeTabFromTree(tree, tabId);
  if (!cleaned) return makeUartLeaf([tabId], tabId);

  if (!targetLeafId || !findLeafById(cleaned, targetLeafId)) {
    return wrapUartPair(cleaned, tabId, side);
  }

  function walk(node) {
    if (node.type === 'leaf') {
      if (node.id === targetLeafId) {
        return wrapUartPair(node, tabId, side);
      }
      return node;
    }
    const left = walk(node.children[0]);
    const right = walk(node.children[1]);
    if (left === node.children[0] && right === node.children[1]) return node;
    return { ...node, children: [left, right] };
  }

  return walk(cleaned);
}

export function computeUartDropZone(clientX, clientY, rect) {
  const w = Math.max(1, rect.width);
  const h = Math.max(1, rect.height);
  const rx = (clientX - rect.left) / w;
  const ry = (clientY - rect.top) / h;

  const band = 0.25;
  const edgeDists = [
    { zone: 'left', d: rx },
    { zone: 'right', d: 1 - rx },
    { zone: 'top', d: ry },
    { zone: 'bottom', d: 1 - ry },
  ].filter((item) => item.d <= band);

  if (edgeDists.length === 0) return 'center';

  let best = edgeDists[0];
  for (let i = 1; i < edgeDists.length; i += 1) {
    if (edgeDists[i].d < best.d) best = edgeDists[i];
  }
  return best.zone;
}

export function isValidUartTree(node) {
  if (!node || typeof node !== 'object') return false;
  if (node.type === 'leaf') {
    return typeof node.id === 'string' && Array.isArray(node.tabs);
  }
  if (node.type === 'split') {
    return (
      typeof node.id === 'string' &&
      (node.orientation === 'horizontal' || node.orientation === 'vertical') &&
      Array.isArray(node.children) &&
      node.children.length === 2 &&
      isValidUartTree(node.children[0]) &&
      isValidUartTree(node.children[1])
    );
  }
  return false;
}

export function filterTreeToPorts(tree, validPortIds) {
  const validSet = new Set(validPortIds);
  function walk(node) {
    if (!node) return null;
    if (node.type === 'leaf') {
      const kept = node.tabs.filter((t) => validSet.has(t));
      if (kept.length === 0) return null;
      return {
        ...node,
        tabs: kept,
        activeTab: kept.includes(node.activeTab) ? node.activeTab : kept[0],
      };
    }
    const left = walk(node.children[0]);
    const right = walk(node.children[1]);
    if (!left && !right) return null;
    if (!left) return right;
    if (!right) return left;
    if (left === node.children[0] && right === node.children[1]) return node;
    return { ...node, children: [left, right] };
  }
  return walk(tree);
}

export const UART_DROP_LABELS = {
  left: 'Split Left',
  right: 'Split Right',
  top: 'Split Top',
  bottom: 'Split Bottom',
  center: 'Group Tab',
};
