// Diet and exercise: meal slots, exercise types with their calorie burn, and the daily goal.
import type { Component } from 'svelte';
import {
  Activity, Bike, Cookie, Dumbbell, Flower2, Footprints, Moon, Mountain, Music, PersonStanding, StretchHorizontal, Sun, Sunrise,
  Volleyball, WavesLadder, Zap,
} from '@lucide/svelte';
import { api, type MealSlot } from './api';
import { intlLocale, type Key } from './i18n.svelte';

type Icon = Component<{ size?: number }>;

export const SLOTS: { id: MealSlot; label: Key; icon: Icon; color: string }[] = [
  { id: 'breakfast', label: 'hl.slot.breakfast', icon: Sunrise, color: '#f5b83d' },
  { id: 'lunch', label: 'hl.slot.lunch', icon: Sun, color: '#ff8a5c' },
  { id: 'dinner', label: 'hl.slot.dinner', icon: Moon, color: '#7c74ff' },
  { id: 'snack', label: 'hl.slot.snack', icon: Cookie, color: '#b0773f' },
];

export const slotOf = (id: string) => SLOTS.find((s) => s.id === id) ?? SLOTS[SLOTS.length - 1];

/** The meal you are most likely logging right now. */
export function slotForNow(): MealSlot {
  const h = new Date().getHours();
  return h < 11 ? 'breakfast' : h < 16 ? 'lunch' : h < 21 ? 'dinner' : 'snack';
}

/**
 * Exercise presets. `met` is the energy cost compared with sitting still (from the
 * Compendium of Physical Activities), used to estimate the calories burned.
 */
export const EXERCISES: { id: string; label: Key; icon: Icon; color: string; met: number }[] = [
  { id: 'walking', label: 'hl.ex.walking', icon: Footprints, color: '#34c38f', met: 3.5 },
  { id: 'running', label: 'hl.ex.running', icon: Zap, color: '#ef5d6c', met: 9.8 },
  { id: 'cycling', label: 'hl.ex.cycling', icon: Bike, color: '#4aa8ff', met: 7.5 },
  { id: 'swimming', label: 'hl.ex.swimming', icon: WavesLadder, color: '#22b5bf', met: 7.0 },
  { id: 'strength', label: 'hl.ex.strength', icon: Dumbbell, color: '#7c74ff', met: 5.0 },
  { id: 'hiit', label: 'hl.ex.hiit', icon: Activity, color: '#f2668b', met: 8.0 },
  { id: 'yoga', label: 'hl.ex.yoga', icon: Flower2, color: '#b164e8', met: 2.5 },
  { id: 'pilates', label: 'hl.ex.pilates', icon: PersonStanding, color: '#e58fd0', met: 3.0 },
  { id: 'hiking', label: 'hl.ex.hiking', icon: Mountain, color: '#6f9b4f', met: 6.0 },
  { id: 'dance', label: 'hl.ex.dance', icon: Music, color: '#ff8a5c', met: 5.0 },
  { id: 'sports', label: 'hl.ex.sports', icon: Volleyball, color: '#f5b83d', met: 6.5 },
  { id: 'stretching', label: 'hl.ex.stretching', icon: StretchHorizontal, color: '#94a3b8', met: 2.3 },
];

export const exerciseOf = (id: string) => EXERCISES.find((e) => e.id === id) ?? EXERCISES[0];

/** Estimated calories burned: MET × body weight (kg) × hours. */
export const estimateBurn = (kind: string, minutes: number, weight = healthSettings.weight) =>
  minutes > 0 ? Math.round((exerciseOf(kind).met * weight * minutes) / 60) : 0;

export const DEFAULT_GOAL = 2000;
export const DEFAULT_WEIGHT = 60;
export const MAX_KCAL = 20000;
export const MAX_MINUTES = 24 * 60;
/** Grams of carbs, protein or fat in one food. */
export const MAX_GRAMS = 2000;

export type MacroKey = 'carbs' | 'protein' | 'fat';
export const MACROS: { id: MacroKey; label: Key; short: Key }[] = [
  { id: 'carbs', label: 'hl.carbs', short: 'hl.carbsShort' },
  { id: 'protein', label: 'hl.protein', short: 'hl.proteinShort' },
  { id: 'fat', label: 'hl.fat', short: 'hl.fatShort' },
];
export type Macros = Partial<Record<MacroKey, number | null>>;

/** Sum of each macro over the foods that have it; `any` is false when none has a value. */
export function macroTotals(foods: Macros[]) {
  const t = { carbs: 0, protein: 0, fat: 0, any: false };
  for (const f of foods)
    for (const { id } of MACROS) {
      const v = f[id];
      if (typeof v === 'number' && Number.isFinite(v)) {
        t[id] += v;
        t.any = true;
      }
    }
  return t;
}

export const hasMacros = (f: Macros) => MACROS.some(({ id }) => typeof f[id] === 'number');

/** A gram field's text as a value: '' → null, otherwise rounded to 0.1 g. */
export function parseGrams(v: string | number | null | undefined): number | null | 'bad' {
  if (v === null || v === undefined || String(v).trim() === '') return null;
  const n = Number(v);
  if (!Number.isFinite(n) || n < 0 || n > MAX_GRAMS) return 'bad';
  return Math.round(n * 10) / 10;
}

/** "42" or "42.5" (no unit). */
export const fmtG = (n: number) => new Intl.NumberFormat(intlLocale(), { maximumFractionDigits: 1 }).format(n);

export const healthSettings = $state({ goal: DEFAULT_GOAL, weight: DEFAULT_WEIGHT, loaded: false });

export async function loadHealthSettings() {
  const [goal, weight] = await Promise.all([
    api.getSetting('health.goal').catch(() => null),
    api.getSetting('health.weight').catch(() => null),
  ]);
  healthSettings.goal = Number(goal) > 0 ? Number(goal) : DEFAULT_GOAL;
  healthSettings.weight = Number(weight) > 0 ? Number(weight) : DEFAULT_WEIGHT;
  healthSettings.loaded = true;
}

export async function saveHealthSettings(goal: number, weight: number) {
  healthSettings.goal = goal > 0 ? Math.round(goal) : DEFAULT_GOAL;
  healthSettings.weight = weight > 0 ? Math.round(weight * 10) / 10 : DEFAULT_WEIGHT;
  await api.setSetting('health.goal', String(healthSettings.goal)).catch(() => {});
  await api.setSetting('health.weight', String(healthSettings.weight)).catch(() => {});
}

/** "1,240" (the unit is added by the caller's label). */
export const fmtNum = (n: number) => new Intl.NumberFormat(intlLocale()).format(Math.round(n));

/** "1,240 kcal". */
export const fmtKcal = (n: number) => `${fmtNum(n)} kcal`;

export interface DayTotals {
  eaten: number;
  planned: number;
  burned: number;
  minutes: number;
  /** Goal − eaten + burned: what is left to eat today (negative when over). */
  left: number;
}

export function dayTotals(
  meals: { kcal: number; eaten: boolean }[],
  workouts: { kcal: number; minutes: number }[],
  goal = healthSettings.goal,
): DayTotals {
  const eaten = meals.filter((m) => m.eaten).reduce((s, m) => s + m.kcal, 0);
  const planned = meals.filter((m) => !m.eaten).reduce((s, m) => s + m.kcal, 0);
  const burned = workouts.reduce((s, w) => s + w.kcal, 0);
  const minutes = workouts.reduce((s, w) => s + w.minutes, 0);
  return { eaten, planned, burned, minutes, left: goal - eaten + burned };
}

// ---- Favourite foods and workout routines (kept as settings) ----------------

export interface FavFood extends Macros {
  name: string;
  kcal: number;
}
export interface RoutineItem {
  kind: string;
  minutes: number;
  /** null = use the estimate. */
  kcal: number | null;
  note: string;
}
export interface WorkoutRoutine {
  id: number;
  name: string;
  items: RoutineItem[];
}

export const healthLists = $state({ favorites: [] as FavFood[], routines: [] as WorkoutRoutine[], loaded: false });

function parseList<T>(raw: string | null): T[] {
  try {
    const v = JSON.parse(raw ?? '[]');
    return Array.isArray(v) ? v : [];
  } catch {
    return [];
  }
}

export async function loadHealthLists() {
  const [fav, rt] = await Promise.all([
    api.getSetting('health.favorites').catch(() => null),
    api.getSetting('health.routines').catch(() => null),
  ]);
  healthLists.favorites = parseList<FavFood>(fav).filter((f) => f && typeof f.name === 'string');
  healthLists.routines = parseList<WorkoutRoutine>(rt).filter((r) => r && Array.isArray(r.items));
  healthLists.loaded = true;
}

export async function saveFavorites(list: FavFood[]) {
  healthLists.favorites = list;
  await api.setSetting('health.favorites', JSON.stringify(list)).catch(() => {});
}

export async function saveRoutines(list: WorkoutRoutine[]) {
  healthLists.routines = list;
  await api.setSetting('health.routines', JSON.stringify(list)).catch(() => {});
}

export const sameFood = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
