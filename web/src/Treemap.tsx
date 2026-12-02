import { useEffect, useRef, useState } from "react";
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
  name: string;
  size: number;
  color: string;
}

interface Layout {
  width: number;
  height: number;
  cells: Cell[];
}

/** A curated palette reads as designed; lightness scales with size so the
 * biggest blocks stand out without turning the map into a rainbow. */
const PALETTE = [
  "#3b82f6",
  "#14b8a6",
  "#8b5cf6",
  "#f59e0b",
  "#ec4899",
  "#22c55e",
  "#06b6d4",
  "#f97316",
];

function colorFor(index: number, size: number, max: number): string {
  const hex = PALETTE[index % PALETTE.length];
  const weight = max > 0 ? Math.min(1, Math.log10(size + 10) / Math.log10(max + 10)) : 1;
  const shade = 0.55 + weight * 0.45;
  const value = Number.parseInt(hex.slice(1), 16);
  const r = Math.round(((value >> 16) & 0xff) * shade);
  const g = Math.round(((value >> 8) & 0xff) * shade);
  const b = Math.round((value & 0xff) * shade);
  return `rgb(${r} ${g} ${b})`;
}

export function Treemap({ items, onOpen }: Props) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const layoutRef = useRef<Layout>({ width: 0, height: 0, cells: [] });
  const hoverRef = useRef(-1);
  const [tooltip, setTooltip] = useState<{ x: number; y: number; cell: Cell } | null>(null);

  function draw(hovered: number) {
    const canvas = canvasRef.current;
    const layout = layoutRef.current;
    if (!canvas || layout.width === 0) return;

    const ratio = window.devicePixelRatio || 1;
    canvas.width = Math.floor(layout.width * ratio);
    canvas.height = Math.floor(layout.height * ratio);
    canvas.style.width = `${layout.width}px`;
    canvas.style.height = `${layout.height}px`;

    const context = canvas.getContext("2d");
    if (!context) return;
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    context.clearRect(0, 0, layout.width, layout.height);

    if (layout.cells.length === 0) {
      return;
    }

    layout.cells.forEach((cell, index) => {
      const width = cell.x1 - cell.x0;
      const height = cell.y1 - cell.y0;
      const isHovered = index === hovered;

      context.beginPath();
      context.roundRect(cell.x0, cell.y0, width, height, 5);
      context.fillStyle = cell.color;
      context.fill();

      if (isHovered) {
        context.strokeStyle = "rgba(255,255,255,0.85)";
        context.lineWidth = 1.5;
        context.stroke();
      }

      if (width > 74 && height > 26) {
        context.save();
        context.beginPath();
        context.roundRect(cell.x0, cell.y0, width, height, 5);
        context.clip();

        const label =
          cell.name.length > Math.floor(width / 7) ? `${cell.name.slice(0, Math.max(4, Math.floor(width / 7) - 1))}…` : cell.name;
        context.fillStyle = "rgba(255,255,255,0.95)";
        context.font = "600 11.5px system-ui, sans-serif";
        context.fillText(label, cell.x0 + 7, cell.y0 + 17);

        if (height > 40) {
          context.fillStyle = "rgba(255,255,255,0.65)";
          context.font = "11px system-ui, sans-serif";
          context.fillText(formatBytes(cell.size), cell.x0 + 7, cell.y0 + 32);
        }

        context.restore();
      }
    });
  }

  function rebuild() {
    const wrap = wrapRef.current;
    if (!wrap) return;
    const width = wrap.clientWidth;
    const height = wrap.clientHeight;
    if (width === 0 || height === 0) return;

    if (items.length === 0) {
      layoutRef.current = { width, height, cells: [] };
      draw(-1);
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

    treemap<any>().size([width, height]).paddingInner(2).paddingOuter(0).tile(treemapSquarify)(root);

    const leaves = root.leaves() as any[];
    const max = Math.max(...leaves.map((leaf) => leaf.value as number), 1);
    const cells: Cell[] = leaves
      .filter((leaf) => leaf.x1 - leaf.x0 >= 2 && leaf.y1 - leaf.y0 >= 2)
      .map((leaf, index) => ({
        x0: leaf.x0,
        y0: leaf.y0,
        x1: leaf.x1,
        y1: leaf.y1,
        path: leaf.data.path,
        name: leaf.data.name,
        size: leaf.data.value,
        color: colorFor(index, leaf.data.value, max),
      }));

    layoutRef.current = { width, height, cells };
    draw(hoverRef.current);
  }

  useEffect(() => {
    rebuild();
    const wrap = wrapRef.current;
    if (!wrap) return;
    const observer = new ResizeObserver(rebuild);
    observer.observe(wrap);
    return () => observer.disconnect();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [items]);

  const hit = (event: React.MouseEvent<HTMLCanvasElement>): { index: number; cell: Cell } | null => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const bounds = canvas.getBoundingClientRect();
    const x = event.clientX - bounds.left;
    const y = event.clientY - bounds.top;
    const index = layoutRef.current.cells.findIndex(
      (cell) => x >= cell.x0 && x <= cell.x1 && y >= cell.y0 && y <= cell.y1,
    );
    return index >= 0 ? { index, cell: layoutRef.current.cells[index] } : null;
  };

  const handleMove = (event: React.MouseEvent<HTMLCanvasElement>) => {
    const found = hit(event);
    const index = found?.index ?? -1;
    if (index !== hoverRef.current) {
      hoverRef.current = index;
      draw(index);
    }
    setTooltip(found ? { x: event.nativeEvent.offsetX, y: event.nativeEvent.offsetY, cell: found.cell } : null);
  };

  return (
    <div className="treemap-wrap" ref={wrapRef}>
      <canvas
        ref={canvasRef}
        onMouseMove={handleMove}
        onMouseLeave={() => {
          hoverRef.current = -1;
          draw(-1);
          setTooltip(null);
        }}
        onClick={(event) => {
          const found = hit(event);
          if (found) onOpen(found.cell.path);
        }}
      />
      {tooltip ? (
        <div className="tooltip" style={{ left: tooltip.x, top: tooltip.y }}>
          <strong>{tooltip.cell.name}</strong>
          <span>{formatBytes(tooltip.cell.size)}</span>
        </div>
      ) : null}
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
