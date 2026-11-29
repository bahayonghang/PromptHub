// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
// @ts-expect-error - Vitest provides Node's file API; the frontend excludes Node types.
import { readFileSync } from "node:fs";
import { Button, IconButton, Input, Panel, Select, Switch, Tag, Textarea } from "./index";

beforeEach(() => {
  const style = document.createElement("style");
  style.id = "controls-style";
  style.textContent = readFileSync("src/styles/airy-controls.css", "utf8");
  document.head.appendChild(style);
  document.documentElement.dataset.themeFamily = "airy-glass";
});

afterEach(() => {
  cleanup();
  delete document.documentElement.dataset.themeFamily;
  document.head.querySelector("#controls-style")?.remove();
});

it("gives each form field its own boundary and keeps a checked switch distinguishable", () => {
  render(<>
    <Input aria-label="Title" />
    <Textarea aria-label="Body" />
    <Select aria-label="Sort" options={[]} />
    <Input type="checkbox" aria-label="Private" />
    <Switch label="Enabled" checked onChange={() => {}} />
    <Switch label="Off" checked={false} onChange={() => {}} />
  </>);
  const title = screen.getByRole("textbox", { name: "Title" });
  const body = screen.getByRole("textbox", { name: "Body" });
  const sort = screen.getByRole("combobox");
  for (const field of [title.parentElement!, body, sort.parentElement!]) {
    expect(getComputedStyle(field).borderRadius).toBe("var(--airy-radius-control)");
    expect(getComputedStyle(field).border).toBe("1px solid var(--airy-control-edge)");
    expect(getComputedStyle(field).background).toBe("rgba(0, 0, 0, 0)");
  }
  const check = screen.getByRole("checkbox");
  expect(getComputedStyle(check).borderRadius).toBe("var(--airy-radius-check)");
  expect(getComputedStyle(check.parentElement!).display).toBe("contents");
  expect(getComputedStyle(screen.getByRole("switch", { name: "Enabled" })).backgroundColor).toBe("var(--airy-input)");
  expect(getComputedStyle(screen.getByRole("switch", { name: "Off" })).background).toBe("rgba(0, 0, 0, 0)");
});

it("rounds shared buttons and tags only in Airy Glass and renders panels as wells", () => {
  render(
    <Panel>
      <Button>Save</Button>
      <IconButton label="Help" icon="?" />
      <Tag plain name="Folder" />
    </Panel>,
  );
  const controls = [...screen.getAllByRole("button"), screen.getByText("Folder").parentElement!];
  for (const control of controls) {
    expect(getComputedStyle(control).borderRadius).toBe("var(--airy-radius-pill)");
  }
  expect(controls[0].closest("section")?.classList.contains("airy-well")).toBe(true);
  document.documentElement.dataset.themeFamily = "claude";
  for (const control of controls) {
    expect(getComputedStyle(control).borderRadius).not.toBe("var(--airy-radius-pill)");
  }
});

it("never transitions the filter when an overlay gains a blur slot or the OS requests an opaque surface", () => {
  const { container } = render(<div className="airy-overlay airy-overlay--scroll" />);
  expect(getComputedStyle(container.firstElementChild!).transitionProperty).toBe("none");
});
