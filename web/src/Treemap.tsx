import { useEffect, useRef } from "react";
import { hierarchy, treemap, treemapSquarify } from "d3-hierarchy";
import type { ScannedEntry } from "./types";

interface Props {
  items: ScannedEntry[];
  onOpen: (path: string) => void;
}

interface Cell {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
  path: string;
}

const PALETTE = ["#2f6f8f", "#3c7a5a", "#8a5a3c", "#6b4f8a", "#8a3c5a", "#3c5f8a"];

function colorFor(path: string): string {
  let hash = 0;
  for (let index = 0; index < path.length; index += 1) {
    hash = (hash * 31 + path.charCodeAt(index)) >>> 0;
  }
  return PALETTE[hash % PALETTE.length];
}

export function Treemap({ items, onOpen }: Props) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const cells = useRef<Cell[]>([]);

  useEffect(() => {
    const canvas = canvasRef.current;
    const wrap = wrapRef.current;
    if (!canvas || !wrap) return;

    const draw = () => {
      const width = wrap.clientWidth;
      const height = wrap.clientHeight;
      if (width === 0 || height === 0) return;

      const ratio = window.devicePixelRatio || 1;
      canvas.width = Math.floor(width * ratio);
      canvas.height = Math.floor(height * ratio);
      canvas.style.width = `${width}px`;
      canvas.style.height = `${height}px`;

      const context = canvas.getContext("2d");
      if (!context) return;
      context.setTransform(ratio, 0, 0, ratio, 0, 0);
      context.clearRect(0, 0, width, height);

      if (items.length === 0) {
        context.fillStyle = "#8b95a7";
        context.font = "14px system-ui";
        context.fillText("No entries at this level", 16, 28);
        cells.current = [];
        return;
      }

      const data = {
        name: "",
        path: "",
        value: 0,
        children: items.map((item) => ({
          name: item.name,
          path: item.path,
          value: Math.max(item.size, 1),
        })),
      };

      const root = hierarchy<any>(data)
        .sum((node: any) => node.value ?? 0)
        .sort((left: any, right: any) => (right.value ?? 0) - (left.value ?? 0));

      treemap<any>().size([width, height]).paddingInner(1).tile(treemapSquarify)(root);

      cells.current = [];
      for (const leaf of root.leaves() as any[]) {
        const boxWidth = leaf.x1 - leaf.x0;
        const boxHeight = leaf.y1 - leaf.y0;
        if (boxWidth < 1 || boxHeight < 1) continue;

        context.fillStyle = colorFor(leaf.data.path);
        context.fillRect(leaf.x0, leaf.y0, boxWidth, boxHeight);

        if (boxWidth > 78 && boxHeight > 22) {
          const label =
            leaf.data.name.length > 18 ? `${leaf.data.name.slice(0, 17)}…` : leaf.data.name;
          context.fillStyle = "rgba(255,255,255,0.94)";
          context.font = "12px system-ui";
          context.fillText(label, leaf.x0 + 6, leaf.y0 + 16);
          if (boxHeight > 38) {
            context.fillStyle = "rgba(255,255,255,0.62)";
            context.fillText(formatBytes(leaf.data.value), leaf.x0 + 6, leaf.y0 + 32);
          }
        }

        cells.current.push({
          x0: leaf.x0,
          y0: leaf.y0,
          x1: leaf.x1,
          y1: leaf.y1,
          path: leaf.data.path,
        });
      }
    };

    draw();
    const observer = new ResizeObserver(draw);
    observer.observe(wrap);
    return () => observer.disconnect();
  }, [items]);

  const handleClick = (event: React.MouseEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const bounds = canvas.getBoundingClientRect();
    const x = event.clientX - bounds.left;
    const y = event.clientY - bounds.top;
    const hit = cells.current.find(
      (cell) => x >= cell.x0 && x <= cell.x1 && y >= cell.y0 && y <= cell.y1,
    );
    if (hit) onOpen(hit.path);
  };

  return (
    <div className="treemap-wrap" ref={wrapRef}>
      <canvas ref={canvasRef} onClick={handleClick} />
    </div>
  );
}

export function formatBytes(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB", "PB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${bytes} B` : `${value.toFixed(1)} ${units[unit]}`;
}
