<script lang="ts">
  // Settings → App lock: turn the 4-digit PIN on/off, change it, lock when minimized, lock now.
  import { LockKeyhole } from '@lucide/svelte';
  import { checkPin, lock, lockNow, PIN_LENGTH, setLockOnHide, setPin, turnOff } from '../lib/lock.svelte';
  import { t } from '../lib/i18n.svelte';
  import { toast } from '../lib/state.svelte';

  /** set1 → set2: choose a new PIN twice. off / change: confirm the current PIN first. */
  type Step = 'set1' | 'set2' | 'off' | 'change';
  let step = $state<Step | null>(null);
  let first = '';
  let value = $state('');
  let error = $state('');
  let input = $state<HTMLInputElement>();

  function start(s: Step) {
    step = s;
    value = '';
    error = '';
    first = '';
    setTimeout(() => input?.focus(), 0);
  }
  const cancel = () => (step = null);

  async function onInput() {
    value = value.replace(/\D/g, '').slice(0, PIN_LENGTH);
    error = '';
    if (value.length < PIN_LENGTH) return;
    const pin = value;
    value = '';
    if (step === 'set1') {
      first = pin;
      step = 'set2';
    } else if (step === 'set2') {
      if (pin !== first) {
        error = t('lock.mismatch');
        step = 'set1';
        return;
      }
      await setPin(pin);
      step = null;
      toast(t('lock.onToast'));
    } else if (step === 'off' || step === 'change') {
      if (!(await checkPin(pin))) {
        error = t('lock.wrong');
        return;
      }
      if (step === 'off') {
        await turnOff();
        step = null;
        toast(t('lock.offToast'));
      } else {
        step = 'set1';
      }
    }
    setTimeout(() => input?.focus(), 0);
  }

  const prompt = $derived(
    step === 'set1' ? t('lock.new') : step === 'set2' ? t('lock.again') : step === 'off' || step === 'change' ? t('lock.current') : '',
  );
</script>

<section class="card">
  <div class="head">
    <div class="badge"><LockKeyhole size={18} /></div>
    <div class="grow">
      <h2>{t('lock.title')}</h2>
      <p class="muted small">{t('lock.body')}</p>
    </div>
    <input
      type="checkbox"
      class="switch"
      checked={lock.enabled}
      onclick={(e) => {
        e.preventDefault();
        start(lock.enabled ? 'off' : 'set1');
      }}
      aria-label={t('lock.title')}
    />
  </div>

  {#if step}
    <div class="pin-row">
      <span class="strong">{prompt}</span>
      <input
        bind:this={input}
        class="input pin"
        type="password"
        inputmode="numeric"
        autocomplete="off"
        maxlength={PIN_LENGTH}
        bind:value
        oninput={onInput}
        placeholder="••••"
      />
      <button class="btn ghost" onclick={cancel}>{t('common.cancel')}</button>
      {#if error}<span class="err small">{error}</span>{/if}
    </div>
  {/if}

  {#if lock.enabled}
    <label class="opt">
      <span>
        <span class="strong">{t('lock.onHide')}</span>
        <span class="muted small">{t('lock.onHideBody')}</span>
      </span>
      <input type="checkbox" class="switch" checked={lock.onHide} onchange={(e) => setLockOnHide(e.currentTarget.checked)} />
    </label>
    <div class="opt">
      <span>
        <span class="strong">{t('lock.now')}</span>
        <span class="muted small">{t('lock.nowBody')}</span>
      </span>
      <span class="btns">
        <button class="btn" onclick={() => start('change')}>{t('lock.change')}</button>
        <button class="btn primary" onclick={lockNow}><LockKeyhole size={15} /> {t('lock.lockNow')}</button>
      </span>
    </div>
  {/if}
  <p class="faint small note">{t('lock.note')}</p>
</section>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .badge {
    width: 40px;
    height: 40px;
    border-radius: 13px;
    display: grid;
    place-items: center;
    flex: none;
    color: var(--primary);
    background: var(--primary-soft);
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  h2 {
    margin: 0 0 2px;
  }
  .pin-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 16px;
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--surface-2);
  }
  .pin {
    width: 110px;
    text-align: center;
    letter-spacing: 0.4em;
    font-size: 18px;
  }
  .err {
    color: var(--danger);
  }
  .opt {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 12px 16px;
    padding: 12px 0;
    margin-top: 12px;
    border-top: 1px solid var(--border);
  }
  label.opt {
    cursor: pointer;
  }
  .opt + .opt {
    margin-top: 0;
  }
  .opt > span:first-child {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .btns {
    display: flex;
    gap: 8px;
  }
  .note {
    margin: 12px 0 0;
    line-height: 1.6;
  }
</style>
