import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import App from "./App";
import type { Finding, ScannedEntry, ScanSummary } from "./types";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(async () => null) }));
vi.mock("@tauri-apps/plugin-opener", () => ({ revealItemInDir: vi.fn(async () => {}) }));

// jsdom reports zero-height scroll containers, so the real virtualizer renders
// nothing. Render every row instead; virtualization itself is TanStack's job.
vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count }: { count: number }) => ({
    getTotalSize: () => count * 32,
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({
        index,
        key: index,
        start: index * 32,
        size: 32,
      })),
  }),
}));

const invokeMock = vi.mocked(invoke);

const diagnostics = {
  db: "/tmp/index.db",
  rulesPath: "/tmp/rules.json",
  rulesFileExists: true,
  totalRules: 11,
  customRules: 1,
};

const scan: ScanSummary = {
  id: 1,
  root: "/data",
  status: "done",
  files: 2,
  dirs: 1,
  bytes: 2048,
  skipped: 0,
  startedAt: 1,
  finishedAt: 2,
};

const entries: ScannedEntry[] = [
  { path: "/data/big.bin", parent: "/data", name: "big.bin", kind: "file", size: 1500, mtime: 1 },
  { path: "/data/sub", parent: "/data", name: "sub", kind: "dir", size: 500, mtime: 1 },
];

const finding: Finding = {
  ruleId: "win-user-temp",
  ruleName: "User temp folder",
  category: "temp",
  risk: "low",
  root: "/tmp",
  bytes: 1024,
  files: 3,
  minAgeDays: 1,
  enabledByDefault: true,
};

beforeEach(() => {
  vi.clearAllMocks();
  invokeMock.mockImplementation((command: string) => {
    switch (command) {
      case "default_db":
        return Promise.resolve("/tmp/index.db");
      case "open_db":
        return Promise.resolve(undefined);
      case "scans":
        return Promise.resolve([scan]);
      case "summary":
        return Promise.resolve(scan);
      case "children":
        return Promise.resolve(entries);
      case "top_files":
        return Promise.resolve([entries[0]]);
      case "largest_dirs":
        return Promise.resolve([entries[1]]);
      case "diagnostics":
        return Promise.resolve(diagnostics);
      case "findings":
        return Promise.resolve([finding]);
      case "clean_apply":
        return Promise.resolve({ dryRun: false, deletedFiles: 3, deletedBytes: 1024, skipped: [] });
      default:
        return Promise.resolve(null);
    }
  });
});

it("renders the scanned folder and the summary from the latest scan", async () => {
  render(<App />);

  // The same entry appears in the folder table and in the side panel.
  expect((await screen.findAllByText("big.bin")).length).toBeGreaterThan(0);
  expect(screen.getAllByText("sub").length).toBeGreaterThan(0);
  expect(screen.getByText("Total size")).toBeInTheDocument();
  expect(screen.getAllByText("2.0 KB").length).toBeGreaterThan(0);
  expect(invokeMock).toHaveBeenCalledWith("children", { scanId: 1, parent: "/data" });
});

it("lists cleanup findings and moves one to the trash after confirmation", async () => {
  const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(true);
  render(<App />);

  await screen.findAllByText("big.bin");
  await userEvent.click(screen.getByRole("button", { name: "Clean" }));

  expect(await screen.findByText("User temp folder")).toBeInTheDocument();
  expect(screen.getByText(/3\s*Files/i)).toBeInTheDocument();

  await userEvent.click(screen.getByRole("button", { name: "Trash" }));

  await waitFor(() =>
    expect(invokeMock).toHaveBeenCalledWith(
      "clean_apply",
      expect.objectContaining({ scanId: 1, ruleId: "win-user-temp", root: "/tmp", minAgeDays: 1 }),
    ),
  );
  expect(await screen.findByText(/moved 3 files/)).toBeInTheDocument();
  expect(confirmSpy).toHaveBeenCalledOnce();
});

it("does not call clean_apply when the confirmation is dismissed", async () => {
  vi.spyOn(window, "confirm").mockReturnValue(false);
  render(<App />);

  await screen.findAllByText("big.bin");
  await userEvent.click(screen.getByRole("button", { name: "Clean" }));
  await screen.findByText("User temp folder");
  await userEvent.click(screen.getByRole("button", { name: "Trash" }));

  expect(invokeMock).not.toHaveBeenCalledWith("clean_apply", expect.anything());
});
it("finds duplicates and trashes every extra copy after confirmation", async () => {
  const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(true);
  // The real invoke is generic; the mock only needs the command switch.
  const respond = (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "default_db":
        return Promise.resolve("/tmp/index.db");
      case "scans":
        return Promise.resolve([scan]);
      case "summary":
        return Promise.resolve(scan);
      case "children":
        return Promise.resolve(entries);
      case "top_files":
        return Promise.resolve([entries[0]]);
      case "largest_dirs":
        return Promise.resolve([entries[1]]);
      case "diagnostics":
        return Promise.resolve(diagnostics);
      case "findings":
        return Promise.resolve([finding]);
      case "duplicates":
        return Promise.resolve({
          groups: [
            {
              size: 4000,
              hash: "abc123",
              files: [{ path: "/data/a.bin", modified: 1 }, { path: "/data/b.bin", modified: 2 }],
              wastedBytes: 4000,
            },
          ],
          candidateFiles: 2,
          hashedFull: 2,
          hashHits: 0,
          wastedBytes: 4000,
          truncated: false,
        });
      case "dupes_clean":
        return Promise.resolve({
          dryRun: Boolean(args?.dryRun),
          deletedFiles: 1,
          deletedBytes: 4000,
          skipped: [],
        });
      default:
        return Promise.resolve(null);
    }
  };
  invokeMock.mockImplementation(respond as unknown as typeof invoke);

  render(<App />);
  await screen.findAllByText("big.bin");

  await userEvent.click(screen.getByRole("button", { name: "Duplicates" }));
  await userEvent.click(screen.getByRole("button", { name: "Find duplicates" }));

  expect(await screen.findByText("/data/a.bin")).toBeInTheDocument();
  expect(screen.getByText(/frees/i)).toBeInTheDocument();

  await userEvent.click(screen.getByRole("button", { name: "Remove duplicates" }));

  await waitFor(() =>
    expect(invokeMock).toHaveBeenCalledWith("dupes_clean", {
      scanId: 1,
      minSize: 1048576,
      keep: "oldest",
      dryRun: false,
    }),
  );
  expect(confirmSpy).toHaveBeenCalled();
  confirmSpy.mockRestore();
});
