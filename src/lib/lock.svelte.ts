// App lock: a 4-digit PIN asked when Holmes opens (and, if chosen, when the window is minimized),
// like KakaoTalk's lock. It hides the app from someone at your desk; it does not encrypt the data.
// Stored in settings as "lock.pin" = {"salt": hex, "hash": hex} (SHA-256 of salt + PIN) and
// "lock.onHide" = "1" | "0".
import { api } from './api';

export const PIN_LENGTH = 4;
const KEY_PIN = 'lock.pin';
const KEY_ON_HIDE = 'lock.onHide';
/** After this many wrong PINs in a row the keypad waits COOLDOWN_MS. */
const MAX_TRIES = 5;
const COOLDOWN_MS = 30_000;

type Stored = { salt: string; hash: string };

export const lock = $state({
  loaded: false,
  enabled: false,
  locked: false,
  /** Also lock when the window is minimized or hidden. */
  onHide: true,
  wrong: 0,
  /** Time (ms) until which the keypad is paused after too many wrong PINs. */
  waitUntil: 0,
});

let stored: Stored | null = null;

const hex = (buf: ArrayBuffer) => [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, '0')).join('');

async function digest(salt: string, pin: string) {
  return hex(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(`${salt}:${pin}`)));
}

/** Reads the lock settings; locks right away when a PIN is set (the app is just opening). */
export async function initLock() {
  const [raw, onHide] = await Promise.all([
    api.getSetting(KEY_PIN).catch(() => null),
    api.getSetting(KEY_ON_HIDE).catch(() => null),
  ]);
  try {
    const parsed = raw ? (JSON.parse(raw) as Stored) : null;
    stored = parsed?.salt && parsed?.hash ? parsed : null;
  } catch {
    stored = null;
  }
  lock.enabled = !!stored;
  lock.locked = lock.enabled;
  lock.onHide = onHide !== '0';
  lock.loaded = true;

  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden' && lock.enabled && lock.onHide) lock.locked = true;
  });
}

/** Tries a PIN; unlocks and returns true when it is right. */
export async function tryPin(pin: string): Promise<boolean> {
  if (!stored || Date.now() < lock.waitUntil) return false;
  if ((await digest(stored.salt, pin)) === stored.hash) {
    lock.locked = false;
    lock.wrong = 0;
    return true;
  }
  lock.wrong += 1;
  if (lock.wrong >= MAX_TRIES) {
    lock.waitUntil = Date.now() + COOLDOWN_MS;
    lock.wrong = 0;
  }
  return false;
}

/** Checks a PIN without changing the lock (e.g. before turning it off or changing it). */
export async function checkPin(pin: string): Promise<boolean> {
  return !!stored && (await digest(stored.salt, pin)) === stored.hash;
}

export async function setPin(pin: string) {
  const salt = hex(crypto.getRandomValues(new Uint8Array(16)).buffer);
  stored = { salt, hash: await digest(salt, pin) };
  await api.setSetting(KEY_PIN, JSON.stringify(stored));
  lock.enabled = true;
}

export async function turnOff() {
  stored = null;
  await api.setSetting(KEY_PIN, '');
  lock.enabled = false;
  lock.locked = false;
}

export async function setLockOnHide(on: boolean) {
  lock.onHide = on;
  await api.setSetting(KEY_ON_HIDE, on ? '1' : '0');
}

export function lockNow() {
  if (lock.enabled) lock.locked = true;
}

/** Forgot the PIN: the phone-sync account password turns the lock off. */
export async function resetWithAccountPassword(password: string): Promise<'ok' | 'wrong' | 'no-account' | 'offline'> {
  try {
    if (!(await api.cloudVerifyPassword(password))) return 'wrong';
  } catch (e) {
    return String(e).includes('계정이 없어요') ? 'no-account' : 'offline';
  }
  await turnOff();
  return 'ok';
}
