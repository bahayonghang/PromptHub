// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n, { ensureBundle } from "../../../../runtime/i18n";
import type { Folder, Prompt, PromptTypeDefinition } from "../../types";
import { PromptDetailModal, type PromptDetailModalProps } from "./PromptDetailModal";
import { PromptEditor } from "../PromptEditor";
import modalSrc from "./PromptDetailModal.tsx?raw";
// @ts-expect-error - node types are not installed in this frontend project.
import { readFileSync } from "node:fs";
import { resetPreferredChatModeForTests } from "../../definitionMode";
import { usePromptStore } from "../../promptStore";
import { useToastStore } from "../../../notifications/toastStore";

const initialStore = usePromptStore.getState();

function folder(id: string, name: string): Folder {
  return {
    id,
    name,
    parentId: null,
    sortOrder: 0,
    createdAt: "2026-07-15T00:00:00Z",
  };
}

function savedPrompt(): Prompt {
  return {
    id: "prompt-1",
    title: "Saved title",
    promptType: "text",
    userPrompt: "Saved body",
    messages: [],
    variables: [],
    tags: ["saved-tag"],
    folderId: null,
    images: [],
    videos: [],
    isFavorite: false,
    isPinned: false,
    isPrivate: false,
    isLocked: false,
    currentVersion: 1,
    usageCount: 0,
    createdAt: "2026-07-15T00:00:00Z",
    updatedAt: "2026-07-15T00:00:00Z",
  };
}

beforeEach(async () => {
  await ensureBundle("en");
  await i18n.changeLanguage("en");
  resetPreferredChatModeForTests();
});

afterEach(() => {
  cleanup();
  usePromptStore.setState(initialStore, true);
  for (const toast of useToastStore.getState().toasts) {
    useToastStore.getState().dismiss(toast.id);
  }
});

describe("PromptDetailModal", () => {
  it("uses the smaller Airy radius for the actions menu inside a dialog", () => {
    const style = document.createElement("style");
    const globals = readFileSync("src/styles/globals.css", "utf8");
    // The material rules follow Tailwind's build-time layers.
    style.textContent = globals.slice(globals.indexOf('[data-theme-family="airy-glass"] {'));
    document.head.append(style);
    document.documentElement.dataset.themeFamily = "airy-glass";
    try {
      renderSavedModal();
      fireEvent.click(screen.getByRole("button", { name: "More actions" }));
      const menu = screen.getByRole("menu");
      const dialog = screen.getByRole("dialog");
      expect(getComputedStyle(dialog).borderRadius).toBe("var(--airy-radius-sheet)");
      expect(getComputedStyle(menu).borderRadius).toBe("var(--airy-radius-well)");
      document.documentElement.dataset.themeFamily = "claude";
      expect(getComputedStyle(menu).borderRadius).not.toBe("var(--airy-radius-well)");
    } finally {
      style.remove();
      delete document.documentElement.dataset.themeFamily;
    }
  });

  it("keeps focus on the new Prompt title while typing", async () => {
    render(
      <PromptDetailModal
        open
        creating
        prompt={null}
        prompts={[]}
        versions={[]}
        folders={[]}
        promptTypeDefinitions={[]}
        knownTags={[]}
        onClose={vi.fn()}
        onCreate={vi.fn()}
        onSave={vi.fn()}
        onCreateFolder={vi.fn(async () => null)}
        onCreatePromptType={vi.fn(async () => null)}
        onToggleFavorite={vi.fn()}
        onTogglePin={vi.fn()}
        onDuplicate={vi.fn()}
        onDelete={vi.fn()}
        onCreateVersion={vi.fn()}
        onRollback={vi.fn()}
      />,
    );

    const pencil = screen.getByRole("button", { name: "Read only" });
    await waitFor(() => expect(document.activeElement).toBe(pencil));

    const title = screen.getByLabelText("Title") as HTMLInputElement;
    title.focus();
    expect(document.activeElement).toBe(title);

    fireEvent.change(title, { target: { value: "u" } });
    await act(async () => {
      await new Promise<void>((resolve) => window.setTimeout(resolve, 20));
    });

    expect(title.value).toBe("u");
    expect(screen.getByLabelText("Title")).toBe(title);
    expect(document.activeElement).toBe(title);
  });

  it("omits unchanged tags so a title edit preserves concurrent tag writes", async () => {
    const onSave = vi.fn<PromptDetailModalProps["onSave"]>()
      .mockResolvedValueOnce({ ...savedPrompt(), tags: ["saved-tag", "agent-tag"] })
      .mockResolvedValueOnce({ ...savedPrompt(), tags: ["saved-tag"] });
    render(
      <PromptDetailModal
        open
        creating={false}
        prompt={savedPrompt()}
        prompts={[savedPrompt()]}
        versions={[]}
        folders={[folder("existing", "Existing")]}
        promptTypeDefinitions={[] as PromptTypeDefinition[]}
        knownTags={["saved-tag"]}
        onClose={vi.fn()}
        onCreate={vi.fn()}
        onSave={onSave}
        onCreateFolder={vi.fn(async () => null)}
        onCreatePromptType={vi.fn(async () => null)}
        onToggleFavorite={vi.fn()}
        onTogglePin={vi.fn()}
        onDuplicate={vi.fn()}
        onDelete={vi.fn()}
        onCreateVersion={vi.fn()}
        onRollback={vi.fn()}
      />,
    );

    fireEvent.change(screen.getByLabelText("Title"), {
      target: { value: "Renamed" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(onSave).toHaveBeenCalledOnce());
    expect(onSave).toHaveBeenCalledWith(
      "prompt-1",
      expect.objectContaining({
        title: "Renamed",
        userPrompt: "Saved body",
      }),
    );
    expect(onSave.mock.calls[0][1]).not.toHaveProperty("tags");
    fireEvent.click(await screen.findByRole("button", { name: /remove.*agent-tag/i }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(onSave).toHaveBeenCalledTimes(2));
    expect(onSave.mock.calls[1][1].tags).toEqual(["saved-tag"]);
  });

  it.each(["editor", "modal"])("keeps an explicit tag reversal while the %s save is pending", async (form) => {
    const prompt = savedPrompt();
    let complete!: (saved: Prompt) => void;
    const onSave = vi.fn<PromptDetailModalProps["onSave"]>()
      .mockImplementationOnce(() => new Promise((resolve) => { complete = resolve; }))
      .mockResolvedValue(prompt);
    if (form === "modal") {
      renderSavedModal(prompt, onSave);
    } else {
      render(<PromptEditor
        prompt={prompt} creating={false} folders={[]} knownTags={[]} promptTypeDefinitions={[]}
        onCreate={vi.fn()} onSave={onSave} onCancelCreate={vi.fn()}
        onCreateFolder={vi.fn()} onCreatePromptType={vi.fn()}
      />);
    }
    const save = screen.getByRole("button", { name: "Save" });
    const tag = screen.getByLabelText("Tags");
    fireEvent.change(tag, { target: { value: "temporary" } });
    fireEvent.keyDown(tag, { key: "Enter" });
    fireEvent.click(save);
    expect(onSave.mock.calls[0][1].tags).toEqual(["saved-tag", "temporary"]);
    fireEvent.click(screen.getByRole("button", { name: /remove.*temporary/i }));
    fireEvent.click(save);
    expect(onSave).toHaveBeenCalledTimes(1);

    await act(async () => complete({ ...prompt, tags: ["saved-tag", "temporary"] }));
    fireEvent.click(save);
    expect(onSave.mock.calls[1][1].tags).toEqual(["saved-tag"]);
  });

  it("keeps the overlay open when save validation fails", async () => {
    const onSave = vi.fn();
    const onClose = vi.fn();
    render(
      <PromptDetailModal
        open
        creating={false}
        prompt={savedPrompt()}
        prompts={[savedPrompt()]}
        versions={[]}
        folders={[]}
        promptTypeDefinitions={[]}
        knownTags={[]}
        onClose={onClose}
        onCreate={vi.fn()}
        onSave={onSave}
        onCreateFolder={vi.fn(async () => null)}
        onCreatePromptType={vi.fn(async () => null)}
        onToggleFavorite={vi.fn()}
        onTogglePin={vi.fn()}
        onDuplicate={vi.fn()}
        onDelete={vi.fn()}
        onCreateVersion={vi.fn()}
        onRollback={vi.fn()}
      />,
    );
    fireEvent.change(screen.getByLabelText("Title"), { target: { value: "   " } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(onSave).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("offers three close answers when the draft is dirty", async () => {
    const onClose = vi.fn();
    render(
      <PromptDetailModal
        open
        creating={false}
        prompt={savedPrompt()}
        prompts={[savedPrompt()]}
        versions={[]}
        folders={[]}
        promptTypeDefinitions={[]}
        knownTags={[]}
        onClose={onClose}
        onCreate={vi.fn()}
        onSave={vi.fn(async () => savedPrompt())}
        onCreateFolder={vi.fn(async () => null)}
        onCreatePromptType={vi.fn(async () => null)}
        onToggleFavorite={vi.fn()}
        onTogglePin={vi.fn()}
        onDuplicate={vi.fn()}
        onDelete={vi.fn()}
        onCreateVersion={vi.fn()}
        onRollback={vi.fn()}
      />,
    );
    fireEvent.change(screen.getByLabelText("Title"), {
      target: { value: "Dirty" },
    });
    fireEvent.click(screen.getAllByRole("button", { name: "Close" })[0]);
    expect(screen.getByRole("button", { name: "Save and close" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Discard and close" })).toBeTruthy();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
    });
    expect(onClose).not.toHaveBeenCalled();
    expect(
      (screen.getByLabelText("Title") as HTMLInputElement).value,
    ).toBe("Dirty");
  });

  it("calls onCreate and not onClose when Create succeeds", async () => {
    const { onClose, onCreate } = renderCreateModal();
    fillCreateDraft();
    fireEvent.click(screen.getByRole("button", { name: "Create" }));
    await waitFor(() => expect(onCreate).toHaveBeenCalledOnce());
    expect(onClose).not.toHaveBeenCalled();
  });

  it("saves through the registered detail action without closing", async () => {
    const { onClose, onCreate } = renderCreateModal();
    fillCreateDraft();
    await waitFor(() => {
      expect(usePromptStore.getState().detailActions).not.toBeNull();
    });
    await act(async () => {
      await usePromptStore.getState().detailActions?.save();
    });
    expect(onCreate).toHaveBeenCalledOnce();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("keeps the overlay open when create validation fails", () => {
    const { onClose, onCreate } = renderCreateModal();
    fireEvent.change(screen.getByLabelText("Title"), { target: { value: "   " } });
    fireEvent.change(screen.getByLabelText("Content for message 1"), {
      target: { value: "Body" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Create" }));
    expect(onCreate).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("keeps the overlay open when onCreate fails", async () => {
    const { onClose, onCreate } = renderCreateModal({
      onCreate: vi.fn(async () => null),
    });
    fillCreateDraft();
    fireEvent.click(screen.getByRole("button", { name: "Create" }));
    await waitFor(() => expect(onCreate).toHaveBeenCalledOnce());
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("does not call onClose after create-mode Save and close", async () => {
    const { onClose, onCreate } = renderCreateModal();
    fillCreateDraft();
    fireEvent.click(screen.getAllByRole("button", { name: "Close" })[0]);
    fireEvent.click(screen.getByRole("button", { name: "Save and close" }));
    await waitFor(() => expect(onCreate).toHaveBeenCalledOnce());
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.queryByRole("heading", { name: "Unsaved changes" })).toBeNull();
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("places header and content copy controls before their titles", () => {
    renderSavedModal();
    const copies = screen.getAllByRole("button", { name: "Copy Saved title" });
    expect(copies).toHaveLength(2);
    expect(copies[0]?.nextElementSibling?.textContent).toContain("Saved title");
    expect(copies[1]?.nextElementSibling?.textContent).toContain("Prompt content");
    expect(
      screen.getByRole("group", { name: "Prompt content" }).querySelector(
        "button[aria-label='Copy Saved title']",
      ),
    ).toBeNull();
  });

  it("copyFilled increments usage after a successful persisted copy", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    stubClipboard(writeText);
    const incrementUsage = vi.fn(async (id: string) => ({ id, usageCount: 1 }));
    const copyPrompt = vi.fn(async () => ({
      systemPrompt: null,
      userPrompt: "Saved body",
      messages: [],
      unexpanded: [],
    }));
    usePromptStore.setState({
      api: {
        ...usePromptStore.getState().api,
        copyPrompt,
        incrementUsage,
      },
    });
    renderSavedModal();
    await waitFor(() => {
      expect(usePromptStore.getState().detailActions).not.toBeNull();
    });
    await act(async () => {
      await usePromptStore.getState().detailActions?.copy();
    });
    expect(writeText).toHaveBeenCalled();
    expect(incrementUsage).toHaveBeenCalledWith("prompt-1");
    expect(writeText.mock.invocationCallOrder[0]).toBeLessThan(
      incrementUsage.mock.invocationCallOrder[0],
    );
    expect(useToastStore.getState().toasts[0]?.message).toBe("Copied Saved title");
  });

  it("copyFilled does not increment a create draft", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    stubClipboard(writeText);
    const incrementUsage = vi.fn(async (id: string) => ({ id, usageCount: 1 }));
    usePromptStore.setState({
      api: { ...usePromptStore.getState().api, incrementUsage },
    });
    renderCreateModal();
    fillCreateDraft();
    await waitFor(() => {
      expect(usePromptStore.getState().detailActions).not.toBeNull();
    });
    await act(async () => {
      await usePromptStore.getState().detailActions?.copy();
    });
    expect(writeText).toHaveBeenCalled();
    expect(incrementUsage).not.toHaveBeenCalled();
  });

  it("copyFilled does not increment after a clipboard failure", async () => {
    const writeText = vi.fn().mockRejectedValue(new Error("denied"));
    stubClipboard(writeText);
    const incrementUsage = vi.fn(async (id: string) => ({ id, usageCount: 1 }));
    const copyPrompt = vi.fn(async () => ({
      systemPrompt: null,
      userPrompt: "Saved body",
      messages: [],
      unexpanded: [],
    }));
    usePromptStore.setState({
      api: {
        ...usePromptStore.getState().api,
        copyPrompt,
        incrementUsage,
      },
    });
    renderSavedModal();
    await waitFor(() => {
      expect(usePromptStore.getState().detailActions).not.toBeNull();
    });
    await act(async () => {
      await usePromptStore.getState().detailActions?.copy();
    });
    expect(incrementUsage).not.toHaveBeenCalled();
    expect(useToastStore.getState().toasts[0]?.tone).toBe("danger");
  });

  it("copyFilled does not write or increment when locked", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    stubClipboard(writeText);
    const incrementUsage = vi.fn(async (id: string) => ({ id, usageCount: 1 }));
    usePromptStore.setState({
      api: { ...usePromptStore.getState().api, incrementUsage },
    });
    renderSavedModal({ ...savedPrompt(), isLocked: true });
    await waitFor(() => {
      expect(usePromptStore.getState().detailActions).not.toBeNull();
    });
    await act(async () => {
      await usePromptStore.getState().detailActions?.copy();
    });
    expect(writeText).not.toHaveBeenCalled();
    expect(incrementUsage).not.toHaveBeenCalled();
  });

  it("does not clamp the content tab to a reading column", () => {
    expect(modalSrc).not.toContain("max-w-[68ch]");
    expect(modalSrc).toContain("prompt-editor__workspace");
    expect(modalSrc).toContain("prompt-editor__body-pane");
    expect(modalSrc).toContain("prompt-editor__meta-pane");
  });

  it("scopes workspace padding so PromptEditor keeps stacked spacing", () => {
    const globalsCss = readFileSync("src/styles/globals.css", "utf8");
    expect(globalsCss).toContain(
      ".prompt-editor__workspace .prompt-editor__identity",
    );
    expect(globalsCss).toContain(
      ".prompt-editor__workspace .prompt-editor__organization-section",
    );
    expect(globalsCss).toContain(".prompt-editor__workspace .prompt-editor__media");
    expect(globalsCss).not.toMatch(/(?:^|\n)\.prompt-editor__identity\s*\{/);
    expect(globalsCss).not.toMatch(
      /(?:^|\n)\.prompt-editor__organization-section\s*\{/,
    );
    expect(globalsCss).not.toMatch(/(?:^|\n)\.prompt-editor__media\s*\{/);
  });

  it("keeps prompt content in the body pane and metadata in the rail", () => {
    renderSavedModal();
    const body = document.querySelector(".prompt-editor__body-pane");
    const meta = document.querySelector(".prompt-editor__meta-pane");
    expect(body).toBeTruthy();
    expect(meta).toBeTruthy();
    expect(
      body?.contains(screen.getByRole("heading", { name: "Prompt content" })),
    ).toBe(true);
    expect(
      meta?.contains(screen.getByRole("heading", { name: "Basics" })),
    ).toBe(true);
    expect(
      meta?.contains(screen.getByRole("heading", { name: "Organization" })),
    ).toBe(true);
    expect(
      meta?.contains(
        screen.getByRole("heading", { name: "Supporting details" }),
      ),
    ).toBe(true);
  });
});

function renderCreateModal(
  overrides: {
    onClose?: PromptDetailModalProps["onClose"];
    onCreate?: PromptDetailModalProps["onCreate"];
  } = {},
) {
  const onClose = overrides.onClose ?? vi.fn();
  const onCreate = overrides.onCreate ?? vi.fn(async () => ({ id: "new" }));
  render(
    <PromptDetailModal
      open
      creating
      prompt={null}
      prompts={[]}
      versions={[]}
      folders={[]}
      promptTypeDefinitions={[]}
      knownTags={[]}
      onClose={onClose}
      onCreate={onCreate}
      onSave={vi.fn()}
      onCreateFolder={vi.fn(async () => null)}
      onCreatePromptType={vi.fn(async () => null)}
      onToggleFavorite={vi.fn()}
      onTogglePin={vi.fn()}
      onDuplicate={vi.fn()}
      onDelete={vi.fn()}
      onCreateVersion={vi.fn()}
      onRollback={vi.fn()}
    />,
  );
  return { onClose, onCreate };
}

function fillCreateDraft(title = "New title", body = "New body") {
  fireEvent.change(screen.getByLabelText("Title"), { target: { value: title } });
  fireEvent.change(screen.getByLabelText("Content for message 1"), {
    target: { value: body },
  });
}

function renderSavedModal(prompt: Prompt = savedPrompt(), onSave: PromptDetailModalProps["onSave"] = async () => prompt) {
  render(
    <PromptDetailModal
      open
      creating={false}
      prompt={prompt}
      prompts={[prompt]}
      versions={[]}
      folders={[]}
      promptTypeDefinitions={[]}
      knownTags={[]}
      onClose={vi.fn()}
      onCreate={vi.fn()}
      onSave={onSave}
      onCreateFolder={vi.fn(async () => null)}
      onCreatePromptType={vi.fn(async () => null)}
      onToggleFavorite={vi.fn()}
      onTogglePin={vi.fn()}
      onDuplicate={vi.fn()}
      onDelete={vi.fn()}
      onCreateVersion={vi.fn()}
      onRollback={vi.fn()}
    />,
  );
}

function stubClipboard(writeText: ReturnType<typeof vi.fn>) {
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText },
  });
}
