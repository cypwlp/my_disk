import { useRef } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { ScannedEntry } from "./types";
import { formatBytes } from "./Treemap";

interface Props {
  items: ScannedEntry[];
  onOpen: (path: string) => void;
  empty: string;
}

export function FileTable({ items, onOpen, empty }: Props) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 32,
    overscan: 14,
  });

  return (
    <div className="table" ref={scrollRef}>
      {items.length === 0 ? (
        <div className="empty">{empty}</div>
      ) : (
        <div style={{ height: virtualizer.getTotalSize(), position: "relative" }}>
          {virtualizer.getVirtualItems().map((row) => {
            const item = items[row.index];
            return (
              <div
                key={row.key}
                className="row"
                style={{
                  position: "absolute",
                  top: 0,
                  left: 0,
                  width: "100%",
                  height: row.size,
                  transform: `translateY(${row.start}px)`,
                }}
                onClick={() => onOpen(item.path)}
              >
                <span className={`kind ${item.kind}`}>{item.kind === "dir" ? "▸" : "·"}</span>
                <span className="name" title={item.path}>
                  {item.name}
                </span>
                <span className="size">{formatBytes(item.size)}</span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
