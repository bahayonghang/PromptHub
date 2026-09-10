import type { ReactElement } from "react";
import { useAppStore, type AppView } from "../../store/appStore";
import { Sidebar } from "./Sidebar";
import { PromptLibraryNav } from "../../features/prompts/components/PromptLibraryNav";
import { PromptsView } from "../views/PromptsView";
import { DashboardView } from "../views/DashboardView";
import { SettingsView } from "../views/SettingsView";
import { TitleBar } from "../../features/system/components/TitleBar";
import { CloseDialog } from "../../features/system/components/CloseDialog";
import { ToastHost } from "../../features/notifications/ToastHost";
import { CommandPalette } from "../../features/prompts/components/CommandPalette";
import { useGlobalShortcuts } from "../../shortcuts/useGlobalShortcuts";
import { usePaletteStore } from "../../features/prompts/paletteStore";

/** Maps each major view to the component rendered in the content region. */
const VIEW_COMPONENTS: Record<AppView, () => ReactElement> = {
  prompts: PromptsView,
  dashboard: DashboardView,
  settings: SettingsView,
};

/**
 * The application shell layout (Req 22.3): a custom title bar with native window
 * controls (Req 20.1, 20.2) above a navigation sidebar and a content area that
 * renders the active view.
 *
 * There is deliberately no shell-level header bar: it restated the view name
 * that the sidebar already highlights, and cost 56px of vertical space on every
 * screen. Each view now owns its heading (design plan §6.1). The flex layout with `min-h-0` / `min-w-0`
 * and an overflow-scrolled content region keeps every element visible and
 * operable without clipping or overlap across platforms (Req 23.6). The
 * close-confirmation dialog overlays the shell when an `ask`-action close is
 * requested (Req 20.4). The prompt-library rail (saved views, folders, tags) is
 * scoped to the Prompts view: on Dashboard and Settings it would sit as dead
 * weight with a stale saved-view highlight. Filter state lives in the prompt
 * store, so the rail re-mounts with the selection intact (task
 * 09-10-dashboard-stats).
 */
export function AppShell() {
  const activeView = useAppStore((state) => state.activeView);
  const ActiveView = VIEW_COMPONENTS[activeView];
  useGlobalShortcuts();

  return (
    <div className="flex h-full w-full flex-col overflow-hidden bg-background text-foreground">
      <TitleBar />
      <div id="app-content" className="flex min-h-0 flex-1 overflow-hidden">
        <Sidebar
          onOpenCommandPalette={() => usePaletteStore.getState().toggle()}
        >
          {activeView === "prompts" ? <PromptLibraryNav /> : null}
        </Sidebar>
        <div className="flex min-w-0 flex-1 flex-col">
          <main className="min-h-0 flex-1 overflow-auto">
            <ActiveView />
          </main>
        </div>
      </div>
      <CloseDialog />
      <CommandPalette />
      <ToastHost />
    </div>
  );
}
