import { useRef } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { ScannedEntry } from "./types";
import { formatBytes } from "./Treemap";
import { IconEmpty, IconExternal, IconFile, IconFolder } from "./Icons";
import type { Translate } from "./i18n";

interface Props {
  items: ScannedEntry[];
  onOpen: (path: string) => void;
  empty: string;
  t: Translate;
  onReveal?: (path: string) => void;
}

const ROW_HEIGHT = 34;

export function FileTable({ items, onOpen, empty, t, onReveal }: Props) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 14,
  });

  return (
    <div className="table-shell">
      <div className="table-head">
        <span className="name">{t("nameColumn")}</span>
        <span className="size">{t("sizeColumn")}</span>
      </div>
      <div className="table" ref={scrollRef}>
        {items.length === 0 ? (
          <div className="empty">
            <IconEmpty />
            <span>{empty}</span>
          </div>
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
                  title={item.path}
                >
                  <span className={`icon ${item.kind}`}>
                    {item.kind === "dir" ? <IconFolder /> : <IconFile />}
                  </span>
                  <span className="name">{item.name}</span>
                  <span className="size">{formatBytes(item.size)}</span>
                  {onReveal ? (
                    <button
                      className="row-action"
                      title={t("reveal")}
                      onClick={(event) => {
                        event.stopPropagation();
                        onReveal(item.path);
                      }}
                    >
                      <IconExternal width={13} height={13} />
                    </button>
                  ) : null}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
