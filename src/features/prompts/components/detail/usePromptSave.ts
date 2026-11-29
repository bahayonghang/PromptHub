import { useCallback, useRef, useState } from "react";

/** A keyboard shortcut and the save button can submit the same draft. */
export function usePromptSave() {
  const pending = useRef(false);
  const [saving, setSaving] = useState(false);

  const saveOnce = useCallback(async <T,>(submit: () => Promise<T>) => {
    if (pending.current) return;
    pending.current = true;
    setSaving(true);
    try {
      return await submit();
    } finally {
      pending.current = false;
      setSaving(false);
    }
  }, []);

  return { saving, saveOnce };
}
