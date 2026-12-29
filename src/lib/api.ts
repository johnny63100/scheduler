// Typed wrappers around the Rust commands in src-tauri/src/commands.rs.
import { invoke } from '@tauri-apps/api/core';

/** Local date-time as `YYYY-MM-DDTHH:MM:SS` (no timezone). */
export type DateTime = string;
/** Local date as `YYYY-MM-DD`. */
export type DateStr = string;

export type Freq = 'daily' | 'weekly' | 'monthly' | 'yearly';

export interface Repeat {
  freq: Freq;
  interval: number;
  /** Weekly only: 0 = Sunday … 6 = Saturday. Empty = the first occurrence's weekday. */
  weekdays: number[];
  /** Last date an occurrence may start on. */
  until: DateStr | null;
  /** Total number of occurrences. */
  count: number | null;
}

/** For repeating events: change only this occurrence, or the whole series. */
/** What an uploaded image is for (see `Purpose` in src-tauri/src/images.rs). */
export type ImagePurpose = 'cover' | 'card' | 'header' | 'sticker';

export type Scope = 'one' | 'all';

export interface CalEvent {
  id: number;
  title: string;
  start: DateTime;
  /** Exclusive end for timed events; the last day (at 00:00) for all-day events. */
  end: DateTime;
  all_day: boolean;
  color: number;
  location: string;
  links: string[];
  memo: string;
  repeat: Repeat | null;
  /** Skipped occurrence dates of a series. */
  exdates: DateStr[];
  /** For an occurrence of a repeating event: the date it falls on. */
  occurrence: DateStr | null;
  /** Called off but kept on the calendar (shown struck through). */
  cancelled: boolean;
  /** Ids of the attached tags. */
  tags: number[];
  /** Remind this many minutes before the start; null for no reminder. */
  reminder: number | null;
}

/** A user-defined label for events, optionally grouped under a category. */
export interface Tag {
  id: number;
  name: string;
  color: number;
  /** Free-text group, e.g. "Work"; empty for none. */
  category: string;
}

/** Sent by the backend when an event's reminder time arrives. */
export interface Reminder {
  event: CalEvent;
  /** When the event starts (09:00 for all-day events). */
  starts_at: DateTime;
}

export interface DDay {
  id: number;
  title: string;
  date: DateStr;
  color: number;
  /** Cover image file name (see lib/images.ts), or null. */
  image: string | null;
  /** Counts toward the same month and day every year (birthdays, anniversaries). */
  yearly: boolean;
  /** For past dates, count the date itself as day 1 (D+1) instead of day 0. */
  count_from_one: boolean;
  /** Card shape on the D-Day page: landscape (`wide`) or portrait (`tall`). */
  shape: DDayShape;
  /** Place in the custom (dragged) order on the D-Day page; ties go by date. */
  position: number;
}

export type DDayShape = 'normal' | 'wide' | 'tall';

export interface TodoGroup {
  id: number;
  name: string;
  color: number;
}

export interface Todo {
  id: number;
  group_id: number | null;
  parent_id: number | null;
  title: string;
  notes: string;
  done: boolean;
  due: DateStr | null;
  /** Optional deadline time `HH:MM`, only used together with `due`. */
  due_time: string | null;
  created_at: number;
  completed_at: number | null;
  /** Set on today's copy of a routine. */
  routine_id?: number | null;
  /** `task`; `goal` (its sub-todos are the steps); `pin` (a line to keep in mind). */
  kind?: TodoKind;
}

export type TodoKind = 'task' | 'goal' | 'pin';

export interface Routine {
  id: number;
  title: string;
  group_id: number | null;
  /** Days it repeats on, 0 = Sunday … 6 = Saturday; empty means every day. */
  weekdays: number[];
  /** Paused habits are kept (with their record) but not shown for today. */
  active: boolean;
  created_at: number;
  /** 0xRRGGBB, or null for the group's color. */
  color: number | null;
  /** Times a day that count as done. */
  target: number;
  /** What one time is called ("glasses"); empty for a plain tick. */
  unit: string;
  position: number;
  /** What a tick also logs: '' or JSON {type:'water'} | {type:'routine',id} | {type:'exercise',kind,minutes}. */
  link: string;
}

export interface HabitLog {
  habit_id: number;
  day: DateStr;
  count: number;
}

export interface BookmarkFolder {
  id: number;
  name: string;
  parent_id: number | null;
  color: number;
}

export interface Bookmark {
  id: number;
  folder_id: number | null;
  title: string;
  url: string;
  /** Preset icon id, see lib/bookmarks.ts. */
  kind: string;
  note: string;
  created_at: number;
}

export type ExpenseKind = 'expense' | 'income';

export interface Expense {
  id: number;
  amount: number;
  /** Preset category id, see lib/expenses.svelte.ts. */
  category: string;
  date: DateStr;
  note: string;
  kind: ExpenseKind;
}

export type DiaryMood = '' | 'great' | 'good' | 'love' | 'okay' | 'tired' | 'sad' | 'angry';
export type DiaryLayout = 'classic' | 'photo' | 'simple';
export type DiaryPaper = 'lined' | 'grid' | 'dots' | 'plain';

export interface DiarySticker {
  id: string;
  image: string;
  /** Center as a fraction (0–1) of the open book. */
  x: number;
  y: number;
  /** Width as a fraction of the open book's width. */
  w: number;
  /** Rotation in degrees. */
  rot: number;
}

export interface DiaryEntry {
  date: DateStr;
  mood: DiaryMood;
  layout: DiaryLayout;
  paper: DiaryPaper;
  /** "Today in one line". */
  line: string;
  /** The writing, as HTML from the editor (keeps highlighter colors). */
  body: string;
  photo: string | null;
  stickers: DiarySticker[];
  updated_at: number;
}

export type CommissionStatus = 'inquiry' | 'queued' | 'working' | 'review' | 'done';

export interface CommissionPayment {
  /** In the currency chosen in the expense settings. */
  amount: number;
  date: DateStr;
}

export interface Commission {
  id: number;
  title: string;
  client_id: number | null;
  /** What kind of piece, e.g. "흉상", "SD"; free text. */
  kind: string;
  status: CommissionStatus;
  price: number;
  /** Money received so far (deposit, balance…), oldest first. */
  payments: CommissionPayment[];
  deadline: DateStr | null;
  /** Revisions done so far. */
  revisions: number;
  links: string[];
  /** Finished piece or reference image, see lib/images.ts. */
  image: string | null;
  memo: string;
  created_at: number;
  /** Set when moved to "done". */
  delivered: DateStr | null;
  /** Where it was taken (a commission site); empty for direct deals. */
  platform: string;
  /** How the platform fee is given: a percentage of the price or a fixed amount. */
  fee_kind: 'percent' | 'amount';
  fee: number;
}

export interface CommissionClient {
  id: number;
  name: string;
  /** How to reach them (an X handle, e-mail…); free text. */
  contact: string;
  memo: string;
}

/** A card purchase paid over `months` months: first on `bought`, then on the 26th of later months (see installments.rs). */
export interface Installment {
  id: string;
  name: string;
  total: number;
  months: number;
  category: string;
  bought: DateStr;
  /** Payments already recorded: "YYYY-MM" -> expense id. */
  posted?: Record<string, number>;
}

export type MealSlot = 'breakfast' | 'lunch' | 'dinner' | 'snack';

export interface Meal {
  id: number;
  date: DateStr;
  slot: MealSlot;
  name: string;
  kcal: number;
  /** false = planned (going to eat it), true = already eaten. */
  eaten: boolean;
  /** Carbohydrate, protein and fat in grams; null or missing when not entered. */
  carbs?: number | null;
  protein?: number | null;
  fat?: number | null;
}

export interface Workout {
  id: number;
  date: DateStr;
  /** Preset exercise id, see lib/health.svelte.ts. */
  kind: string;
  minutes: number;
  /** Calories burned: the estimate when it was saved, or the user's own number. */
  kcal: number;
  note: string;
  /** Set on workouts a ticked habit logged. */
  habit_id?: number | null;
}

/** Which TRPG list an entry belongs to. */
export type TrpgKind = 'rulebook' | 'scenario_book' | 'played' | 'wishlist';

export interface TrpgEntry {
  id: number;
  kind: TrpgKind;
  title: string;
  /** Scenario writer, or the book's author / publisher. */
  writer: string;
  /** Rule system, e.g. "CoC 7th". */
  system: string;
  links: string[];
  /** Cover image file name (books), see lib/images.ts. */
  image: string | null;
  /** When it was played (`played` entries). */
  date: DateStr | null;
  /** Roles played, comma-separated: 'gm', 'pl', 'HO1', 'PC2'… (see lib/trpgRoles.ts); '' when not recorded. */
  role: string;
  /** Kept from an earlier version (who played together); no longer shown. */
  pair: string;
  /** User-named group the entry is filed under, e.g. "CoC 타이만"; '' for none. */
  folder: string;
  memo: string;
  created_at: number;
  /** Place in the custom (dragged) order of its list; ties are shown A–Z. */
  position: number;
  /** Times a played session was played again after the first (`played` entries); it counts 1 + this. */
  play_count: number;
}

export type BookStatus = 'want' | 'reading' | 'read';

export interface Book {
  id: number;
  title: string;
  author: string;
  publisher: string;
  status: BookStatus;
  /** Cover image file name, see lib/images.ts. */
  image: string | null;
  /** 0 when unknown. */
  total_pages: number;
  /** The page read up to. */
  current_page: number;
  /** Half stars: 0 (not rated) to 10 (five stars). */
  rating: number;
  started: DateStr | null;
  finished: DateStr | null;
  /** Markdown. */
  review: string;
  created_at: number;
}

export interface BackupManifest {
  format: number;
  app_version: string;
  exported_at: number;
  counts: { events: number; todos: number; memos: number; ddays: number; bookmarks: number; expenses: number; trpg?: number; books?: number; meals?: number; workouts?: number; commissions?: number; diary?: number; images: number };
}

/** A one-line note on the Stickies board. */
export interface Sticky {
  id: number;
  text: string;
  color: number;
  created_at: number;
}

export interface Memo {
  id: number;
  title: string;
  body: string;
  created_at: number;
  updated_at: number;
  group_id: number | null;
}

export interface MemoGroup {
  id: number;
  name: string;
  color: number;
}

export interface PomodoroSession {
  id: number;
  started_at: number;
  ended_at: number;
  label: string;
  /** Time actually spent focusing, without pauses. */
  focused_secs: number;
  /** false when stopped early (paused and left, skipped or reset). */
  completed: boolean;
}

export interface Activity {
  app: string;
  title: string;
  start: number;
  end: number;
}

export interface ActivitySummary {
  total: number;
  per_day: number[];
  apps: { app: string; secs: number }[];
  titles: { app: string; title: string; secs: number }[];
}

export type TrackState = 'starting' | 'tracking' | 'idle' | 'paused' | 'untracked' | 'unavailable';

export interface TrackerStatus {
  state: TrackState;
  app: string;
  title: string;
  segment_secs: number;
  /** Apps focused recently (most recent first), offered as suggestions for the tracked list. */
  recent_apps: string[];
}

export interface TrackerSettings {
  paused: boolean;
  idle_threshold_secs: number;
  /** Apps whose time is recorded; every other app is skipped. */
  tracked_apps: string[];
}

/** Phone sync through Supabase (see src-tauri/src/cloud.rs). */
export interface CloudStatus {
  configured: boolean;
  url: string;
  email: string;
  last_push: string | null;
  last_error: string | null;
}

export const api = {
  /** Paints the native title bar (Windows 11) in the theme's colors, as 0xRRGGBB. */
  setTitlebarColors: (caption: number, text: number, dark: boolean) =>
    invoke<void>('set_titlebar_colors', { caption, text, dark }),
  getSetting: (key: string) => invoke<string | null>('get_setting', { key }),

  exportData: (path: string) => invoke<BackupManifest>('export_data', { path }),
  inspectBackup: (path: string) => invoke<BackupManifest>('inspect_backup', { path }),
  /** Replaces all data with the backup and restarts the app (does not return on success). */
  importData: (path: string) => invoke<void>('import_data', { path }),
  /** Deletes all data and restarts the app (does not return on success). */
  resetAllData: () => invoke<void>('reset_all_data'),
  setSetting: (key: string, value: string) => invoke<void>('set_setting', { key, value }),

  cloudStatus: () => invoke<CloudStatus>('cloud_status'),
  cloudSignIn: (url: string, anonKey: string, email: string, password: string) =>
    invoke<void>('cloud_sign_in', { url, anonKey, email, password }),
  cloudSignOut: () => invoke<void>('cloud_sign_out'),
  cloudVerifyPassword: (password: string) => invoke<boolean>('cloud_verify_password', { password }),
  cloudSyncNow: () => invoke<void>('cloud_sync_now'),

  eventsBetween: (from: DateStr, to: DateStr) => invoke<CalEvent[]>('events_between', { from, to }),
  saveEvent: (event: CalEvent, scope: Scope = 'all') => invoke<number>('save_event', { event, scope }),
  /** Returns the stored event as it was before deleting, for undo. */
  deleteEvent: (id: number, occurrence: DateStr | null = null, scope: Scope = 'all') =>
    invoke<CalEvent | null>('delete_event', { id, occurrence, scope }),
  restoreOccurrence: (id: number, day: DateStr) => invoke<void>('restore_occurrence', { id, day }),

  tags: () => invoke<Tag[]>('tags'),
  /** Creates (id 0) or updates a tag; returns its id. */
  saveTag: (tag: Tag) => invoke<number>('save_tag', { tag }),
  /** Deletes a tag and removes it from every event. */
  deleteTag: (id: number) => invoke<void>('delete_tag', { id }),

  ddays: () => invoke<DDay[]>('ddays'),
  saveDday: (dday: DDay) => invoke<void>('save_dday', { dday }),
  deleteDday: (id: number) => invoke<void>('delete_dday', { id }),
  reorderDdays: (ids: number[]) => invoke<void>('reorder_ddays', { ids }),
  /** Sends raw image bytes; Rust optimizes and stores them and returns the file name. */
  /** `purpose` sets how large the image is kept; stickers keep transparency. */
  importImage: (bytes: Uint8Array, purpose: ImagePurpose = 'cover') =>
    invoke<string>('import_image', bytes, { headers: { purpose } }),
  removeUnusedImages: () => invoke<void>('remove_unused_images'),

  todoGroups: () => invoke<TodoGroup[]>('todo_groups'),
  addTodoGroup: (name: string, color: number) => invoke<number>('add_todo_group', { name, color }),
  updateTodoGroup: (group: TodoGroup) => invoke<void>('update_todo_group', { group }),
  deleteTodoGroup: (id: number) => invoke<void>('delete_todo_group', { id }),
  /** Plain to-dos (goals and pins left out). Also adds today's copies of routines (once a day). */
  todos: () => invoke<Todo[]>('todos').then((l) => l.filter((x) => (x.kind ?? 'task') === 'task')),
  /** Every to-do, goals and pins included. */
  allTodos: () => invoke<Todo[]>('todos'),
  setTodoKind: (id: number, kind: TodoKind) => invoke<void>('set_todo_kind', { id, kind }),
  /** Saves the order todo groups are listed in; `ids` first to last. */
  reorderTodoGroups: (ids: number[]) => invoke<void>('reorder_todo_groups', { ids }),
  routines: () => invoke<Routine[]>('routines'),
  saveRoutine: (routine: Routine) => invoke<number>('save_routine', { routine }),
  deleteRoutine: (id: number) => invoke<void>('delete_routine', { id }),
  reorderRoutines: (ids: number[]) => invoke<void>('reorder_routines', { ids }),
  /** Steps per day from Samsung Health: [date, steps]. */
  stepsBetween: (from: DateStr, to: DateStr) => invoke<[DateStr, number][]>('steps_between', { from, to }),
  habitLogs: (from: DateStr, to: DateStr) => invoke<HabitLog[]>('habit_logs', { from, to }),
  setHabitCount: (id: number, day: DateStr, count: number) => invoke<void>('set_habit_count', { id, day, count }),
  addTodo: (groupId: number | null, parentId: number | null, title: string, due: DateStr | null = null, dueTime: string | null = null) =>
    invoke<number>('add_todo', { groupId, parentId, title, due, dueTime }),
  /** Every food logged so far with its latest calories, most logged first. */
  foodBook: () => invoke<[string, number][]>('food_book'),
  updateTodo: (todo: Todo) => invoke<void>('update_todo', { todo }),
  setTodoDone: (id: number, done: boolean) => invoke<void>('set_todo_done', { id, done }),
  deleteTodo: (id: number) => invoke<void>('delete_todo', { id }),

  bookmarkFolders: () => invoke<BookmarkFolder[]>('bookmark_folders'),
  saveBookmarkFolder: (folder: BookmarkFolder) => invoke<number>('save_bookmark_folder', { folder }),
  deleteBookmarkFolder: (id: number) => invoke<void>('delete_bookmark_folder', { id }),
  bookmarks: () => invoke<Bookmark[]>('bookmarks'),
  saveBookmark: (bookmark: Bookmark) => invoke<number>('save_bookmark', { bookmark }),
  /** Saves the order bookmarks are shown in; `ids` lists them first to last. */
  reorderBookmarks: (ids: number[]) => invoke<void>('reorder_bookmarks', { ids }),
  deleteBookmark: (id: number) => invoke<Bookmark | null>('delete_bookmark', { id }),

  expensesBetween: (from: DateStr, to: DateStr) => invoke<Expense[]>('expenses_between', { from, to }),
  saveExpense: (expense: Expense) => invoke<number>('save_expense', { expense }),
  deleteExpense: (id: number) => invoke<Expense | null>('delete_expense', { id }),

  diaryBetween: (from: DateStr, to: DateStr) => invoke<DiaryEntry[]>('diary_between', { from, to }),
  /** A blank page (nothing written or chosen) is removed instead of saved. */
  saveDiaryEntry: (entry: DiaryEntry) => invoke<void>('save_diary_entry', { entry }),
  deleteDiaryEntry: (date: DateStr) => invoke<DiaryEntry | null>('delete_diary_entry', { date }),

  /** The newest version published on GitHub, or null if there is none yet. */
  latestRelease: () => invoke<{ version: string; url: string } | null>('latest_release'),

  commissions: () => invoke<Commission[]>('commissions'),
  saveCommission: (commission: Commission) => invoke<number>('save_commission', { commission }),
  deleteCommission: (id: number) => invoke<Commission | null>('delete_commission', { id }),
  commissionClients: () => invoke<CommissionClient[]>('commission_clients'),
  saveCommissionClient: (client: CommissionClient) => invoke<number>('save_commission_client', { client }),
  deleteCommissionClient: (id: number) => invoke<void>('delete_commission_client', { id }),

  mealsBetween: (from: DateStr, to: DateStr) => invoke<Meal[]>('meals_between', { from, to }),
  saveMeal: (meal: Meal) => invoke<number>('save_meal', { meal }),
  deleteMeal: (id: number) => invoke<Meal | null>('delete_meal', { id }),
  workoutsBetween: (from: DateStr, to: DateStr) => invoke<Workout[]>('workouts_between', { from, to }),
  saveWorkout: (workout: Workout) => invoke<number>('save_workout', { workout }),
  deleteWorkout: (id: number) => invoke<Workout | null>('delete_workout', { id }),

  trpgEntries: () => invoke<TrpgEntry[]>('trpg_entries'),
  saveTrpgEntry: (entry: TrpgEntry) => invoke<number>('save_trpg_entry', { entry }),
  deleteTrpgEntry: (id: number) => invoke<TrpgEntry | null>('delete_trpg_entry', { id }),
  reorderTrpgEntries: (ids: number[]) => invoke<void>('reorder_trpg_entries', { ids }),

  books: () => invoke<Book[]>('books'),
  saveBook: (book: Book) => invoke<number>('save_book', { book }),
  deleteBook: (id: number) => invoke<Book | null>('delete_book', { id }),

  payFixed: (id: string, month: string) => invoke<number>('pay_fixed', { id, month }),
  installments: () => invoke<Installment[]>('installments'),
  addInstallment: (plan: Installment) => invoke<string>('add_installment', { plan }),
  removeInstallment: (id: string) => invoke<void>('remove_installment', { id }),
  unpayFixed: (id: string, month: string) => invoke<void>('unpay_fixed', { id, month }),
  firsts: () => invoke<import('./firsts').First[]>('firsts'),
  saveFirst: (first: import('./firsts').First) => invoke<number>('save_first', { first }),
  deleteFirst: (id: number) => invoke<void>('delete_first', { id }),
  stickies: () => invoke<Sticky[]>('stickies'),
  addSticky: (text: string, color: number) => invoke<number>('add_sticky', { text, color }),
  updateSticky: (id: number, text: string, color: number) => invoke<void>('update_sticky', { id, text, color }),
  deleteSticky: (id: number) => invoke<void>('delete_sticky', { id }),
  reorderStickies: (ids: number[]) => invoke<void>('reorder_stickies', { ids }),
  memos: () => invoke<Memo[]>('memos'),
  createMemo: (title: string, groupId: number | null = null) => invoke<number>('create_memo', { title, groupId }),
  setMemoGroup: (id: number, groupId: number | null) => invoke<void>('set_memo_group', { id, groupId }),
  memoGroups: () => invoke<MemoGroup[]>('memo_groups'),
  saveMemoGroup: (group: MemoGroup) => invoke<number>('save_memo_group', { group }),
  deleteMemoGroup: (id: number) => invoke<void>('delete_memo_group', { id }),
  updateMemo: (id: number, title: string, body: string) => invoke<void>('update_memo', { id, title, body }),
  deleteMemo: (id: number) => invoke<void>('delete_memo', { id }),

  savePomodoroSession: (id: number | null, startedAt: number, endedAt: number, focusedSecs: number, completed: boolean, label: string) =>
    invoke<number>('save_pomodoro_session', { id, startedAt, endedAt, focusedSecs, completed, label }),
  pomodoroSessions: (fromTs: number, toTs: number) =>
    invoke<PomodoroSession[]>('pomodoro_sessions', { fromTs, toTs }),

  activitySummary: (days: DateStr[], titleLimit = 50) =>
    invoke<ActivitySummary>('activity_summary', { days, titleLimit }),
  activityTimeline: (day: DateStr) => invoke<Activity[]>('activity_timeline', { day }),
  trackerStatus: () => invoke<TrackerStatus>('tracker_status'),
  trackerSettings: () => invoke<TrackerSettings>('tracker_settings'),
  setTrackerSettings: (settings: TrackerSettings) => invoke<void>('set_tracker_settings', { settings }),
};
