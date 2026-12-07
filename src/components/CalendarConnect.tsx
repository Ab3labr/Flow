import { Check, Eye, EyeOff, RefreshCw, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import {
  calendarReadService,
  calendarService,
  type CalendarProvider,
  type CalendarRuntimeInfo,
  type CalendarSyncStatus,
} from "../services";
import { PressButton } from "./TopBar";

const IMPORT_ERROR = "That .ics file could not be imported. Check the file and try again.";

export function CalendarAccountRow({
  accountId,
  calendar,
  label,
  status = "synced",
  providerIsLocal = false,
  onToggle,
  onDisconnect,
  onReconnect,
  onRemove,
}: {
  accountId: string;
  calendar: CalendarRuntimeInfo;
  label?: string | null;
  status?: CalendarSyncStatus;
  providerIsLocal?: boolean;
  onToggle: () => void;
  onDisconnect: () => void;
  onReconnect: () => void;
  onRemove?: () => void;
}) {
  return (
    <div className="rounded-xl bg-[#121212] px-2.5 py-2" data-account-id={accountId}>
      <div className="flex items-center gap-2">
        <span
          className="h-2.5 w-2.5 shrink-0 rounded-full"
          style={{ backgroundColor: calendar.color }}
        />
        <div className="min-w-0 flex-1">
          <p className="truncate text-[11px] font-medium text-white/80">
            {label || calendar.name}
          </p>
          <p
            className={`text-[11px] ${status === "error" ? "text-[#ff453a]" : "text-white/35"}`}
          >
            {status === "error"
              ? `Couldn't sync ${calendar.name.split(" ")[0]}. Reconnect`
              : status === "needsAuth"
                ? "Needs reconnect"
                : status === "connecting" || status === "syncing"
                  ? "Syncing…"
                  : "Synced just now"}
          </p>
        </div>
        <PressButton
          aria-label={calendar.visible ? "Hide calendar" : "Show calendar"}
          onClick={onToggle}
          className="grid h-6 w-6 place-items-center rounded-full text-white/40 hover:bg-white/[0.06] hover:text-white"
        >
          {calendar.visible ? <Eye className="h-3.5 w-3.5" /> : <EyeOff className="h-3.5 w-3.5" />}
        </PressButton>
        <PressButton
          aria-label="Refresh calendar"
          onClick={onReconnect}
          className="grid h-6 w-6 place-items-center rounded-full text-white/40 hover:bg-white/[0.06] hover:text-white"
        >
          <RefreshCw className="h-3.5 w-3.5" />
        </PressButton>
      </div>
      <div className="mt-1 flex justify-end gap-2">
        {status === "error" && (
          <button onClick={onReconnect} className="text-[11px] text-white/65 hover:text-white">
            Reconnect
          </button>
        )}
        {!providerIsLocal && (
          <button
            onClick={onDisconnect}
            className="text-[11px] text-white/35 hover:text-white/70"
          >
            Disconnect
          </button>
        )}
        {onRemove && (
          <button
            onClick={onRemove}
            className="text-[11px] text-[#ff453a] hover:text-[#ff6a60]"
          >
            Remove
          </button>
        )}
      </div>
    </div>
  );
}

export function CalendarConnectSheet({
  open,
  accountCount,
  onClose,
  onConnected,
  onImportStart,
  realMode = false,
}: {
  open: boolean;
  accountCount: number;
  onClose: () => void;
  onConnected: (provider: CalendarProvider) => void;
  onImportStart?: () => void;
  realMode?: boolean;
}) {
  const [provider, setProvider] = useState<CalendarProvider | null>(null);
  const [step, setStep] = useState<"providers" | "signin" | "connecting" | "connected">(
    "providers",
  );
  const [importing, setImporting] = useState(false);
  const [importError, setImportError] = useState<string | null>(null);
  const providerInfo = calendarService.getProviders().find((item) => item.id === provider);

  useEffect(() => {
    if (!open) {
      setProvider(null);
      setStep("providers");
      setImporting(false);
      setImportError(null);
    }
  }, [open]);

  const importIcs = async () => {
    if (importing) return;
    // The native picker takes the foreground, so a hover-opened panel would
    // otherwise close on pointer-leave before the result can be displayed.
    onImportStart?.();
    setImporting(true);
    setImportError(null);
    try {
      await calendarReadService.importLocalIcs();
    } catch {
      // Never surface error text: it can contain a local file path.
      setImportError(IMPORT_ERROR);
    } finally {
      setImporting(false);
    }
  };

  const connect = () => {
    if (!provider) return;
    setStep("connecting");
    window.setTimeout(() => {
      onConnected(provider);
      setStep("connected");
    }, 850);
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          initial={{ opacity: 0, y: 8, filter: "blur(5px)" }}
          animate={{ opacity: 1, y: 0, filter: "blur(0px)" }}
          exit={{ opacity: 0, y: 6, filter: "blur(5px)" }}
          className="absolute inset-0 z-30 rounded-[14px] border border-[#1f1f1f] bg-[#121212] p-3"
        >
          <div className="flex h-6 items-center justify-between">
            <p className="text-[13px] font-semibold text-white">Connect calendar</p>
            <PressButton
              onClick={onClose}
              className="grid h-6 w-6 place-items-center rounded-full text-white/45 hover:bg-white/[0.06] hover:text-white"
            >
              <X className="h-3.5 w-3.5" />
            </PressButton>
          </div>

          {realMode ? (
            <div className="flex min-h-[130px] flex-col items-center justify-center py-1 text-center">
              <span className="grid h-9 w-9 place-items-center rounded-full bg-[#1c1c1c] text-[13px] font-semibold text-white/70">
                L
              </span>
              <p className="mt-2 text-[12px] font-medium text-white">Local calendar</p>
              <p className="mt-1 text-[11px] text-white/40">
                Events stay on this PC. No account is needed.
              </p>
              <div className="mt-3 flex items-center gap-1.5">
                <PressButton
                  onClick={() => void importIcs()}
                  disabled={importing}
                  className="h-8 rounded-full bg-[#1c1c1c] px-4 text-[11px] text-white/70 hover:bg-white/15 disabled:opacity-60"
                >
                  {importing ? "Importing…" : "Import .ics file"}
                </PressButton>
                <PressButton
                  onClick={onClose}
                  className="h-8 rounded-full bg-white px-4 text-[11px] font-semibold text-black hover:bg-white/85"
                >
                  Done
                </PressButton>
              </div>
              {importError && (
                <p className="mt-1.5 max-w-[260px] text-[10px] text-[#ff453a]">{importError}</p>
              )}
            </div>
          ) : (
            <>
              {step === "providers" && (
                <div className="mt-1 space-y-0.5">
                  {calendarService.getProviders().map((item) => (
                    <button
                      key={item.id}
                      onClick={() => {
                        setProvider(item.id);
                        setStep("signin");
                      }}
                      className="flex h-7 w-full items-center gap-2 rounded-lg px-2 text-left text-[11px] text-white/70 hover:bg-white/[0.06] hover:text-white"
                    >
                      <span className="grid h-5 w-5 place-items-center rounded-full bg-[#1c1c1c] text-[11px] font-semibold text-white/60">
                        {item.id === "outlook"
                          ? "M"
                          : item.id === "icloud"
                            ? "A"
                            : item.id === "ics"
                              ? "I"
                              : "G"}
                      </span>
                      {item.label}
                    </button>
                  ))}
                </div>
              )}

              {step === "signin" && providerInfo && (
                <div className="flex h-[130px] flex-col items-center justify-center text-center">
                  <span className="grid h-9 w-9 place-items-center rounded-full bg-[#1c1c1c] text-[13px] font-semibold text-white/70">
                    {provider === "outlook"
                      ? "M"
                      : provider === "icloud"
                        ? "A"
                        : provider === "ics"
                          ? "I"
                          : "G"}
                  </span>
                  <p className="mt-2 text-[11px] text-white/45">{providerInfo.label}</p>
                  <PressButton
                    onClick={connect}
                    className="mt-3 h-8 rounded-full bg-white px-4 text-[11px] font-semibold text-black hover:bg-white/85"
                  >
                    {providerInfo.action}
                  </PressButton>
                </div>
              )}

              {step === "connecting" && (
                <div className="flex h-[130px] items-center justify-center gap-2 text-[12px] text-white/65">
                  <motion.span
                    className="h-3.5 w-3.5 rounded-full border-2 border-white/20 border-t-white"
                    animate={{ rotate: 360 }}
                    transition={{ duration: 0.8, repeat: Infinity, ease: "linear" }}
                  />
                  Connecting…
                </div>
              )}

              {step === "connected" && (
                <div className="flex h-[130px] flex-col items-center justify-center">
                  <span className="grid h-9 w-9 place-items-center rounded-full bg-white text-black">
                    <Check className="h-4 w-4" />
                  </span>
                  <p className="mt-2 text-[12px] font-medium text-white">Calendar connected</p>
                  <p className="text-[11px] text-white/40">{accountCount} accounts available</p>
                  <PressButton
                    onClick={onClose}
                    className="mt-3 h-7 rounded-full bg-[#1c1c1c] px-4 text-[11px] text-white/70 hover:bg-white/15"
                  >
                    Done
                  </PressButton>
                </div>
              )}
            </>
          )}
        </motion.div>
      )}
    </AnimatePresence>
  );
}
