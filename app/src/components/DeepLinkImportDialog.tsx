// The confirmation a `clash://install-config?url=...` link opens: it reuses the
// profiles page's import dialog, prefilled with the link's URL, and only calls
// `importProfile` after the user confirms.
import { effect, signal } from "nsh";
import { Native } from "clash-verge-native";
import { deepLinkImport } from "../deep-link";
import { bumpProfileSummary } from "../profile-summary";
import { ImportDialog } from "./ImportDialog";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function DeepLinkImportDialog() {
  const url = signal("");
  const error = signal<string | null>(null);
  const busy = signal(false);

  effect(() => {
    const link = deepLinkImport();
    if (link) {
      url.set(link.url);
      error.set(null);
    }
  });

  const close = () => {
    if (busy()) return;
    deepLinkImport.set(null);
    error.set(null);
  };

  const submit = async () => {
    const target = url().trim();
    if (!target || busy()) return;
    busy.set(true);
    error.set(null);
    try {
      await Native.importProfile(target, deepLinkImport()?.name ?? undefined);
      deepLinkImport.set(null);
      url.set("");
      bumpProfileSummary();
    } catch (failure) {
      error.set(errorMessage(failure));
    } finally {
      busy.set(false);
    }
  };

  return (
    <ImportDialog
      idPrefix="deep-link-import"
      open={() => deepLinkImport() !== null}
      url={url}
      busy={busy}
      error={error}
      onOpenChange={(open) => {
        if (!open) close();
      }}
      onUrlChange={(value) => {
        url.set(value);
        error.set(null);
      }}
      onSubmit={() => void submit()}
    />
  );
}
