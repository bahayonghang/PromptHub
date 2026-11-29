// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n, { ensureBundle } from "../../../runtime/i18n";
import { CommandPalette } from "./CommandPalette";
import { usePaletteStore } from "../paletteStore";
import { usePromptStore } from "../promptStore";
import { promptApi } from "../api";
import type { Prompt } from "../types";
// @ts-expect-error - Node file APIs are available in Vitest.
import { readFileSync } from "node:fs";

vi.mock("../api", async () => {
  const actual = await vi.importActual<typeof import("../api")>("../api");
  return {
    ...actual,
    promptApi: {
      ...actual.promptApi,
      searchPrompts: vi.fn(),
    },
  };
});

function prompt(id: string, title: string): Prompt {
  return {
    id,
    title,
    promptType: "text",
    userPrompt: "body",
    messages: [],
    variables: [],
    tags: [],
    images: [],
    videos: [],
    isFavorite: false,
    isPinned: false,
    isPrivate: false,
    isLocked: false,
    currentVersion: 1,
    usageCount: 3,
    createdAt: "2026-07-15T00:00:00Z",
    updatedAt: "2026-07-15T00:00:00Z",
  };
}

beforeEach(async () => {
  await ensureBundle("en");
  await i18n.changeLanguage("en");
  usePaletteStore.setState({ open: true });
  vi.mocked(promptApi.searchPrompts).mockResolvedValue({
    items: [prompt("off-page", "Off page prompt")],
    total: 1,
    limit: 5,
    offset: 0,
    hasMore: false,
  });
});

afterEach(() => {
  cleanup();
  usePaletteStore.setState({ open: false });
  delete document.documentElement.dataset.themeFamily;
});

describe("CommandPalette", () => {
  it("reveals the last keyboard option while keeping focus on the search field", async () => {
    document.documentElement.dataset.themeFamily = "airy-glass";
    render(<>
      <style>{readFileSync("src/styles/airy-controls.css", "utf8")}</style>
      <CommandPalette />
    </>);
    await screen.findByText("Off page prompt");
    const options = screen.getAllByRole("option");
    const last = options[options.length - 1];
    const marker = "3px solid var(--airy-input)";
    expect(getComputedStyle(options[0]).borderInlineStart).toBe(marker);
    last.scrollIntoView = vi.fn();
    const search = screen.getByRole("combobox");
    search.focus();
    for (let index = 1; index < options.length; index++) {
      fireEvent.keyDown(search, { key: "ArrowDown" });
    }
    expect(search.getAttribute("aria-activedescendant")).toBe(last.id);
    expect(getComputedStyle(last).borderInlineStart).toBe(marker);
    expect(getComputedStyle(options[0]).borderInlineStart).not.toBe(marker);
    expect(document.activeElement).toBe(search);
    expect(last.scrollIntoView).toHaveBeenCalledWith({ block: "nearest" });
  });

  it("shows an off-page prompt's usage and keeps keyboard hints on actions", async () => {
    render(<CommandPalette />);
    await waitFor(() =>
      expect(screen.getByText("Off page prompt")).toBeTruthy(),
    );
    expect(usePromptStore.getState().prompts).toEqual([]);
    expect(screen.getByText("Usage: 3").closest("kbd")).toBeNull();
    expect(screen.getByRole("option", { name: /new prompt/i }).querySelector("kbd")).toBeTruthy();
  });

  it("calls requestSelectPrompt for a prompt row", async () => {
    const requestSelectPrompt = vi.fn(async () => true);
    usePromptStore.setState({ requestSelectPrompt });
    render(<CommandPalette />);
    await waitFor(() =>
      expect(screen.getByText("Off page prompt")).toBeTruthy(),
    );
    fireEvent.click(screen.getByText("Off page prompt"));
    await waitFor(() =>
      expect(requestSelectPrompt).toHaveBeenCalledWith("off-page"),
    );
    expect(usePaletteStore.getState().open).toBe(false);
  });

  it("keeps the palette open when navigation is cancelled", async () => {
    usePromptStore.setState({
      requestSelectPrompt: vi.fn(async () => false),
    });
    render(<CommandPalette />);
    await waitFor(() =>
      expect(screen.getByText("Off page prompt")).toBeTruthy(),
    );
    fireEvent.click(screen.getByText("Off page prompt"));
    await waitFor(() =>
      expect(usePromptStore.getState().requestSelectPrompt).toHaveBeenCalled(),
    );
    expect(usePaletteStore.getState().open).toBe(true);
    expect(
      (screen.getByRole("combobox") as HTMLInputElement).value,
    ).toBe("");
  });

  it("catches a search failure without rejecting", async () => {
    const rejections: unknown[] = [];
    const onUnhandled = (reason: unknown) => {
      rejections.push(reason);
    };
    const nodeProcess = (
      globalThis as {
        process?: {
          on(event: "unhandledRejection", listener: (reason: unknown) => void): void;
          off(event: "unhandledRejection", listener: (reason: unknown) => void): void;
        };
      }
    ).process;
    nodeProcess?.on("unhandledRejection", onUnhandled);
    vi.mocked(promptApi.searchPrompts).mockRejectedValueOnce(new Error("search failed"));
    try {
      render(<CommandPalette />);
      await waitFor(() => expect(promptApi.searchPrompts).toHaveBeenCalled());
      await waitFor(() => expect(screen.getByText("Switch list and grid")).toBeTruthy());
      await Promise.resolve();
      await Promise.resolve();
      expect(rejections).toEqual([]);
    } finally {
      nodeProcess?.off("unhandledRejection", onUnhandled);
    }
  });

  it("toggles view mode through the store action", async () => {
    const setViewMode = vi.fn();
    usePromptStore.setState({ viewMode: "list", setViewMode });
    render(<CommandPalette />);
    fireEvent.click(screen.getByText("Switch list and grid"));
    expect(setViewMode).toHaveBeenCalledWith("grid");
  });
});
