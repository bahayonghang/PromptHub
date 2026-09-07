// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useEffect, useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n, { ensureBundle } from "../../../runtime/i18n";
import {
  draftsFromTestCases,
  parseCaseInputs,
  testCasesFromDrafts,
  type EditableTestCaseDraft,
} from "../EvaluationWorkbench";
import type { TestCaseInput, TestSetInput } from "../types";
import panelSrc from "./MatrixSetupPanel.tsx?raw";
import {
  MatrixSetupPanel,
  type MatrixSetupPanelProps,
} from "./MatrixSetupPanel";

afterEach(cleanup);

beforeEach(async () => {
  await ensureBundle("en");
  await i18n.changeLanguage("en");
});

function unusedPanelProps(): Omit<
  MatrixSetupPanelProps,
  | "testSetName"
  | "onTestSetNameChange"
  | "testCases"
  | "onAddCase"
  | "onUpdateCase"
  | "onRemoveCase"
  | "onSaveTestSet"
> {
  return {
    versions: [],
    profiles: [],
    testSets: [],
    evaluators: [],
    testSetId: "",
    onTestSetIdChange: () => {},
    testSetJson: "",
    onTestSetJsonChange: () => {},
    onImportTestSet: () => {},
    onExportTestSet: () => {},
    selectedEvaluators: [],
    onToggleEvaluator: () => {},
    evaluatorDraft: { name: "", kind: "exact", config: {} },
    onEvaluatorDraftChange: () => {},
    evaluatorConfigJson: "{}",
    onEvaluatorConfigJsonChange: () => {},
    evaluatorConfigValid: true,
    onCreateEvaluator: () => {},
    selectedRevisions: [],
    onToggleRevision: () => {},
    selectedProfiles: [],
    onToggleProfile: () => {},
    onRunMatrix: () => {},
    onCancelMatrix: () => {},
    matrixRunning: false,
    progress: null,
  };
}

function draft(name: string, inputsJson = "{}"): EditableTestCaseDraft {
  return { name, inputsJson, annotations: {} };
}

function MatrixSetupOwner({
  saveTestSet,
  initialDrafts = [],
  loadedCases,
}: {
  saveTestSet: (input: TestSetInput) => void;
  initialDrafts?: EditableTestCaseDraft[];
  loadedCases?: TestCaseInput[];
}) {
  const [testSetName, setTestSetName] = useState("Suite");
  const [drafts, setDrafts] = useState<EditableTestCaseDraft[]>(() =>
    loadedCases != null ? draftsFromTestCases(loadedCases) : initialDrafts,
  );

  useEffect(() => {
    if (loadedCases == null) return;
    setDrafts(draftsFromTestCases(loadedCases));
  }, [loadedCases]);

  return (
    <MatrixSetupPanel
      {...unusedPanelProps()}
      testSetName={testSetName}
      onTestSetNameChange={setTestSetName}
      testCases={drafts.map((item) => ({
        name: item.name,
        inputsJson: item.inputsJson,
        inputsValid: parseCaseInputs(item.inputsJson) != null,
      }))}
      onAddCase={() =>
        setDrafts((cases) => [
          ...cases,
          ...draftsFromTestCases([
            { name: `Case ${cases.length + 1}`, inputs: {}, annotations: {} },
          ]),
        ])
      }
      onUpdateCase={(index, next) =>
        setDrafts((cases) =>
          cases.map((item, position) =>
            position === index ? { ...item, name: next.name, inputsJson: next.inputsJson } : item,
          ),
        )
      }
      onRemoveCase={(index) =>
        setDrafts((cases) => cases.filter((_, position) => position !== index))
      }
      onSaveTestSet={() => {
        const cases = testCasesFromDrafts(drafts);
        if (cases == null) return;
        saveTestSet({ name: testSetName, cases });
      }}
    />
  );
}

function inputsField(index = 0): HTMLInputElement {
  return screen.getAllByLabelText("Case inputs JSON")[index] as HTMLInputElement;
}

function saveButton(): HTMLButtonElement {
  return screen.getByRole("button", { name: "Save" }) as HTMLButtonElement;
}

describe("MatrixSetupPanel case input drafts", () => {
  it("keeps the Runtime Bridge boundary and does not parse JSON on each keystroke", () => {
    expect(panelSrc).not.toContain("@tauri-apps/api");
    expect(panelSrc).not.toContain("JSON.parse");
  });

  it("types incomplete JSON, keeps the raw text, then saves string-valued inputs", () => {
    const saveTestSet = vi.fn();
    render(
      <MatrixSetupOwner
        saveTestSet={saveTestSet}
        initialDrafts={[draft("Alpha")]}
      />,
    );
    const field = inputsField();
    const steps = [
      "{",
      '{"}',
      '{"topic"',
      '{"topic":',
      '{"topic":"alpha","count":',
      '{"topic":"alpha","count":3}',
    ];
    for (const raw of steps) {
      fireEvent.change(field, { target: { value: raw } });
      expect(field.value).toBe(raw);
    }
    expect(field.getAttribute("aria-invalid")).toBeNull();
    expect(saveButton().disabled).toBe(false);
    fireEvent.click(saveButton());
    expect(saveTestSet).toHaveBeenCalledOnce();
    expect(saveTestSet.mock.calls[0][0]).toEqual({
      name: "Suite",
      cases: [
        {
          name: "Alpha",
          inputs: { topic: "alpha", count: "3" },
          annotations: {},
        },
      ],
    });
  });

  it("does not save invalid JSON, arrays, null, or non-objects", () => {
    const saveTestSet = vi.fn();
    render(
      <MatrixSetupOwner
        saveTestSet={saveTestSet}
        initialDrafts={[draft("Alpha")]}
      />,
    );
    const field = inputsField();
    for (const raw of ["{", "[]", "null", '"x"', "4"]) {
      fireEvent.change(field, { target: { value: raw } });
      expect(field.value).toBe(raw);
      expect(field.getAttribute("aria-invalid")).toBe("true");
      expect(screen.getByRole("alert").textContent).toBe(
        "Case inputs must be a JSON object.",
      );
      expect(saveButton().disabled).toBe(true);
      fireEvent.click(saveButton());
      expect(saveTestSet).not.toHaveBeenCalled();
    }
  });

  it("keeps row drafts independent, allows save after a correction, and resets on replace", () => {
    const saveTestSet = vi.fn();
    const { rerender } = render(<MatrixSetupOwner saveTestSet={saveTestSet} />);
    fireEvent.click(screen.getByRole("button", { name: "Add test case" }));
    fireEvent.click(screen.getByRole("button", { name: "Add test case" }));
    const names = screen.getAllByLabelText("Case name") as HTMLInputElement[];
    expect(names.map((field) => field.value)).toEqual(["Case 1", "Case 2"]);

    fireEvent.change(inputsField(0), { target: { value: '{"a":"1"}' } });
    fireEvent.change(inputsField(1), { target: { value: '{"b":"2"}' } });
    fireEvent.click(screen.getAllByRole("button", { name: "Remove test case" })[0]);
    expect(screen.getAllByLabelText("Case name")).toHaveLength(1);
    expect(inputsField().value).toBe('{"b":"2"}');
    expect((screen.getByLabelText("Case name") as HTMLInputElement).value).toBe("Case 2");

    fireEvent.change(inputsField(), { target: { value: "{" } });
    expect(saveButton().disabled).toBe(true);
    expect(screen.getByRole("alert").textContent).toBe(
      "Case inputs must be a JSON object.",
    );
    fireEvent.click(saveButton());
    expect(saveTestSet).not.toHaveBeenCalled();

    fireEvent.change(inputsField(), { target: { value: '{"b":"2"}' } });
    expect(saveButton().disabled).toBe(false);
    fireEvent.click(saveButton());
    expect(saveTestSet).toHaveBeenCalledOnce();
    expect(saveTestSet.mock.calls[0][0]).toEqual({
      name: "Suite",
      cases: [{ name: "Case 2", inputs: { b: "2" }, annotations: {} }],
    });

    const replacement: TestCaseInput[] = [
      { name: "Loaded", inputs: { topic: "fresh" }, annotations: {} },
    ];
    rerender(
      <MatrixSetupOwner saveTestSet={saveTestSet} loadedCases={replacement} />,
    );
    expect((screen.getByLabelText("Case name") as HTMLInputElement).value).toBe("Loaded");
    expect(inputsField().value).toBe('{"topic":"fresh"}');
    expect(screen.queryByRole("alert")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Add test case" }));
    expect(inputsField(0).value).toBe('{"topic":"fresh"}');
    expect(inputsField(1).value).toBe("{}");
  });
});
