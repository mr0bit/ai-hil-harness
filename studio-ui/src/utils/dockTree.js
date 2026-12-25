// Pure recursive binary split tree helpers for localized window docking.
// Leaf node:  { type: 'leaf', id: string }
// Split node: { type: 'split', id: string, orientation: 'horizontal' | 'vertical', children: [node, node] }

let splitSeq = 1;

function nextSplitId(aId, bId, orientation) {
  const shortOri = orientation === 'horizontal' ? 'h' : 'v';
  return `split-${shortOri}-${aId}-${bId}-${splitSeq++}`;
}

export function makeLeaf(id) {
  return { type: 'leaf', id };
}

export function collectLeaves(tree) {
  if (!tree) return [];
  if (tree.type === 'leaf') return [tree.id];
  return [
    ...collectLeaves(tree.children[0]),
    ...collectLeaves(tree.children[1]),
  ];
}

export function containsLeaf(tree, id) {
  if (!tree) return false;
  if (tree.type === 'leaf') return tree.id === id;
  return containsLeaf(tree.children[0], id) || containsLeaf(tree.children[1], id);
}

/**
 * Removes leaf `id` from `tree`, collapsing its parent split into the remaining sibling.
 * Returns `null` if the tree becomes empty.
 */
export function removeFromTree(tree, id) {
  if (!tree) return null;
  if (tree.type === 'leaf') {
    return tree.id === id ? null : tree;
  }
  const left = removeFromTree(tree.children[0], id);
  const right = removeFromTree(tree.children[1], id);
  if (!left && !right) return null;
  if (!left) return right;
  if (!right) return left;
  if (left === tree.children[0] && right === tree.children[1]) {
    return tree;
  }
  return { ...tree, children: [left, right] };
}

function wrapPair(targetNode, newId, side) {
  const newLeaf = makeLeaf(newId);
  const orientation =
    side === 'left' || side === 'right' ? 'horizontal' : 'vertical';
  const before = side === 'left' || side === 'top';
  const children = before ? [newLeaf, targetNode] : [targetNode, newLeaf];
  const aKey = before ? newId : targetNode.type === 'leaf' ? targetNode.id : 'sub';
  const bKey = before ? (targetNode.type === 'leaf' ? targetNode.id : 'sub') : newId;
  return {
    type: 'split',
    id: nextSplitId(aKey, bKey, orientation),
    orientation,
    children,
  };
}

/**
 * Splits `targetId` in `tree` by placing `newId` on `side` ('left' | 'right' | 'top' | 'bottom').
 * If `newId` already exists elsewhere in `tree`, it is removed first to prevent duplicate IDs.
 * If `tree` is empty or `targetId` is not found, wraps the root (or returns a single leaf).
 */
export function splitLeaf(tree, targetId, newId, side = 'bottom') {
  if (targetId === newId) return tree;
  const cleaned = removeFromTree(tree, newId);
  if (!cleaned) {
    return makeLeaf(newId);
  }
  if (!targetId || !containsLeaf(cleaned, targetId)) {
    return wrapPair(cleaned, newId, side);
  }

  function walk(node) {
    if (node.type === 'leaf') {
      if (node.id === targetId) {
        return wrapPair(node, newId, side);
      }
      return node;
    }
    const nextLeft = walk(node.children[0]);
    const nextRight = walk(node.children[1]);
    if (nextLeft === node.children[0] && nextRight === node.children[1]) {
      return node;
    }
    return { ...node, children: [nextLeft, nextRight] };
  }

  return walk(cleaned);
}

/**
 * Splits the entire root `tree` by placing `newId` along an outer edge.
 */
export function splitRoot(tree, newId, side = 'bottom') {
  const cleaned = removeFromTree(tree, newId);
  if (!cleaned) return makeLeaf(newId);
  return wrapPair(cleaned, newId, side);
}

/**
 * Filters `tree` to only leaves present in `visibleIds` (Set or Array),
 * collapsing any split that has only one visible child.
 * Original `tree` is untouched so restoring a minimized pane snaps it back into place.
 */
export function pruneTree(tree, visibleIds) {
  if (!tree) return null;
  const set = visibleIds instanceof Set ? visibleIds : new Set(visibleIds);
  if (tree.type === 'leaf') {
    return set.has(tree.id) ? tree : null;
  }
  const left = pruneTree(tree.children[0], set);
  const right = pruneTree(tree.children[1], set);
  if (!left && !right) return null;
  if (!left) return right;
  if (!right) return left;
  if (left === tree.children[0] && right === tree.children[1]) {
    return tree;
  }
  return { ...tree, children: [left, right] };
}

/**
 * Computes which local half ('top' | 'bottom' | 'left' | 'right') of a pane rect
 * the pointer should split into. Uses a 28% edge band with closest-edge center fallback.
 */
export function computeLocalDropSide(clientX, clientY, rect) {
  const w = Math.max(1, rect.width);
  const h = Math.max(1, rect.height);
  const rx = (clientX - rect.left) / w;
  const ry = (clientY - rect.top) / h;

  const dists = [
    { side: 'left', d: rx },
    { side: 'right', d: 1 - rx },
    { side: 'top', d: ry },
    { side: 'bottom', d: 1 - ry },
  ];

  // Edge band priority (28%)
  const inBand = dists.filter((item) => item.d <= 0.28);
  const candidates = inBand.length > 0 ? inBand : dists;

  let best = candidates[0];
  for (let i = 1; i < candidates.length; i += 1) {
    if (candidates[i].d < best.d) {
      best = candidates[i];
    }
  }
  return best.side;
}

/**
 * Checks whether the pointer is near an outer edge of the stage container.
 * Returns 'left' | 'right' | 'bottom' | 'top' | null.
 */
export function computeOuterDropSide(clientX, clientY, rect, allowCenter = false) {
  if (!rect) return null;
  const pad = 26;
  if (
    clientX < rect.left - pad ||
    clientX > rect.right + pad ||
    clientY < rect.top - pad ||
    clientY > rect.bottom + pad
  ) {
    return null;
  }

  if (allowCenter) {
    return computeLocalDropSide(clientX, clientY, rect);
  }

  const edgeThreshold = 22;
  const distLeft = clientX - rect.left;
  const distRight = rect.right - clientX;
  const distBottom = rect.bottom - clientY;
  const distTop = clientY - rect.top;

  if (distBottom <= edgeThreshold) return 'bottom';
  if (distLeft <= edgeThreshold) return 'left';
  if (distRight <= edgeThreshold) return 'right';
  if (distTop <= edgeThreshold) return 'top';
  return null;
}

export const SPLIT_SIDE_LABELS = {
  top: 'Split Top',
  bottom: 'Split Bottom',
  left: 'Split Left',
  right: 'Split Right',
};

export const SPLIT_SIDE_PHRASES = {
  top: 'above',
  bottom: 'below',
  left: 'left of',
  right: 'right of',
};
