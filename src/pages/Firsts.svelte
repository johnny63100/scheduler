<script lang="ts">
  // 처음 100: first-time things. "Done" fills a 10×10 grid for the year (photo or ink square);
  // "To try" is a wish list, with built-in ideas to pick from. Synced with the phone (cloud.rs).
  import { ChevronLeft, ChevronRight, ImagePlus, Plus, Shuffle, Sparkles, X } from '@lucide/svelte';
  import Modal from '../components/Modal.svelte';
  import ConfirmButton from '../components/ConfirmButton.svelte';
  import { api } from '../lib/api';
  import { CONDS, FIELDS, GOAL, suggest, type First } from '../lib/firsts';
  import { imageUrl, importImageFile } from '../lib/images';
  import { today } from '../lib/dates';
  import { data, load, mutate, toast } from '../lib/state.svelte';
  import { t } from '../lib/i18n.svelte';

  let list = $state<First[]>([]);
  let tab = $state<'done' | 'todo'>('done');
  let year = $state(Number(today().slice(0, 4)));
  let editing = $state<First | null>(null);
  let picking = $state(false);
  let conds = $state<string[]>([]);
  let fields = $state<string[]>([]);
  let ideas = $state<[string, string, string[]][]>([]);
  let shuffled = $state(false);

  $effect(() => {
    data.version;
    load(api.firsts(), []).then((l) => (list = l));
  });

  const doneYear = $derived(list.filter((f) => f.done && f.done_on?.startsWith(String(year))).sort((a, b) => (a.done_on ?? '').localeCompare(b.done_on ?? '') || a.id - b.id));
  const todo = $derived(list.filter((f) => !f.done));
  const fieldLabel = (id: string) => FIELDS.find((f) => f.id === id)?.label;

  const blank = (done: boolean): First => ({ id: 0, title: '', note: '', category: '', done, done_on: done ? today() : null, photo: null, photo_key: null });

  async function save() {
    const f = editing;
    if (!f) return;
    if (!f.title.trim()) return toast(t('fs.title'), 'error');
    const id = await mutate(api.saveFirst({ ...f, title: f.title.trim(), done_on: f.done ? f.done_on || today() : null }));
    if (id !== undefined) editing = null;
  }

  async function pickPhoto(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file || !editing) return;
    try {
      editing.photo = await importImageFile(file, 'cover');
      editing.photo_key = null;
    } catch (err) {
      toast(String(err), 'error');
    }
  }

  async function markDone(f: First) {
    await mutate(api.saveFirst({ ...f, done: true, done_on: today() }));
    editing = { ...f, done: true, done_on: today() };
    const fresh = (await api.firsts()).find((x) => x.id === f.id);
    if (fresh) editing = fresh;
  }

  function shuffle() {
    ideas = suggest(conds, fields, list.map((f) => f.title));
    shuffled = true;
  }
  async function addIdea(i: [string, string, string[]]) {
    await mutate(api.saveFirst({ ...blank(false), title: i[0], category: i[1] }), t('fs.added'));
    ideas = ideas.filter((x) => x !== i);
  }
  function pickOne() {
    if (!todo.length) return;
    const f = todo[Math.floor(Math.random() * todo.length)];
    toast(t('fs.pickedOne', { title: f.title }));
  }
  const toggle = (arr: string[], v: string) => (arr.includes(v) ? arr.filter((x) => x !== v) : [...arr, v]);
</script>

<div class="page">
  <div class="page-header">
    <div>
      <h1>{t('nav.firsts')}</h1>
      <p class="sub">{t('fs.subtitle')}</p>
    </div>
    <span class="spacer"></span>
    <button class="btn primary" onclick={() => (editing = blank(tab === 'done'))}><Plus size={16} /> {t('fs.new')}</button>
  </div>

  <div class="tabs">
    <button class:on={tab === 'done'} onclick={() => (tab = 'done')}>{t('fs.done')} <span class="n">{doneYear.length}/{GOAL}</span></button>
    <button class:on={tab === 'todo'} onclick={() => (tab = 'todo')}>{t('fs.todo')} <span class="n">{todo.length}</span></button>
    <span class="spacer"></span>
    {#if tab === 'done'}
      <div class="year">
        <button class="icon-btn" onclick={() => year--}><ChevronLeft size={16} /></button>
        <b>{year}</b>
        <button class="icon-btn" onclick={() => year++}><ChevronRight size={16} /></button>
      </div>
    {:else}
      <button class="btn small" onclick={() => { picking = true; shuffled = false; ideas = []; }}><Sparkles size={14} /> {t('fs.ideas')}</button>
      <button class="btn small" onclick={pickOne} disabled={!todo.length}><Shuffle size={14} /> {t('fs.pickOne')}</button>
    {/if}
  </div>

  {#if tab === 'done'}
    <div class="done-wrap">
    <div class="grid">
      {#each Array(GOAL) as _, i (i)}
        {@const f = doneYear[i]}
        {#if f}
          <button class="cell filled" class:photo={!!f.photo} title="{t('fs.nth', { n: i + 1 })} · {f.title} · {f.done_on}" onclick={() => (editing = { ...f })}>
            {#if f.photo}<img src={imageUrl(f.photo)} alt="" />{:else}<span>{i + 1}</span>{/if}
          </button>
        {:else if i === doneYear.length}
          <button class="cell next" onclick={() => (editing = blank(true))} title={t('fs.new')}><Plus size={16} /></button>
        {:else}
          <span class="cell"></span>
        {/if}
      {/each}
    </div>
    {#if doneYear.length}
      <ol class="done-list">
        {#each [...doneYear].reverse() as f, k (f.id)}
          <li>
            <button onclick={() => (editing = { ...f })}>
              <span class="no">{doneYear.length - k}</span>
              <span class="tt">{f.title}{#if f.note}<small>{f.note}</small>{/if}</span>
              {#if f.category && fieldLabel(f.category)}<span class="field">{t(fieldLabel(f.category)!)}</span>{/if}
              <span class="date">{f.done_on?.slice(5).replace('-', '.')}</span>
            </button>
          </li>
        {/each}
      </ol>
    {:else}
      <p class="muted hint">{t('fs.emptyGrid')}</p>
    {/if}
    </div>
  {:else}
    {#if todo.length}
      <div class="todo-list">
        {#each todo as f (f.id)}
          <div class="row">
            <button class="check" onclick={() => markDone(f)} title={t('fs.didIt')} aria-label={t('fs.didIt')}></button>
            <button class="tt" onclick={() => (editing = { ...f })}>{f.title}{#if f.note}<small>{f.note}</small>{/if}</button>
            {#if f.category && fieldLabel(f.category)}<span class="field">{t(fieldLabel(f.category)!)}</span>{/if}
          </div>
        {/each}
      </div>
    {:else}
      <p class="muted hint">{t('fs.emptyTodo')}</p>
    {/if}
  {/if}
</div>

{#if picking}
  <Modal title={t('fs.pickTitle')} onclose={() => (picking = false)} width={560}>
    <div class="pick">
      <div class="pick-row"><span class="lbl">{t('fs.conds')}</span>
        <div class="chips">{#each CONDS as c (c.id)}<button class="opt" class:on={conds.includes(c.id)} onclick={() => (conds = toggle(conds, c.id))}>{t(c.label)}</button>{/each}</div>
      </div>
      <div class="pick-row"><span class="lbl">{t('fs.fields')}</span>
        <div class="chips">{#each FIELDS as f (f.id)}<button class="opt" class:on={fields.includes(f.id)} onclick={() => (fields = toggle(fields, f.id))}>{t(f.label)}</button>{/each}</div>
      </div>
      <button class="btn primary shuffle" onclick={shuffle}><Sparkles size={15} /> {t('fs.shuffle')}</button>
      {#if shuffled}
        <div class="ideas">
          {#each ideas as i (i[0])}
            <div class="idea"><span class="tt">{i[0]}</span><span class="field">{t(fieldLabel(i[1])!)}</span><button class="btn small" onclick={() => addIdea(i)}><Plus size={13} /> {t('fs.addToList')}</button></div>
          {:else}
            <p class="muted small">{t('fs.noIdeas')}</p>
          {/each}
        </div>
      {/if}
    </div>
  </Modal>
{/if}

{#if editing}
  <Modal title={editing.id ? t('fs.edit') : t('fs.new')} onclose={() => (editing = null)} width={480}>
    <div class="field-row">
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input big" placeholder={editing.done ? t('fs.title') : t('fs.titleTodo')} bind:value={editing.title} autofocus onkeydown={(e) => e.key === 'Enter' && !e.isComposing && save()} />
    </div>
    <div class="chips cats">
      <button class="opt" class:on={!editing.category} onclick={() => editing && (editing.category = '')}>{t('fs.none')}</button>
      {#each FIELDS as f (f.id)}<button class="opt" class:on={editing.category === f.id} onclick={() => editing && (editing.category = f.id)}>{t(f.label)}</button>{/each}
    </div>
    <label class="row did"><input type="checkbox" class="switch" bind:checked={editing.done} onchange={() => editing && editing.done && !editing.done_on && (editing.done_on = today())} /> {t('fs.didIt')}</label>
    {#if editing.done}
      <div class="field-row"><label class="small muted" for="fs-date">{t('fs.date')}</label><input id="fs-date" class="input" type="date" bind:value={editing.done_on} /></div>
      <div class="field-row"><label class="small muted" for="fs-note">{t('fs.note')}</label><textarea id="fs-note" class="textarea" rows="2" bind:value={editing.note}></textarea></div>
      <div class="photo-row">
        {#if editing.photo}
          <img src={imageUrl(editing.photo)} alt="" />
          <button class="btn small ghost" onclick={() => editing && ((editing.photo = null), (editing.photo_key = null))}><X size={13} /> {t('fs.removePhoto')}</button>
        {:else if editing.photo_key}
          <span class="muted small">{t('fs.photo')} …</span>
        {:else}
          <label class="btn small"><ImagePlus size={14} /> {t('fs.addPhoto')}<input type="file" accept="image/*" hidden onchange={pickPhoto} /></label>
        {/if}
      </div>
    {:else}
      <div class="field-row"><label class="small muted" for="fs-note2">{t('fs.note')}</label><textarea id="fs-note2" class="textarea" rows="2" bind:value={editing.note}></textarea></div>
    {/if}
    {#snippet footer()}
      {#if editing?.id}<ConfirmButton onconfirm={() => editing && mutate(api.deleteFirst(editing.id)).then(() => (editing = null))} />{/if}
      <span class="spacer"></span>
      <button class="btn ghost" onclick={() => (editing = null)}>{t('common.cancel')}</button>
      <button class="btn primary" onclick={save}>{t('common.save')}</button>
    {/snippet}
  </Modal>
{/if}

<style>
  .tabs { display: flex; align-items: center; gap: 4px; border-bottom: 1px solid var(--border); margin: 4px 0 18px; }
  .tabs > button { border: 0; background: none; font: inherit; font-size: 14.5px; font-weight: 600; color: var(--faint); padding: 10px 14px; cursor: pointer; }
  .tabs > button.on { color: var(--text); box-shadow: inset 0 -2px 0 var(--text); }
  .tabs .n { font-weight: 500; color: var(--muted); margin-left: 4px; font-variant-numeric: tabular-nums; }
  .tabs .btn { margin-bottom: 6px; }
  .year { display: flex; align-items: center; gap: 4px; margin-bottom: 4px; font-variant-numeric: tabular-nums; }
  .done-wrap { display: grid; grid-template-columns: minmax(0, 440px) minmax(0, 1fr); gap: 32px; align-items: start; }
  @media (max-width: 1000px) { .done-wrap { grid-template-columns: minmax(0, 440px); } }
  .grid { display: grid; grid-template-columns: repeat(10, 1fr); gap: 5px; }
  .cell { aspect-ratio: 1; background: var(--surface-2); border: 0; border-radius: 3px; padding: 0; display: grid; place-items: center; overflow: hidden; }
  .cell.filled { background: var(--text); color: var(--bg); font-size: 11px; font-weight: 700; cursor: pointer; }
  .cell.filled.photo { background: var(--surface-3); }
  .cell img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .cell.next { background: transparent; box-shadow: inset 0 0 0 1.5px var(--text); color: var(--text); cursor: pointer; }
  .cell.filled:hover { outline: 2px solid var(--text); outline-offset: 1px; }
  .hint { margin-top: 4px; }
  .done-list { list-style: none; padding: 0; margin: 0; max-width: 720px; border-top: 1px solid var(--text); }
  .done-list button, .todo-list .row { width: 100%; display: flex; align-items: center; gap: 12px; padding: 11px 4px; border: 0; border-bottom: 1px dashed var(--border); background: none; font: inherit; color: var(--text); text-align: left; cursor: pointer; }
  .no { width: 26px; font-size: 12px; font-weight: 700; color: var(--muted); font-variant-numeric: tabular-nums; }
  .tt { flex: 1; min-width: 0; display: flex; flex-direction: column; font-size: 14.5px; border: 0; background: none; font: inherit; color: var(--text); text-align: left; cursor: pointer; padding: 0; }
  .tt small { color: var(--muted); font-size: 12.5px; margin-top: 2px; }
  .field { font-size: 11px; color: var(--muted); border: 1px solid var(--surface-3); padding: 1px 7px; border-radius: 999px; flex: none; }
  .date { font-size: 12.5px; color: var(--muted); font-variant-numeric: tabular-nums; }
  .todo-list { max-width: 720px; border-top: 1px solid var(--text); }
  .todo-list .row { cursor: default; }
  .todo-list .check { width: 20px; height: 20px; border: 1.5px solid var(--muted); border-radius: 2px; background: none; flex: none; cursor: pointer; padding: 0; }
  .todo-list .check:hover { border-color: var(--text); background: var(--surface-2); }
  .pick { display: flex; flex-direction: column; gap: 14px; }
  .pick-row { display: grid; grid-template-columns: 64px 1fr; gap: 10px; align-items: start; }
  .lbl { font-size: 13px; color: var(--muted); padding-top: 6px; }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .opt { border: 1px solid var(--surface-3); background: none; color: var(--text); font: inherit; font-size: 13px; padding: 5px 11px; border-radius: 999px; cursor: pointer; }
  .opt.on { background: var(--text); color: var(--bg); border-color: var(--text); }
  .shuffle { align-self: flex-start; }
  .ideas { border-top: 1px solid var(--text); }
  .idea { display: flex; align-items: center; gap: 10px; padding: 10px 2px; border-bottom: 1px dashed var(--border); }
  .idea .tt { cursor: default; }
  .field-row { display: flex; flex-direction: column; gap: 4px; margin-bottom: 12px; }
  .input.big { font-size: 17px; font-weight: 600; }
  .cats { margin-bottom: 14px; }
  .did { gap: 8px; margin-bottom: 12px; }
  .photo-row { display: flex; align-items: center; gap: 12px; }
  .photo-row img { width: 96px; height: 96px; object-fit: cover; border-radius: 3px; }
</style>
