import { invoke } from "./bridge";

export type MeetingStatus = "recording" | "queued" | "processing" | "ready" | "failed";
export type StageStatus = "pending" | "running" | "done" | "failed" | "skipped";

export interface MeetingRow {
  id: string;
  title: string;
  started_at: number;
  ended_at: number | null;
  status: MeetingStatus;
  short_summary: string | null;
}

export interface Speaker {
  id: string;
  channel: number;
  label: number;
  name: string;
  named: boolean;
  clip_start_ms: number | null;
  clip_end_ms: number | null;
  /** A name heard for this speaker in the meeting ("Ayşe, sen..."), while unnamed. */
  suggested?: string | null;
}

export interface Task {
  id: string;
  text: string;
  done: boolean;
  assignee: string | null;
  /** Local date, YYYY-MM-DD. */
  due: string | null;
}

export interface MeetingDetail extends MeetingRow {
  source: "online" | "in_person";
  language: string | null;
  summary_md: string | null;
  scratchpad_md: string;
  transcript_status: StageStatus;
  speakers_status: StageStatus;
  summary_status: StageStatus;
  tasks_status: StageStatus;
  error: string | null;
  stt_provider: string | null;
  template_id: string | null;
  brain_source: string | null;
  speakers: Speaker[];
  tasks: Task[];
  tags: Tag[];
  /** Topics of a long meeting and where each starts; empty for a short one. */
  chapters: { title: string; start_ms: number }[];
}

export interface Segment {
  id: number;
  speaker_id: string | null;
  speaker_name: string;
  channel: number | null;
  start_ms: number;
  end_ms: number;
  text: string;
}

export interface Settings {
  language: string;
  summary_language: string;
  llm_mode: "api" | "subscription";
  mic_id: string | null;
  system_audio: boolean;
  detect_meetings: boolean;
  brain_vault: string | null;
  brain_folder: string;
  brain_auto: boolean;
}

export interface Vault {
  name: string;
  path: string;
  beyin: boolean;
}

export interface SetupStatus {
  deepgram_key: boolean;
  anthropic_key: boolean;
  llm_mode: string;
  /** Server only: the account's own keys (the *_key fields are true on the server's keys too). */
  deepgram_own?: boolean;
  anthropic_own?: boolean;
  /** Server only: this month's allowance when the account runs on the server's own keys. */
  usage?: { minutes: number; minutes_limit: number | null; chats: number; chats_limit: number | null } | null;
}

export interface Device {
  id: string;
  name: string;
  default: boolean;
}

export const api = {
  setupStatus: () => invoke<SetupStatus>("setup_status"),
  setApiKey: (provider: "deepgram" | "anthropic", key: string) => invoke<void>("set_api_key", { provider, key }),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  checkClaudeCli: () => invoke<string>("check_claude_cli"),
  mcpCommand: () => invoke<string>("mcp_command"),
  listMicrophones: () => invoke<Device[]>("list_microphones"),
  startRecording: (source: "online" | "in_person") => invoke<string>("start_recording", { source }),
  stopRecording: () => invoke<string | null>("stop_recording"),
  /** Desktop: a file dropped on the window, read by path (signed in, it is then uploaded like a recording). */
  importAudioPath: (path: string) => invoke<string>("import_audio_path", { path }),
  /** upload_pending: a stopped browser recording whose upload has not gone through yet. */
  recordingState: () => invoke<{ meeting_id: string; elapsed_ms: number; upload_pending?: boolean } | null>("recording_state"),
  discardRecording: () => invoke<void>("discard_recording"),
  showMainWindow: () => invoke<void>("show_main_window"),
  switchMicrophone: (micId: string) => invoke<void>("switch_microphone", { micId }),
  listMeetings: (query?: string, tagId?: string | null) =>
    invoke<MeetingRow[]>("list_meetings", { query: query || null, tagId: tagId ?? null }),
  listVaults: () => invoke<Vault[]>("list_vaults"),
  checkVault: (path: string) => invoke<Vault>("check_vault", { path }),
  addToBrain: (id: string) => invoke<string>("add_to_brain", { id }),
  listTemplates: () => invoke<Template[]>("list_templates"),
  saveTemplate: (template: Template) => invoke<string>("save_template", { template }),
  deleteTemplate: (id: string) => invoke<void>("delete_template", { id }),
  applyTemplate: (meetingId: string, templateId: string | null) => invoke<void>("apply_template", { meetingId, templateId }),
  listTags: () => invoke<Tag[]>("list_tags"),
  tagMeeting: (meetingId: string, name: string) => invoke<void>("tag_meeting", { meetingId, name }),
  untagMeeting: (meetingId: string, tagId: string) => invoke<void>("untag_meeting", { meetingId, tagId }),
  deleteTag: (tagId: string) => invoke<void>("delete_tag", { tagId }),
  // A server from before chapters sends none: the screens count on the list.
  getMeeting: (id: string) => invoke<MeetingDetail | null>("get_meeting", { id }).then((d) => d && { ...d, chapters: d.chapters ?? [] }),
  getTranscript: (id: string) => invoke<Segment[]>("get_transcript", { id }),
  getSpeakerClip: (speakerId: string) => invoke<ArrayBuffer>("get_speaker_clip", { speakerId }),
  /** Who a task is for; null or "" clears it. */
  // `meetingId` (optional): lets a task of a desktop meeting not yet uploaded be changed on the device.
  setTaskAssignee: (id: string, name: string | null, meetingId?: string) => invoke<void>("set_task_assignee", { id, name, meetingId }),
  nameSpeaker: (speakerId: string, name: string) => invoke<void>("name_speaker", { speakerId, name }),
  /** A line said by someone else; `speakerId` null: a new speaker. Returns the line's speaker. */
  setSegmentSpeaker: (meetingId: string, segmentId: number, speakerId: string | null) =>
    invoke<string>("set_segment_speaker", { meetingId, segmentId, speakerId }),
  listPeople: () => invoke<string[]>("list_people"),
  peopleOverview: () => invoke<PersonRow[]>("people_overview"),
  /** Meeting id → the matching bit of its transcript, for a search. */
  searchSnippets: (query: string) => invoke<Record<string, string>>("search_snippets", { query }),
  personMeetings: (name: string) => invoke<MeetingRow[]>("person_meetings", { name }),
  /** Returns the kept person's name as stored (a merge keeps the existing one). */
  renamePerson: (from: string, to: string) => invoke<string>("rename_person", { from, to }),
  updateMeeting: (id: string, field: "title" | "summary_md" | "scratchpad_md", value: string) =>
    invoke<void>("update_meeting", { id, field, value }),
  setTaskDone: (id: string, done: boolean, meetingId?: string) => invoke<void>("set_task_done", { id, done, meetingId }),
  addTask: (meetingId: string, text: string) => invoke<string>("add_task", { meetingId, text }),
  editTask: (id: string, text: string, meetingId?: string) => invoke<void>("edit_task", { id, text, meetingId }),
  setTaskDue: (id: string, due: string | null, meetingId?: string) => invoke<void>("set_task_due", { id, due, meetingId }),
  rerun: (id: string, stage?: string) => invoke<void>("rerun", { id, stage: stage ?? null }),
  deleteMeeting: (id: string) => invoke<void>("delete_meeting", { id }),
  /** Account only: the meeting's read-only link token, if shared. */
  getShare: (id: string) => invoke<string | null>("get_share", { id }),
  shareMeeting: (id: string, on: boolean) => invoke<string | null>("share_meeting", { id, on }),
  replaceInMeeting: (id: string, find: string, replace: string, addToVocabulary: boolean) =>
    invoke<number>("replace_in_meeting", { id, find, replace, addToVocabulary }),
  allTasks: (includeDone: boolean) => invoke<TaskWithMeeting[]>("all_tasks", { includeDone }),
  getVocabulary: () => invoke<string[]>("get_vocabulary"),
  setVocabulary: (term: string, present: boolean) => invoke<void>("set_vocabulary", { term, present }),
  chatSend: (chatId: string | null, meetingId: string | null, text: string, effort: "low" | "medium" | "high") =>
    invoke<string>("chat_send", { chatId, meetingId, text, effort }),
  listChats: (meetingId: string | null) => invoke<ChatRow[]>("list_chats", { meetingId }),
  getChat: (chatId: string) => invoke<ChatMessage[]>("get_chat", { chatId }),
};

export interface PersonRow {
  name: string;
  meetings: number;
  last_met: number | null;
  open_tasks: number;
}

export interface ChatRow {
  id: string;
  meeting_id: string | null;
  title: string;
  updated_at: number;
}

export interface ChatMessage {
  role: "user" | "assistant";
  text: string;
  created_at: number;
}

export function formatClock(ms: number) {
  const s = Math.floor(ms / 1000);
  const h = Math.floor(s / 3600);
  const mm = String(Math.floor((s % 3600) / 60)).padStart(2, "0");
  const ss = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
}

export function formatDate(ms: number) {
  return new Date(ms).toLocaleString("tr-TR", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
}

export interface TaskWithMeeting extends Task {
  meeting_id: string | null;
  meeting_title: string | null;
  meeting_started_at: number | null;
}

export interface Section {
  title: string;
  instructions: string;
}

export interface Template {
  id: string;
  title: string;
  context: string;
  sections: Section[];
  built_in: boolean;
}

export interface Tag {
  id: string;
  name: string;
  color: string;
  count: number;
}
