import { useTranslation } from "react-i18next";
import { useSystemStore } from "../systemStore";
import { Button, Modal } from "../../../components/ui";

/**
 * The close-confirmation dialog shown when the close action is `ask` and a
 * window-close is attempted (Req 20.4). The Window_Manager emits
 * `window:close-requested` and keeps the application running; this dialog lets
 * the user keep running, hide to the tray, or exit via `window.quit`. It
 * renders nothing until a close is requested.
 */
export function CloseDialog() {
  const { t } = useTranslation();
  const open = useSystemStore((s) => s.closeDialogOpen);
  const dismiss = useSystemStore((s) => s.dismissCloseDialog);
  const hideToTray = useSystemStore((s) => s.hideToTray);
  const confirm = useSystemStore((s) => s.confirmClose);
  return (
    <Modal
      open={open}
      title={t("systemView.close.title")}
      onClose={dismiss}
      dismissOnBackdrop={false}
      scrimClassName="z-50"
      className="max-w-sm p-5"
    >
      <h2 className="text-title font-semibold">{t("systemView.close.title")}</h2>
      <p className="mt-2 text-body text-muted-foreground">{t("systemView.close.message")}</p>
      <div className="mt-5 flex flex-wrap justify-end gap-2">
        <Button size="lg" onClick={dismiss}>{t("systemView.close.cancel")}</Button>
        <Button size="lg" onClick={() => void hideToTray()}>{t("systemView.close.minimize")}</Button>
        <Button size="lg" variant="danger" onClick={() => void confirm()}>{t("systemView.close.confirm")}</Button>
      </div>
    </Modal>
  );
}
