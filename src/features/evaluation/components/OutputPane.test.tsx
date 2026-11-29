// @vitest-environment jsdom
import { render, screen, within } from "@testing-library/react";
import { expect, it } from "vitest";
import i18n, { ensureBundle } from "../../../runtime/i18n";
import { OutputPane } from "./OutputPane";

it("distinguishes the resolved input from the live model output", async () => {
  await ensureBundle("en");
  await i18n.changeLanguage("en");
  render(<OutputPane
    rendered={{ promptRevisionId: "r1", messages: [{ role: "user", content: "Summarize the release." }] }}
    streamedOutput="The report is ready."
    streaming
  />);
  const input = screen.getByRole("region", { name: i18n.t("evaluation.renderedInput") });
  const output = screen.getByRole("region", { name: i18n.t("evaluation.output") });
  expect(within(input).getByText("Summarize the release.").closest("pre")).toBeTruthy();
  expect(within(output).getByText("The report is ready.")).toBeTruthy();
  expect(output.getAttribute("aria-busy")).toBe("true");
});
