<script lang="ts">
  // Full-window lock screen: four dots and a keypad (the number keys work too).
  // Wrong five times in a row → the keypad waits 30 seconds. "Forgot it?" unlocks with the
  // phone-sync account password and turns the lock off.
  import { Delete, LockKeyhole } from '@lucide/svelte';
  import { lock, PIN_LENGTH, resetWithAccountPassword, tryPin } from '../lib/lock.svelte';
  import { t } from '../lib/i18n.svelte';

  let pin = $state('');
  let shake = $state(false);
  let now = $state(Date.now());
  let forgot = $state(false);
  let password = $state('');
  let resetMsg = $state('');
  let busy = $state(false);

  const waiting = $derived(lock.waitUntil > now);
  const waitSec = $derived(Math.ceil((lock.waitUntil - now) / 1000));
  $effect(() => {
    if (!waiting) return;
    const timer = setInterval(() => (now = Date.now()), 250);
    return () => clearInterval(timer);
  });

  async function press(d: string) {
    if (waiting || busy || pin.length >= PIN_LENGTH) return;
    pin += d;
    if (pin.length < PIN_LENGTH) return;
    busy = true;
    const ok = await tryPin(pin);
    busy = false;
    now = Date.now();
    if (ok) {
      pin = '';
      return;
    }
    shake = true;
    setTimeout(() => {
      shake = false;
      pin = '';
    }, 420);
  }
  const back = () => (pin = pin.slice(0, -1));

  function onkey(e: KeyboardEvent) {
    if (forgot) return;
    if (/^[0-9]$/.test(e.key)) press(e.key);
    else if (e.key === 'Backspace') back();
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  async function reset(e: SubmitEvent) {
    e.preventDefault();
    if (!password || busy) return;
    busy = true;
    const r = await resetWithAccountPassword(password);
    busy = false;
    password = '';
    resetMsg = r === 'ok' ? '' : t(`lock.reset.${r}`);
  }
</script>

<svelte:window onkeydown={onkey} />

<div class="lock" role="dialog" aria-modal="true" aria-label={t('lock.title')}>
  <div class="box">
    <div class="badge"><LockKeyhole size={26} /></div>
    <h1>Holmes</h1>

    {#if !forgot}
      <p class="muted">{waiting ? t('lock.wait', { s: waitSec }) : t('lock.enter')}</p>
      <div class="dots" class:shake>
        {#each Array.from({ length: PIN_LENGTH }) as _, i (i)}<span class:on={i < pin.length}></span>{/each}
      </div>
      <div class="pad" class:off={waiting}>
        {#each ['1', '2', '3', '4', '5', '6', '7', '8', '9'] as d (d)}
          <button onclick={() => press(d)} disabled={waiting}>{d}</button>
        {/each}
        <span></span>
        <button onclick={() => press('0')} disabled={waiting}>0</button>
        <button class="del" onclick={back} aria-label={t('lock.delete')}><Delete size={20} /></button>
      </div>
      <button class="link" onclick={() => (forgot = true)}>{t('lock.forgot')}</button>
    {:else}
      <p class="muted small hint">{t('lock.forgotBody')}</p>
      <form onsubmit={reset}>
        <!-- svelte-ignore a11y_autofocus -->
        <input class="input" type="password" bind:value={password} placeholder={t('lock.accountPw')} autofocus />
        <button class="btn primary" disabled={!password || busy}>{t('lock.resetGo')}</button>
      </form>
      {#if resetMsg}<p class="err small">{resetMsg}</p>{/if}
      <button
        class="link"
        onclick={() => {
          forgot = false;
          resetMsg = '';
        }}>{t('lock.backToPin')}</button
      >
    {/if}
  </div>
</div>

<style>
  .lock {
    position: fixed;
    inset: 0;
    z-index: 10000;
    display: grid;
    place-items: center;
    background: var(--bg);
  }
  .box {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    width: 280px;
  }
  .badge {
    width: 58px;
    height: 58px;
    border-radius: 18px;
    display: grid;
    place-items: center;
    color: var(--primary);
    background: color-mix(in srgb, var(--primary) 14%, transparent);
  }
  h1 {
    margin: 0;
    font-size: 22px;
    font-weight: 800;
  }
  p {
    margin: 0;
    text-align: center;
  }
  .dots {
    display: flex;
    gap: 16px;
    margin: 6px 0 8px;
  }
  .dots span {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 2px solid var(--muted);
    transition: background 0.1s;
  }
  .dots span.on {
    background: var(--text);
    border-color: var(--text);
  }
  .dots.shake {
    animation: shake 0.4s;
  }
  .dots.shake span {
    border-color: var(--danger);
  }
  @keyframes shake {
    20%,
    60% {
      transform: translateX(-9px);
    }
    40%,
    80% {
      transform: translateX(9px);
    }
  }
  .pad {
    display: grid;
    grid-template-columns: repeat(3, 72px);
    gap: 12px;
  }
  .pad.off {
    opacity: 0.4;
  }
  .pad button {
    height: 60px;
    border-radius: 18px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text);
    font: inherit;
    font-size: 22px;
    font-weight: 650;
    cursor: pointer;
    display: grid;
    place-items: center;
  }
  .pad button:hover:not(:disabled) {
    background: var(--surface-2);
  }
  .pad button:active:not(:disabled) {
    transform: scale(0.96);
  }
  .pad .del {
    border-color: transparent;
    background: transparent;
    color: var(--muted);
  }
  .link {
    margin-top: 4px;
    border: none;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .hint {
    line-height: 1.6;
  }
  form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: 100%;
  }
  .err {
    color: var(--danger);
  }
</style>
