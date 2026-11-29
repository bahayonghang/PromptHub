import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  ChevronLeftIcon,
  ChevronRightIcon,
  FileTextIcon,
} from "lucide-react";
import {
  selectSelectedPrompt,
  PROMPT_PAGE_SIZE,
  usePromptStore,
} from "./promptStore";
import { LibraryHeader } from "./components/LibraryHeader";
import { LibraryToolbar } from "./components/LibraryToolbar";
import { FilterChips } from "./components/FilterChips";
import { PromptList } from "./components/PromptList";
import { PromptGrid } from "./components/PromptGrid";
import { toLibraryItem } from "./libraryItem";
import { BatchToolbar } from "./components/BatchToolbar";
import { PromptDetailModal } from "./components/detail/PromptDetailModal";
import { useToastStore } from "../notifications/toastStore";


import { Button, EmptyState, IconButton, useConfirm } from "../../components/ui";
/**
 * The prompt-editing view (Req 22.3). Library chrome fills the workspace;
 * prompt detail opens in an overlay.
 */
export function PromptsView() {
  const { t } = useTranslation();

  const folders = usePromptStore((s) => s.folders);
  const prompts = usePromptStore((s) => s.prompts);
  const total = usePromptStore((s) => s.total);
  const offset = usePromptStore((s) => s.offset);
  const tags = usePromptStore((s) => s.tags);
  const promptTypeDefinitions = usePromptStore((s) => s.promptTypeDefinitions);
  const batchMode = usePromptStore((s) => s.batchMode);
  const viewMode = usePromptStore((s) => s.viewMode);
  const selectedPromptId = usePromptStore((s) => s.selectedPromptId);
  const detailOpen = usePromptStore((s) => s.detailOpen);
  const versions = usePromptStore((s) => s.versions);
  const loading = usePromptStore((s) => s.loading);
  const error = usePromptStore((s) => s.error);
  const selectedPrompt = usePromptStore(selectSelectedPrompt);
  const selectedPromptIds = usePromptStore((s) => s.selectedPromptIds);

  const load = usePromptStore((s) => s.load);
  const setBatchMode = usePromptStore((s) => s.setBatchMode);
  const resetLibraryFilters = usePromptStore((s) => s.resetLibraryFilters);
  const loadPreviousPage = usePromptStore((s) => s.loadPreviousPage);
  const loadNextPage = usePromptStore((s) => s.loadNextPage);
  const requestSelectPrompt = usePromptStore((s) => s.requestSelectPrompt);
  const closeDetail = usePromptStore((s) => s.closeDetail);
  const selectPrompt = usePromptStore((s) => s.selectPrompt);
  const createPrompt = usePromptStore((s) => s.createPrompt);
  const savePrompt = usePromptStore((s) => s.savePrompt);
  const deletePrompt = usePromptStore((s) => s.deletePrompt);
  const duplicatePrompt = usePromptStore((s) => s.duplicatePrompt);
  const togglePromptSelection = usePromptStore((s) => s.togglePromptSelection);
  const selectPage = usePromptStore((s) => s.selectPage);
  const clearPromptSelection = usePromptStore((s) => s.clearPromptSelection);
  const batchMove = usePromptStore((s) => s.batchMove);
  const batchTag = usePromptStore((s) => s.batchTag);
  const batchDelete = usePromptStore((s) => s.batchDelete);
  const createFolder = usePromptStore((s) => s.createFolder);
  const createPromptType = usePromptStore((s) => s.createPromptType);
  const createVersion = usePromptStore((s) => s.createVersion);
  const rollbackVersion = usePromptStore((s) => s.rollbackVersion);

  const [creating, setCreating] = useState(false);
  const registerCreatePromptAction = usePromptStore(
    (s) => s.registerCreatePromptAction,
  );

  const { confirm, confirmDialog } = useConfirm();

  useEffect(() => {
    void load();
  }, [load]);

  const startCreate = () => {
    void requestSelectPrompt(null).then((ok) => {
      if (!ok) return;
      setCreating(true);
    });
  };

  useEffect(() => {
    registerCreatePromptAction(startCreate);
    return () => registerCreatePromptAction(null);
  });

  const handleDeletePrompt = async (id: string) => {
    if (
      await confirm({
        title: t("promptsView.deletePromptTitle"),
        message: t("promptsView.deletePromptConfirm"),
        destructive: true,
      })
    ) {
      void deletePrompt(id);
      setCreating(false);
    }
  };

  const overlayOpen = creating || (detailOpen && selectedPrompt != null);
  const libraryItems = useMemo(
    () => prompts.map((prompt) => toLibraryItem(prompt, promptTypeDefinitions, t)),
    [prompts, promptTypeDefinitions, t],
  );
  const libraryScrollRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (libraryScrollRef.current) libraryScrollRef.current.scrollTop = 0;
  }, [viewMode]);

  useEffect(() => {
    if (selectedPromptId != null) setCreating(false);
  }, [selectedPromptId]);

  return (
    <div className="prompt-workspace relative flex h-full min-h-0 w-full overflow-hidden">
      <section
        aria-label={t("common.prompts")}
        className="flex min-w-0 w-full flex-1 flex-col"
      >
        <LibraryHeader onCreate={startCreate} />
        <LibraryToolbar />
        <FilterChips />
        {error && (
          <div
            role="alert"
            className="border-b border-destructive/40 bg-destructive/10 px-4 py-2 text-body text-destructive"
          >
            {error}
          </div>
        )}
        {batchMode && (
          <BatchToolbar
            selectedCount={selectedPromptIds.length}
            folders={folders}
            onSelectPage={selectPage}
            onClear={clearPromptSelection}
            onMove={(folderId) => void batchMove(folderId)}
            onTag={(selectedTags) => void batchTag(selectedTags)}
            onDelete={() => {
              void (async () => {
              if (
                await confirm({
                  title: t("promptsView.batch.deleteTitle"),
                  message: t("promptsView.batch.deleteConfirm"),
                  destructive: true,
                })
              ) {
                void batchDelete().then(() => {
                  useToastStore.getState().push({
                    message: t("promptsView.toast.batchDeleted"),
                    tone: "success",
                  });
                });
              }
              })();
            }}
            onExit={() => setBatchMode(false)}
          />
        )}
        <div ref={libraryScrollRef} className="min-h-0 flex-1 overflow-y-auto">
          {loading ? (
            viewMode === "grid" ? (
              <PromptGrid
                items={[]}
                loading
                selectedPromptId={null}
                selectedPromptIds={[]}
                batchMode={batchMode}
                onToggleSelection={togglePromptSelection}
                onToggleFavorite={(id, next) => void savePrompt(id, { isFavorite: next })}
                onSelect={(id) => {
                  void requestSelectPrompt(id);
                }}
              />
            ) : (
              <PromptList
                items={[]}
                loading
                selectedPromptId={null}
                selectedPromptIds={[]}
                batchMode={batchMode}
                onToggleSelection={togglePromptSelection}
                onToggleFavorite={(id, next) => void savePrompt(id, { isFavorite: next })}
                onSelect={(id) => {
                  void requestSelectPrompt(id);
                }}
              />
            )
          ) : prompts.length === 0 ? (
            <EmptyState
              icon={<FileTextIcon className="h-5 w-5" aria-hidden="true" />}
              title={t("promptsView.noPrompts")}
              description={t("promptsView.noPromptsHint")}
              action={
                <Button size="sm" onClick={() => void resetLibraryFilters()}>
                  {t("promptsView.chrome.clearAll")}
                </Button>
              }
            />
          ) : viewMode === "grid" ? (
            <PromptGrid
              items={libraryItems}
              selectedPromptId={selectedPromptId}
              selectedPromptIds={selectedPromptIds}
              batchMode={batchMode}
              onToggleSelection={togglePromptSelection}
              onToggleFavorite={(id, next) => void savePrompt(id, { isFavorite: next })}
              onSelect={(id) => {
                void requestSelectPrompt(id);
              }}
            />
          ) : (
            <PromptList
              items={libraryItems}
              selectedPromptId={selectedPromptId}
              selectedPromptIds={selectedPromptIds}
              batchMode={batchMode}
              onToggleSelection={togglePromptSelection}
              onToggleFavorite={(id, next) => void savePrompt(id, { isFavorite: next })}
              onSelect={(id) => {
                void requestSelectPrompt(id);
              }}
            />
          )}
        </div>
        <div className="library-footer flex h-10 shrink-0 items-center justify-between border-t border-border px-2">
          <span className="text-label tabular-nums text-muted-foreground">
            {t("promptsView.pagination.summary", {
              from: total === 0 ? 0 : offset + 1,
              to: Math.min(offset + prompts.length, total),
              total,
            })}
          </span>
          <div className="flex items-center gap-1">
            <IconButton
              label={t("promptsView.pagination.previous")}
              icon={<ChevronLeftIcon className="h-4 w-4" aria-hidden="true" />}
              disabled={loading || offset === 0}
              onClick={() => void loadPreviousPage()}
            />
            <IconButton
              label={t("promptsView.pagination.next")}
              icon={<ChevronRightIcon className="h-4 w-4" aria-hidden="true" />}
              disabled={loading || offset + PROMPT_PAGE_SIZE >= total}
              onClick={() => void loadNextPage()}
            />
          </div>
        </div>
      </section>

      <PromptDetailModal
        open={overlayOpen}
        creating={creating}
        prompt={creating ? null : selectedPrompt}
        prompts={prompts}
        versions={versions}
        folders={folders}
        promptTypeDefinitions={promptTypeDefinitions}
        knownTags={tags}
        onClose={() => {
          setCreating(false);
          closeDetail();
          void selectPrompt(null);
        }}
        onCreate={async (input) => {
          const created = await createPrompt(input);
          if (created) setCreating(false);
          return created;
        }}
        onSave={(id, patch) => savePrompt(id, patch)}
        onCreateFolder={createFolder}
        onCreatePromptType={createPromptType}
        onToggleFavorite={(id, next) => void savePrompt(id, { isFavorite: next })}
        onTogglePin={(id, next) => void savePrompt(id, { isPinned: next })}
        onDuplicate={(id) => void duplicatePrompt(id)}
        onDelete={(id) => void handleDeletePrompt(id)}
        onCreateVersion={(note) => void createVersion(note)}
        onRollback={(version) => {
          void (async () => {
            if (
              await confirm({
                title: t("promptsView.history.restoreTitle"),
                message: t("promptsView.history.restoreConfirm", { version }),
              })
            ) {
              void rollbackVersion(version);
            }
          })();
        }}
      />
      {confirmDialog}
    </div>
  );
}
