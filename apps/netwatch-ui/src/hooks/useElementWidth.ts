import { useCallback, useRef, useState } from "react";

/**
 * Measure an element's content width with a ResizeObserver.
 * Returns a callback ref and the latest width in CSS pixels (0 until measured).
 */
export function useElementWidth<T extends HTMLElement>(): [(node: T | null) => void, number] {
  const [width, setWidth] = useState(0);
  const observerRef = useRef<ResizeObserver | null>(null);

  const ref = useCallback((node: T | null) => {
    observerRef.current?.disconnect();
    observerRef.current = null;
    if (!node) return;

    setWidth(node.clientWidth);
    const observer = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const next = entry.contentRect.width;
        setWidth((previous) => (Math.abs(previous - next) > 0.5 ? next : previous));
      }
    });
    observer.observe(node);
    observerRef.current = observer;
  }, []);

  return [ref, width];
}
