// Habits: which days count, streaks and weekly numbers. The phone page has the same rules (mobile/index.html).
import type { HabitLog, Routine, TodoGroup } from './api';
import { PALETTE } from './colors';
import { addDays, parseYmd } from './dates';

export type Counts = Map<number, Map<string, number>>;

/** habit id → day → count */
export function countsOf(logs: HabitLog[]): Counts {
  const m: Counts = new Map();
  for (const l of logs) {
    let d = m.get(l.habit_id);
    if (!d) m.set(l.habit_id, (d = new Map()));
    d.set(l.day, l.count);
  }
  return m;
}

export const countOn = (c: Counts, id: number, day: string) => c.get(id)?.get(day) ?? 0;
export const isDueOn = (h: Routine, day: string) => !h.weekdays.length || h.weekdays.includes(parseYmd(day).getDay());
export const doneOn = (c: Counts, h: Routine, day: string) => countOn(c, h.id, day) >= Math.max(1, h.target);
export const colorOf = (h: Routine, groups: TodoGroup[]) => h.color ?? groups.find((g) => g.id === h.group_id)?.color ?? PALETTE[h.id % PALETTE.length].value;
const created = (h: Routine) => {
  const d = new Date(h.created_at * 1000);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
};

export interface Stats {
  current: number;
  best: number;
  total: number;
  /** Done share of due days since it started (or the last year), 0–100. */
  rate: number;
  /** Last `weeks` weeks (Monday first), oldest first: done days and the share of due days done. */
  weeks: { start: string; done: number; due: number; rate: number }[];
}

/** Streaks count due days in a row; days it isn't due are skipped, and today doesn't break it until it's over. */
export function statsOf(c: Counts, h: Routine, today: string, weeks = 12, since?: string): Stats {
  const first = [since ?? addDays(today, -370), created(h)].sort()[1];
  let best = 0, run = 0, total = 0, due = 0, doneDue = 0;
  for (let d = first; d <= today; d = addDays(d, 1)) {
    const done = doneOn(c, h, d);
    if (done) total++;
    if (!isDueOn(h, d)) continue;
    if (d === today && !done) continue;
    due++;
    if (done) { doneDue++; run++; best = Math.max(best, run); } else run = 0;
  }
  const monday = addDays(today, -((parseYmd(today).getDay() + 6) % 7));
  const out: Stats['weeks'] = [];
  for (let w = weeks - 1; w >= 0; w--) {
    const start = addDays(monday, -7 * w);
    let dn = 0, du = 0;
    for (let i = 0; i < 7; i++) {
      const d = addDays(start, i);
      if (d > today || d < first) continue;
      const done = doneOn(c, h, d);
      if (done) dn++;
      if (isDueOn(h, d) && (d < today || done)) du++;
    }
    out.push({ start, done: dn, due: du, rate: du ? Math.round((Math.min(dn, du) / du) * 100) : 0 });
  }
  return { current: run, best, total, rate: due ? Math.round((doneDue / due) * 100) : 0, weeks: out };
}

/** The Monday of `day`'s week. */
export const mondayOf = (day: string) => addDays(day, -((parseYmd(day).getDay() + 6) % 7));
