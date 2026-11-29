import { useLayoutEffect } from "react";

const SCROLLPORT_CLASSES = [
  "overflow-auto", "overflow-x-auto", "overflow-y-auto",
  "prompt-editor__workspace", "prompt-editor__body-pane", "prompt-editor__meta-pane",
];

function canScroll(node: Element) {
  const tall = node.scrollHeight > node.clientHeight;
  const wide = node.scrollWidth > node.clientWidth;
  if (!tall && !wide) return false;
  const style = getComputedStyle(node);
  return (tall && /^(auto|scroll)$/.test(style.overflowY || style.overflow)) ||
    (wide && /^(auto|scroll)$/.test(style.overflowX || style.overflow));
}

function overlap(a: DOMRect, b: DOMRect) {
  return Math.min(a.right, b.right, window.innerWidth) > Math.max(a.left, b.left, 0) &&
    Math.min(a.bottom, b.bottom, window.innerHeight) > Math.max(a.top, b.top, 0);
}

type Layer = { node: Element; zIndex: number };

// A popup's z-index orders it within its dialog, while the scrim orders the
// whole dialog against sibling dialogs and toasts. Keep both levels.
function layerPath(surface: Element): Layer[] {
  const path: Layer[] = [];
  for (let node: Element | null = surface; node; node = node.parentElement) {
    const zIndex = parseInt(getComputedStyle(node).zIndex, 10);
    if (Number.isFinite(zIndex) || node.classList.contains("airy-overlay")) {
      path.push({ node, zIndex: Number.isFinite(zIndex) ? zIndex : 0 });
    }
  }
  return path.reverse();
}

function compareLayers(a: Layer[], b: Layer[]) {
  for (let i = 0; i < Math.min(a.length, b.length); i++) {
    if (a[i].node === b[i].node) continue;
    if (a[i].zIndex !== b[i].zIndex) return a[i].zIndex - b[i].zIndex;
    return a[i].node.compareDocumentPosition(b[i].node) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1;
  }
  return a.length - b.length;
}

function watchSurfaces() {
  const surfaces = document.getElementsByClassName("airy-overlay");
  // Live class collections only visit known scrollports, including the editor's
  // responsive panes. Measure actual overflow before reading screen geometry.
  const ports = SCROLLPORT_CLASSES.map(name => document.getElementsByClassName(name));
  const textareas = document.getElementsByTagName("textarea");
  let frame = 0;
  let observed = new Set<Element>();
  const resize = typeof ResizeObserver === "undefined" ? undefined : new ResizeObserver(schedule);

  function measure() {
    frame = 0;
    const layers = Array.from(surfaces);
    if (document.documentElement.dataset.themeFamily !== "airy-glass") {
      resize?.disconnect();
      observed.clear();
      for (const node of layers) node.classList.remove("airy-overlay--scroll");
      return;
    }

    const candidates = new Set([...ports.flatMap(nodes => Array.from(nodes)), ...textareas]);
    const targets = new Set([...candidates, ...layers]);
    for (const node of observed) {
      if (!targets.has(node)) resize?.unobserve(node);
    }
    for (const node of targets) {
      if (!observed.has(node)) resize?.observe(node);
    }
    observed = targets;

    const scrolling = [...candidates].filter(canScroll).map(node => ({
      owner: node.closest(".airy-overlay"),
      rect: node.getBoundingClientRect(),
    }));
    const ordered = layers.map(node => ({ node, path: layerPath(node) }));
    ordered.sort((a, b) => compareLayers(a.path, b.path));
    const above = new Set<Element>();
    let budget = 6;
    const blurred = new Set<Element>();
    for (const { node } of ordered.reverse()) {
      above.add(node);
      if (budget === 0 || !scrolling.length) continue;
      const rect = node.getBoundingClientRect();
      if (scrolling.some(port => (!port.owner || !above.has(port.owner)) && overlap(rect, port.rect))) {
        blurred.add(node);
        budget--;
      }
    }
    for (const node of layers) {
      node.classList.toggle("airy-overlay--scroll", blurred.has(node));
    }
  }

  function schedule() {
    if (!frame) frame = window.requestAnimationFrame(measure);
  }

  const changes = new MutationObserver(schedule);
  changes.observe(document.body, { childList: true, characterData: true, subtree: true });
  changes.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme-family", "style", "class"] });
  document.addEventListener("scroll", schedule, true);
  document.addEventListener("load", schedule, true);
  window.addEventListener("resize", schedule);
  schedule();
  return () => {
    window.cancelAnimationFrame(frame);
    changes.disconnect();
    resize?.disconnect();
    document.removeEventListener("scroll", schedule, true);
    document.removeEventListener("load", schedule, true);
    window.removeEventListener("resize", schedule);
  };
}

let hosts = 0;
let stopWatching: (() => void) | undefined;

/** All mounted dialogs and the toast host share one viewport blur budget. */
export function useOverlayMaterials(visible: boolean) {
  useLayoutEffect(() => {
    if (!visible) return;
    hosts++;
    if (hosts === 1) stopWatching = watchSurfaces();
    return () => {
      hosts--;
      if (hosts === 0) {
        stopWatching?.();
        stopWatching = undefined;
      }
    };
  }, [visible]);
}
