import { Plus } from "lucide-react";
import { useState } from "react";
import {
  formatEventDate,
  formatEventTime,
  hasJoinableMeeting,
  storageErrorCopy,
} from "../services/calendarFormat";
import type {
  CalendarEventView,
  CalendarProvider,
  CalendarSnapshot,
  LocalEventDraft,
} from "../services/types";
import { CalendarConnectSheet } from "./CalendarConnect";
import { CalendarEventEditor } from "./CalendarEventEditor";
import { JoinButton } from "./EventCard";
import { PressButton } from "./TopBar";

export type CalendarEditorState = {
  open: boolean;
  event: CalendarEventView | null;
};

export function CalendarView({
  snapshot,
  events,
  onAdd,
  onConnect,
  onEdit,
  onSave,
  onDelete,
  onToggleCalendar,
  onRefresh,
  onJoin,
  onCloseSheet,
  onImportStart,
  realMode = false,
  editor,
  onEditorChange,
}: {
  snapshot: CalendarSnapshot | null;
  events: CalendarEventView[];
  onAdd: () => void;
  onConnect?: (provider: CalendarProvider) => void;
  onEdit: (event: CalendarEventView) => void;
  onSave: (id: string | null, draft: LocalEventDraft) => Promise<void> | void;
  onDelete: (event: CalendarEventView) => Promise<void> | void;
  onToggleCalendar: (accountId: string, calendarId: string, visible: boolean) => void;
  onRefresh: () => void;
  onJoin: (event: CalendarEventView) => void;
  onCloseSheet?: () => void;
  onImportStart?: () => void;
  realMode?: boolean;
  /** Optional controlled editor; Home opens it from the Events card. */
  editor?: CalendarEditorState;
  onEditorChange?: (next: CalendarEditorState) => void;
}) {
  const [connectOpen, setConnectOpen] = useState(false);
  const [localEditor, setLocalEditor] = useState<CalendarEditorState>({
    open: false,
    event: null,
  });
  const currentEditor = onEditorChange ? (editor ?? { open: false, event: null }) : localEditor;
  const setEditor = (next: CalendarEditorState) => {
    if (onEditorChange) onEditorChange(next);
    else setLocalEditor(next);
  };
  const accounts = snapshot?.accounts ?? [];
  const errors = snapshot?.storageErrors ?? [];
  const hasAccounts = accounts.length > 0;

  const closeSheet = () => {
    setConnectOpen(false);
    onCloseSheet?.();
  };

  const openAdd = () => {
    onAdd();
    setEditor({ open: true, event: null });
  };

  const openEdit = (event: CalendarEventView) => {
    if (!event.isEditable) return;
    onEdit(event);
    setEditor({ open: true, event });
  };

  return (
    <div className="relative h-[178px] overflow-hidden">
      {!hasAccounts ? (
        <div className="flex h-full flex-col items-center justify-center rounded-[14px] bg-[#121212] text-center">
          <p className="text-[13px] font-semibold text-white">Connect your calendar</p>
          <p className="mt-1 text-[11px] text-white/40">See today’s schedule and meeting links.</p>
          <PressButton
            onClick={() => setConnectOpen(true)}
            className="mt-3 h-8 rounded-full bg-white px-4 text-[11px] font-semibold text-black hover:bg-white/85"
          >
            Connect calendar
          </PressButton>
        </div>
      ) : (
        <>
          <div className="mb-2 flex h-8 items-center justify-between">
            <div>
              <p className="text-[11px] font-bold tracking-[.04em] text-[#ff453a]">
                {formatEventDate(Date.now())}
              </p>
              <p className="text-[13px] font-semibold text-white">Today</p>
            </div>
            <PressButton
              onClick={openAdd}
              className="flex h-6 items-center gap-1 rounded-full bg-[#1c1c1c] px-2 text-[11px] text-white/65 hover:bg-white/15 hover:text-white"
            >
              <Plus className="h-3 w-3" /> Add
            </PressButton>
          </div>
          {errors.map((error) => (
            <div
              key={`${error.code}-${error.fileName}`}
              className="mb-1.5 flex h-8 shrink-0 items-center justify-between rounded-lg bg-[#121212] px-2.5"
            >
              <span className="truncate text-[11px] text-[#ff453a]">
                {storageErrorCopy(error)}
              </span>
              <button
                onClick={onRefresh}
                className="text-[11px] text-white/70 hover:text-white"
              >
                Retry
              </button>
            </div>
          ))}
          <div data-calendar-body className="flex h-[138px] flex-col overflow-hidden">
            {events.length === 0 ? (
              <div
                className={`grid place-items-center rounded-[14px] bg-[#121212] text-[12px] text-white/40 ${
                  errors.length ? "min-h-0 flex-1" : "h-[126px]"
                }`}
              >
                No events today
              </div>
            ) : (
              <div className="notch-scroll min-h-0 flex-1 space-y-1.5 overflow-y-auto pr-1">
                {events.map((event) => {
                  const editable = event.isEditable;
                  return (
                    <div
                      key={event.id}
                      role={editable ? "button" : undefined}
                      tabIndex={editable ? 0 : undefined}
                      aria-label={editable ? `Edit ${event.title}` : undefined}
                      onClick={editable ? () => openEdit(event) : undefined}
                      onKeyDown={
                        editable
                          ? (key) => {
                              if (key.key === "Enter" || key.key === " ") {
                                key.preventDefault();
                                openEdit(event);
                              }
                            }
                          : undefined
                      }
                      className={`flex h-[42px] w-full items-center rounded-xl border border-[#1f1f1f] bg-[#121212] px-2.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-white/70 ${
                        editable ? "hover:border-white/20" : ""
                      }`}
                    >
                      <span
                        className="mr-2.5 h-6 w-[3px] shrink-0 rounded-full"
                        style={{ backgroundColor: event.color }}
                      />
                      <span
                        className="w-[52px] shrink-0 text-[11px] tabular-nums text-white/40"
                        title={formatEventTime(event)}
                      >
                        {event.time}
                      </span>
                      <div className="min-w-0 flex-1">
                        <p className="truncate text-[11px] font-medium text-white">{event.title}</p>
                        <p className="truncate text-[11px] text-white/40">
                          {event.live ? "Live · " : ""}
                          {event.detail}
                        </p>
                      </div>
                      {hasJoinableMeeting(event) && (
                        <span
                          onClick={(click) => click.stopPropagation()}
                          onKeyDown={(key) => key.stopPropagation()}
                        >
                          <JoinButton
                            live={event.live}
                            provider={event.meetingProvider}
                            compact
                            onClick={() => onJoin(event)}
                          />
                        </span>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </>
      )}
      <CalendarConnectSheet
        open={connectOpen}
        accountCount={accounts.length}
        onClose={closeSheet}
        onConnected={(provider) => {
          onConnect?.(provider);
          closeSheet();
        }}
        onImportStart={onImportStart}
        realMode={realMode}
      />
      <CalendarEventEditor
        open={currentEditor.open}
        event={currentEditor.event}
        onClose={() => setEditor({ open: false, event: null })}
        onSave={(id, draft) => onSave(id, draft)}
        onDelete={(event) => onDelete(event)}
      />
    </div>
  );
}
