// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { Modal } from "./Modal";
import { ToastHost } from "../../features/notifications/ToastHost";
import { useToastStore } from "../../features/notifications/toastStore";
import { CloseDialog } from "../../features/system/components/CloseDialog";
import { useSystemStore } from "../../features/system/systemStore";

afterEach(() => {
  cleanup();
  useToastStore.setState({ toasts: [] });
  useSystemStore.setState({ closeDialogOpen: false });
  delete document.documentElement.dataset.themeFamily;
  vi.restoreAllMocks();
});

function dimensions(element: Element, x: number, height: number, contentHeight: number) {
  vi.spyOn(element, "getBoundingClientRect").mockReturnValue(new DOMRect(x, 0, 100, height));
  Object.defineProperties(element, {
    clientHeight: { configurable: true, value: height },
    scrollHeight: { configurable: true, value: contentHeight },
  });
}

it("blurs only over an intersecting scrollport behind the dialog, and updates on resize and theme switch", async () => {
  document.documentElement.dataset.themeFamily = "airy-glass";
  render(<>
    <main className="overflow-y-auto" style={{ overflowY: "auto" }}>Library</main>
    <Modal open title="Details" onClose={() => {}}>
      <div className="overflow-y-auto" style={{ overflowY: "auto" }}>Versions</div>
    </Modal>
  </>);
  const dialog = screen.getByRole("dialog");
  const library = screen.getByText("Library");
  dimensions(dialog, 0, 80, 80);
  dimensions(screen.getByText("Versions"), 0, 70, 200);
  dimensions(library, 0, 80, 80);
  expect(dialog.classList.contains("airy-overlay")).toBe(true);
  expect(dialog.classList.contains("airy-overlay--scroll")).toBe(false);
  dimensions(library, 0, 80, 200);
  fireEvent(window, new Event("resize"));
  await waitFor(() => expect(dialog.classList.contains("airy-overlay--scroll")).toBe(true));
  dimensions(library, 200, 80, 200);
  fireEvent(window, new Event("resize"));
  await waitFor(() => expect(dialog.classList.contains("airy-overlay--scroll")).toBe(false));
  dimensions(library, 0, 80, 200);
  fireEvent(window, new Event("resize"));
  await waitFor(() => expect(dialog.classList.contains("airy-overlay--scroll")).toBe(true));
  document.documentElement.dataset.themeFamily = "catppuccin";
  await waitFor(() => expect(dialog.classList.contains("airy-overlay--scroll")).toBe(false));
});

it("blurs a nested menu over its own dialog's scrollport but never over a higher dialog", async () => {
  document.documentElement.dataset.themeFamily = "airy-glass";
  render(<>
    <Modal open title="Prompt" onClose={() => {}}>
      <div><div role="menu" className="airy-overlay" style={{ position: "absolute", zIndex: 100 }}>More actions</div></div>
      <div className="overflow-y-auto" style={{ overflowY: "auto" }}>Metadata</div>
    </Modal>
    <Modal open title="Confirmation" onClose={() => {}}>
      <div className="overflow-y-auto" style={{ overflowY: "auto" }}>Confirmation options</div>
    </Modal>
  </>);
  const [detail, confirmation] = screen.getAllByRole("dialog");
  detail.parentElement!.style.zIndex = "40";
  confirmation.parentElement!.style.zIndex = "50";
  const menu = screen.getByRole("menu");
  for (const layer of [detail, menu, confirmation]) dimensions(layer, 0, 70, 70);
  const metadata = screen.getByText("Metadata");
  const options = screen.getByText("Confirmation options");
  dimensions(metadata, 0, 70, 210);
  dimensions(options, 0, 70, 210);
  fireEvent(window, new Event("resize"));
  await waitFor(() => expect(menu.classList.contains("airy-overlay--scroll")).toBe(true));
  expect(detail.classList.contains("airy-overlay--scroll")).toBe(false);
  dimensions(metadata, 0, 70, 70);
  fireEvent(window, new Event("resize"));
  await waitFor(() => expect(menu.classList.contains("airy-overlay--scroll")).toBe(false));
});

it("shares six blur slots across dialogs, the window-close sheet and every individual toast", async () => {
  document.documentElement.dataset.themeFamily = "airy-glass";
  useSystemStore.setState({ closeDialogOpen: true });
  useToastStore.setState({ toasts: Array.from({ length: 5 }, (_, index) => ({
    id: String(index), message: String(index), tone: "info",
  })) });
  render(<>
    <main className="overflow-y-auto" style={{ overflowY: "auto" }}>Library</main>
    <Modal open title="Prompt" onClose={() => {}}>Body</Modal>
    <Modal open title="Confirmation" onClose={() => {}}>Confirm</Modal>
    <CloseDialog />
    <ToastHost />
  </>);
  dimensions(screen.getByText("Library"), 0, 100, 600);
  const layers = document.querySelectorAll(".airy-overlay");
  expect(layers).toHaveLength(8);
  for (const layer of layers) dimensions(layer, 10, 60, 60);
  fireEvent(window, new Event("resize"));
  await waitFor(() => expect(document.querySelectorAll(".airy-overlay--scroll")).toHaveLength(6));
  expect(screen.getByRole("status").querySelectorAll(".airy-overlay")).toHaveLength(5);
});
