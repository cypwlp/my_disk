import "@testing-library/jest-dom/vitest";
import { afterEach } from "vitest";
import { cleanup, configure } from "@testing-library/react";

// Vitest runs with `globals: false`, so Testing Library's automatic cleanup
// hook is not registered. Without this, every test would see the previous
// test's DOM and queries would match multiple elements.
afterEach(cleanup);

// jsdom has no ResizeObserver; the treemap only needs it to re-layout on resize.
class ResizeObserverStub {
  observe() {}
  unobserve() {}
  disconnect() {}
}

if (!("ResizeObserver" in globalThis)) {
  (globalThis as unknown as { ResizeObserver: typeof ResizeObserverStub }).ResizeObserver =
    ResizeObserverStub;
}

// jsdom has no matchMedia; the theme switcher only needs the listener API.
if (!window.matchMedia) {
  window.matchMedia = (query: string) =>
    ({
      matches: false,
      media: query,
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false,
    }) as unknown as MediaQueryList;
}

// Cold CI runners need longer than the default 1 s for the first render to
// finish its async chain (default_db -> open_db -> scans -> summary).
configure({ asyncUtilTimeout: 3000 });
