// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Modal } from "./Modal";
import { CloseDialog } from "../../features/system/components/CloseDialog";
import { useSystemStore } from "../../features/system/systemStore";
import i18n, { ensureBundle } from "../../runtime/i18n";

const initialSystem = useSystemStore.getState();

afterEach(() => {
  cleanup();
  useSystemStore.setState(initialSystem, true);
});

describe("Modal", () => {
  it("moves focus in, traps tab, and restores on close", async () => {
    await ensureBundle("en");
    await i18n.changeLanguage("en");
    const outside = document.createElement("button");
    outside.textContent = "Outside";
    document.body.appendChild(outside);
    outside.focus();
    const onClose = vi.fn();
    try {
      const { rerender } = render(
        <Modal open title="Dialog" onClose={onClose}>
          <button type="button">First</button>
          <button type="button">Last</button>
        </Modal>,
      );
      const first = await screen.findByRole("button", { name: "First" });
      await waitFor(() => expect(document.activeElement).toBe(first));

      fireEvent.keyDown(first, { key: "Tab", shiftKey: true });
      expect(document.activeElement).toBe(
        screen.getByRole("button", { name: "Last" }),
      );

      fireEvent.keyDown(screen.getByRole("button", { name: "Last" }), {
        key: "Tab",
      });
      expect(document.activeElement).toBe(first);

      rerender(
        <Modal open={false} title="Dialog" onClose={onClose}>
          <button type="button">First</button>
        </Modal>,
      );
      expect(document.activeElement).toBe(outside);
    } finally {
      outside.remove();
    }
  });

  it("Escape closes only the top stacked modal", async () => {
    const closeBottom = vi.fn();
    const closeTop = vi.fn();
    render(
      <>
        <Modal open title="Bottom" onClose={closeBottom}>
          <button type="button">Bottom button</button>
        </Modal>
        <Modal open title="Top" onClose={closeTop}>
          <button type="button">Top button</button>
        </Modal>
      </>,
    );
    fireEvent.keyDown(screen.getByRole("button", { name: "Top button" }), {
      key: "Escape",
    });
    expect(closeTop).toHaveBeenCalledOnce();
    expect(closeBottom).not.toHaveBeenCalled();
  });

  it("keeps CloseDialog focusable while the overlay is open", async () => {
    await ensureBundle("en");
    await i18n.changeLanguage("en");
    useSystemStore.setState({
      closeDialogOpen: true,
      confirmClose: vi.fn(),
      dismissCloseDialog: vi.fn(),
    });
    render(
      <div>
        <div id="app-content">
          <button type="button">App</button>
        </div>
        <CloseDialog />
        <Modal open title="Overlay" onClose={vi.fn()}>
          <button type="button">Inside</button>
        </Modal>
      </div>,
    );
    const region = document.getElementById("app-content");
    expect(region?.getAttribute("aria-hidden")).toBe("true");
    const cancel = screen.getByRole("button", { name: "Keep running" });
    const confirm = screen.getByRole("button", { name: "Exit" });
    expect(cancel).toBeTruthy();
    expect(confirm).toBeTruthy();
    fireEvent.click(confirm);
    expect(useSystemStore.getState().confirmClose).toHaveBeenCalled();
  });

  it("contains keyboard focus in a window-close request and returns it to the detail action", async () => {
    await ensureBundle("en");
    await i18n.changeLanguage("en");
    const closeDetails = vi.fn();
    render(<>
      <Modal open title="Prompt details" onClose={closeDetails}>
        <button type="button">More actions</button>
      </Modal>
      <CloseDialog />
    </>);
    const detailsAction = screen.getByRole("button", { name: "More actions" });
    await waitFor(() => expect(document.activeElement).toBe(detailsAction));
    act(() => useSystemStore.setState({ closeDialogOpen: true }));
    const keep = screen.getByRole("button", { name: "Keep running" });
    const exit = screen.getByRole("button", { name: "Exit" });
    await waitFor(() => expect(document.activeElement).toBe(keep));
    fireEvent.keyDown(keep, { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(exit);
    fireEvent.keyDown(exit, { key: "Tab" });
    expect(document.activeElement).toBe(keep);
    fireEvent.keyDown(keep, { key: "Escape" });
    expect(screen.queryByRole("button", { name: "Keep running" })).toBeNull();
    expect(document.activeElement).toBe(detailsAction);
    expect(closeDetails).not.toHaveBeenCalled();
  });
});
