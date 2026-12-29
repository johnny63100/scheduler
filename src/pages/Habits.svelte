<script lang="ts">
  // Habits: a week of stamps per habit, today's checklist, a year at a glance, and per-habit stats.
  import { Check, ChevronLeft, ChevronRight, Minus, Plus } from '@lucide/svelte';
  import Modal from '../components/Modal.svelte';
  import ConfirmButton from '../components/ConfirmButton.svelte';
  import Select from '../components/Select.svelte';
  import { api, type HabitLog, type Routine, type TodoGroup } from '../lib/api';
  import { PALETTE, hex } from '../lib/colors';
  import { addDays, parseYmd, today, weekdayNames } from '../lib/dates';
  import { colorOf, countOn, countsOf, isDueOn, doneOn, mondayOf, statsOf } from '../lib/habits';
  import { data, load, mutate } from '../lib/state.svelte';
  import { EXERCISES, healthLists, loadHealthLists } from '../lib/health.svelte';
  import { onMount } from 'svelte';
  import { t } from '../lib/i18n.svelte';

  type View = 'week' | 'today' | 'overall' | 'stats';
  let view = $state<View>('week');
  let habits = $state<Routine[]>([]);
  let groups = $state<TodoGroup[]>([]);
  let logs = $state<HabitLog[]>([]);
  let groupFilter = $state<number | 'all'>('all');
  let weekStart = $state(mondayOf(today()));
  let statsId = $state<number | null>(null);
  let editing = $state<Routine | null>(null);
  let counting = $state<{ h: Routine; day: string } | null>(null);
  let dragFrom = $state<number | null>(null);
  let dragOver = $state<number | null>(null);

  /** Puts the dragged habit where the one it was dropped on is. */
  async function drop(target: number) {
    const from = dragFrom;
    dragFrom = dragOver = null;
    if (from === null || from === target) return;
    const ids = habits.map((h) => h.id).filter((id) => id !== from);
    const at = ids.indexOf(target);
    const down = habits.findIndex((h) => h.id === from) < habits.findIndex((h) => h.id === target);
    ids.splice(down ? at + 1 : at, 0, from);
    habits = ids.map((id) => habits.find((h) => h.id === id)!);
    await mutate(api.reorderRoutines(ids));
  }

  const todayStr = $derived((data.version, today()));
  $effect(() => {
    data.version;
    const to = today();
    Promise.all([
      load(api.routines(), []),
      load(api.todoGroups(), []),
      load(api.habitLogs(addDays(to, -371), to), []),
    ]).then(([h, g, l]) => {
      habits = h;
      groups = g;
      logs = l;
    });
  });

  const counts = $derived(countsOf(logs));
  const usedGroups = $derived(groups.filter((g) => habits.some((h) => h.group_id === g.id)));
  const shown = $derived(habits.filter((h) => groupFilter === 'all' || h.group_id === groupFilter));
  const active = $derived(shown.filter((h) => h.active));
  const dueToday = $derived(active.filter((h) => isDueOn(h, todayStr)));
  const doneToday = $derived(dueToday.filter((h) => doneOn(counts, h, todayStr)).length);
  const dayNames = $derived(weekdayNames('short'));
  const weekDays = $derived(Array.from({ length: 7 }, (_, i) => addDays(weekStart, i)));
  const statsHabit = $derived(habits.find((h) => h.id === statsId) ?? active[0] ?? habits[0]);
  const c = (h: Routine) => hex(colorOf(h, groups));

  const WEEKDAYS = [1, 2, 3, 4, 5];
  const same = (a: number[], b: number[]) => a.length === b.length && a.every((x) => b.includes(x));
  function daysLabel(days: number[]) {
    if (!days.length || days.length === 7) return t('routine.everyDay');
    if (same(days, WEEKDAYS)) return t('routine.weekdays');
    if (same(days, [0, 6])) return t('routine.weekend');
    return [...days].sort((a, b) => ((a + 6) % 7) - ((b + 6) % 7)).map((d) => dayNames[(d + 6) % 7]).join(' ');
  }
  const goalLabel = (h: Routine) => (h.target > 1 ? `${h.target}${h.unit ? ' ' + h.unit : t('hb.unitTimes')}` : '');

  async function setCount(h: Routine, day: string, count: number) {
    count = Math.max(0, Math.min(999, count));
    // Show it at once; the reload after saving brings the stored value.
    logs = [...logs.filter((l) => !(l.habit_id === h.id && l.day === day)), ...(count ? [{ habit_id: h.id, day, count }] : [])];
    await mutate(api.setHabitCount(h.id, day, count));
  }
  function tap(h: Routine, day: string) {
    if (day > todayStr) return;
    if (h.target > 1) counting = { h, day };
    else setCount(h, day, countOn(counts, h.id, day) ? 0 : 1);
  }

  onMount(() => { if (!healthLists.loaded) loadHealthLists(); });

  // ---- what a tick also logs in 식단·운동
  type Link = { type?: string; id?: number; kind?: string; minutes?: number };
  const linkOf = (h: Routine): Link => { try { return JSON.parse(h.link || '{}') ?? {}; } catch { return {}; } };
  const linkKey = (l: Link) => (l.type === 'routine' ? `routine:${l.id}` : l.type === 'exercise' ? `ex:${l.kind}` : l.type === 'water' ? 'water' : '');
  const linkOptions = $derived([
    { value: '', label: t('hb.linkNone') },
    { value: 'water', label: t('hb.linkWater') },
    ...healthLists.routines.map((r) => ({ value: `routine:${r.id}`, label: `${t('hb.linkRoutine')} · ${r.name}` })),
    ...EXERCISES.map((e) => ({ value: `ex:${e.id}`, label: `${t('hb.linkExercise')} · ${t(e.label)}` })),
  ]);
  function setLink(v: string) {
    if (!editing) return;
    const old = linkOf(editing);
    editing.link = !v ? '' : v === 'water' ? JSON.stringify({ type: 'water' })
      : v.startsWith('routine:') ? JSON.stringify({ type: 'routine', id: Number(v.slice(8)) })
      : JSON.stringify({ type: 'exercise', kind: v.slice(3), minutes: old.minutes ?? 60 });
  }
  function setLinkMinutes(m: number) {
    if (!editing) return;
    editing.link = JSON.stringify({ ...linkOf(editing), minutes: Math.max(1, Math.round(m) || 60) });
  }

  const blank = (): Routine => ({
    id: 0, title: '', group_id: groupFilter === 'all' ? null : groupFilter, weekdays: [], active: true, created_at: 0,
    color: PALETTE[habits.length % PALETTE.length].value, target: 1, unit: '', position: 0, link: '',
  });
  async function save() {
    const h = editing;
    if (!h || !h.title.trim()) return;
    const id = await mutate(api.saveRoutine({ ...h, title: h.title.trim(), target: Math.max(1, Math.round(Number(h.target) || 1)) }));
    if (id !== undefined) editing = null;
  }
  const toggleDay = (d: number) => {
    if (!editing) return;
    const cur = editing.weekdays.length ? editing.weekdays : [0, 1, 2, 3, 4, 5, 6];
    const next = cur.includes(d) ? cur.filter((x) => x !== d) : [...cur, d];
    editing.weekdays = next.length === 7 || !next.length ? [] : next;
  };

  /** Fill of a stamp: 0..1 of the day's target. */
  const fill = (h: Routine, day: string) => Math.min(1, countOn(counts, h.id, day) / Math.max(1, h.target));

  // ---- overall: the last 53 weeks, a column per week (Monday on top)
  const yearStart = $derived(addDays(mondayOf(todayStr), -52 * 7));
  const yearWeeks = $derived(Array.from({ length: 53 }, (_, w) => addDays(yearStart, w * 7)));

  // ---- stats charts
  const stats = $derived(statsHabit ? statsOf(counts, statsHabit, todayStr, 12) : null);
  const W = 520, H = 150, PAD = 26;
  const xAt = (i: number, n: number) => PAD + 14 + (i * (W - PAD - 36)) / Math.max(1, n - 1);
  const shortDay = (d: string) => `${parseYmd(d).getMonth() + 1}/${parseYmd(d).getDate()}`;
</script>

<div class="page">
  <div class="page-header">
    <div>
      <h1>{t('nav.habits')}</h1>
      <p class="sub">{t('hb.subtitle')}</p>
    </div>
    <span class="spacer"></span>
    <button class="btn primary" onclick={() => (editing = blank())}><Plus size={16} /> {t('hb.new')}</button>
  </div>

  <div class="tabs">
    {#each [['week', 'hb.week'], ['today', 'hb.today'], ['overall', 'hb.overall'], ['stats', 'hb.stats']] as [v, k] (v)}
      <button class:on={view === v} onclick={() => (view = v as View)}>{t(k as 'hb.week')}{#if v === 'today' && dueToday.length}<span class="n">{doneToday}/{dueToday.length}</span>{/if}</button>
    {/each}
    <span class="spacer"></span>
    {#if usedGroups.length && view !== 'stats'}
      <div class="gfilter">
        <button class="opt" class:on={groupFilter === 'all'} onclick={() => (groupFilter = 'all')}>{t('hb.all')}</button>
        {#each usedGroups as g (g.id)}
          <button class="opt" class:on={groupFilter === g.id} onclick={() => (groupFilter = g.id)}><i style:background={hex(g.color)}></i>{g.name}</button>
        {/each}
      </div>
    {/if}
  </div>

  {#if !habits.length}
    <p class="muted empty">{t('hb.empty')}</p>
  {:else if view === 'week'}
    <div class="weeknav">
      <button class="icon-btn" onclick={() => (weekStart = addDays(weekStart, -7))}><ChevronLeft size={16} /></button>
      <b>{weekStart === mondayOf(todayStr) ? t('hb.thisWeek') : `${shortDay(weekDays[0])} – ${shortDay(weekDays[6])}`}</b>
      <button class="icon-btn" onclick={() => (weekStart = addDays(weekStart, 7))} disabled={weekStart >= mondayOf(todayStr)}><ChevronRight size={16} /></button>
    </div>
    <div class="wtable">
      <div class="wrow head">
        <span></span>
        {#each weekDays as d, i (d)}<span class="dh" class:now={d === todayStr}>{dayNames[i]}<small>{parseYmd(d).getDate()}</small></span>{/each}
      </div>
      {#each shown as h (h.id)}
        <div class="wrow" class:paused={!h.active} class:drop-target={dragOver === h.id && dragFrom !== null && dragFrom !== h.id} class:dragging={dragFrom === h.id} style:--hc={c(h)}
          draggable="true" role="listitem"
          ondragstart={(e) => { dragFrom = h.id; e.dataTransfer?.setData('text/plain', String(h.id)); }}
          ondragover={(e) => { e.preventDefault(); dragOver = h.id; }}
          ondragleave={() => dragOver === h.id && (dragOver = null)}
          ondrop={(e) => { e.preventDefault(); drop(h.id); }}
          ondragend={() => { dragFrom = null; dragOver = null; }}>
          <button class="hname" title={t('hb.drag')} onclick={() => (editing = { ...h, weekdays: [...h.weekdays] })}>
            <b>{h.title}</b><small>{daysLabel(h.weekdays)}{h.target > 1 ? ` · ${goalLabel(h)}` : ''}{!h.active ? ` · ${t('hb.paused')}` : ''}</small>
          </button>
          {#each weekDays as d (d)}
            {@const f = fill(h, d)}
            <span class="dcell" class:now={d === todayStr}>
              <button class="stamp" class:full={f >= 1} class:off={!isDueOn(h, d)} class:future={d > todayStr} disabled={d > todayStr}
                style:--f={f} onclick={() => tap(h, d)} title={h.target > 1 ? `${countOn(counts, h.id, d)} / ${h.target}` : ''}>
                {#if f >= 1}<Check size={15} strokeWidth={3} />{:else if h.target > 1 && countOn(counts, h.id, d)}<em>{countOn(counts, h.id, d)}</em>{/if}
              </button>
            </span>
          {/each}
        </div>
      {/each}
    </div>
  {:else if view === 'today'}
    <div class="progress"><i style:width="{dueToday.length ? (doneToday / dueToday.length) * 100 : 0}%"></i></div>
    <p class="small muted pline">{t('hb.doneOf', { done: doneToday, total: dueToday.length })}</p>
    <div class="tlist">
      {#each dueToday as h (h.id)}
        {@const n = countOn(counts, h.id, todayStr)}
        {@const done = n >= h.target}
        <div class="trow" class:done style:--hc={c(h)}>
          <button class="tt" onclick={() => (h.target > 1 ? (counting = { h, day: todayStr }) : setCount(h, todayStr, done ? 0 : 1))}>{h.title}</button>
          {#if h.target > 1}
            <span class="cnt"><b>{n}</b> / {h.target}{h.unit ? ' ' + h.unit : ''}</span>
            <button class="icon-btn" onclick={() => setCount(h, todayStr, n - 1)} disabled={!n}><Minus size={15} /></button>
            <button class="icon-btn" onclick={() => setCount(h, todayStr, n + 1)}><Plus size={15} /></button>
          {:else}
            <button class="box" class:on={done} onclick={() => setCount(h, todayStr, done ? 0 : 1)} aria-label={t('hb.complete')}>{#if done}<Check size={15} strokeWidth={3} />{/if}</button>
          {/if}
        </div>
      {/each}
    </div>
    {@const rest = active.filter((h) => !isDueOn(h, todayStr))}
    {#if rest.length}
      <p class="small muted rest">{t('hb.restDay')} · {rest.map((h) => h.title).join(', ')}</p>
    {/if}
  {:else if view === 'overall'}
    <div class="ogrid">
      {#each shown as h (h.id)}
        {@const done = doneOn(counts, h, todayStr)}
        <div class="ocard" style:--hc={c(h)}>
          <div class="ohead">
            <button class="tt" onclick={() => { statsId = h.id; view = 'stats'; }}>{h.title}</button>
            <small class="muted">{t('hb.days_n', { n: statsOf(counts, h, todayStr, 1).total })}</small>
            {#if isDueOn(h, todayStr) && h.active}
              <button class="box" class:on={done} onclick={() => tap(h, todayStr)} aria-label={t('hb.complete')}>{#if done}<Check size={14} strokeWidth={3} />{/if}</button>
            {/if}
          </div>
          <div class="heat">
            {#each yearWeeks as w (w)}
              <div class="hcol">
                {#each Array(7) as _, i (i)}
                  {@const d = addDays(w, i)}
                  <i class:future={d > todayStr} style:--f={d > todayStr ? 0 : fill(h, d)} title={d}></i>
                {/each}
              </div>
            {/each}
          </div>
        </div>
      {/each}
    </div>
  {:else if statsHabit && stats}
    <div class="schips">
      {#each habits as h (h.id)}
        <button class="opt" class:on={h.id === statsHabit.id} onclick={() => (statsId = h.id)}><i style:background={c(h)}></i>{h.title}</button>
      {/each}
    </div>
    <div class="tiles" style:--hc={c(statsHabit)}>
      <div><b>{stats.current}</b><span>{t('hb.current')}</span></div>
      <div><b>{stats.best}</b><span>{t('hb.best')}</span></div>
      <div><b>{stats.total}</b><span>{t('hb.totalDays')}</span></div>
      <div><b>{stats.rate}<small>%</small></b><span>{t('hb.rate')}</span></div>
    </div>
    <div class="charts" style:--hc={c(statsHabit)}>
      <section>
        <h3>{t('hb.weekly')}</h3>
        <svg viewBox="0 0 {W} {H + 22}">
          {#each [0, 7] as v (v)}<line x1={PAD} x2={W - 4} y1={H - (v / 7) * (H - 10)} y2={H - (v / 7) * (H - 10)} class="grid" /><text x="4" y={H - (v / 7) * (H - 10) + 4}>{v}</text>{/each}
          {#each stats.weeks as w, i (w.start)}
            {@const bw = (W - PAD - 36) / stats.weeks.length - 8}
            <rect x={xAt(i, stats.weeks.length) - bw / 2} y={H - (w.done / 7) * (H - 10)} width={bw} height={(w.done / 7) * (H - 10)} class="bar" />
            {#if i % 2 === stats.weeks.length % 2 || i === stats.weeks.length - 1}<text x={xAt(i, stats.weeks.length)} y={H + 16} text-anchor="middle">{shortDay(w.start)}</text>{/if}
          {/each}
        </svg>
      </section>
      <section>
        <h3>{t('hb.weeklyRate')}</h3>
        <svg viewBox="0 0 {W} {H + 22}">
          {#each [0, 50, 100] as v (v)}<line x1={PAD} x2={W - 4} y1={H - (v / 100) * (H - 10)} y2={H - (v / 100) * (H - 10)} class="grid" /><text x="0" y={H - (v / 100) * (H - 10) + 4}>{v}</text>{/each}
          <polyline class="line" points={stats.weeks.map((w, i) => `${xAt(i, stats.weeks.length)},${H - (w.rate / 100) * (H - 10)}`).join(' ')} />
          {#each stats.weeks as w, i (w.start)}
            <circle cx={xAt(i, stats.weeks.length)} cy={H - (w.rate / 100) * (H - 10)} r="3" class="pt" />
            {#if i % 2 === stats.weeks.length % 2 || i === stats.weeks.length - 1}<text x={xAt(i, stats.weeks.length)} y={H + 16} text-anchor="middle">{shortDay(w.start)}</text>{/if}
          {/each}
        </svg>
      </section>
    </div>
  {/if}
</div>

{#if counting}
  {@const h = counting.h}
  {@const day = counting.day}
  {@const n = countOn(counts, h.id, day)}
  <Modal title={h.title} onclose={() => (counting = null)} width={380}>
    <div class="counter" style:--hc={c(h)}>
      <p class="muted small">{day === todayStr ? t('hb.today') : shortDay(day)} · {t('hb.target')} {h.target}{h.unit ? ' ' + h.unit : ''}</p>
      <div class="crow">
        <button class="btn" onclick={() => setCount(h, day, n - 1)} disabled={!n}><Minus size={18} /></button>
        <div class="ring" style:--f={Math.min(1, n / h.target)}><b>{n}</b></div>
        <button class="btn" onclick={() => setCount(h, day, n + 1)}><Plus size={18} /></button>
      </div>
      <button class="btn ghost done-btn" onclick={() => { setCount(h, day, Math.max(n, h.target)); counting = null; }}><Check size={15} /> {t('hb.complete')}</button>
    </div>
  </Modal>
{/if}

{#if editing}
  <Modal title={editing.id ? t('hb.edit') : t('hb.new')} onclose={() => (editing = null)} width={480}>
    <div class="field-row">
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input big" placeholder={t('hb.name')} bind:value={editing.title} autofocus onkeydown={(e) => e.key === 'Enter' && !e.isComposing && save()} />
    </div>
    <div class="field-row"><span class="small muted">{t('hb.color')}</span>
      <div class="swatches">
        {#each PALETTE as p (p.value)}<button class="sw" class:on={editing.color === p.value} style:background={hex(p.value)} onclick={() => editing && (editing.color = p.value)} aria-label={p.name}></button>{/each}
      </div>
    </div>
    <div class="field-row"><span class="small muted">{t('hb.days')}</span>
      <div class="days">
        <button class="opt" class:on={!editing.weekdays.length} onclick={() => editing && (editing.weekdays = [])}>{t('routine.everyDay')}</button>
        {#each dayNames as n, i (i)}
          {@const d = (i + 1) % 7}
          <button class="opt day" class:on={!editing.weekdays.length || editing.weekdays.includes(d)} onclick={() => toggleDay(d)}>{n}</button>
        {/each}
      </div>
    </div>
    <div class="two">
      <div class="field-row"><label class="small muted" for="hb-target">{t('hb.target')}</label><input id="hb-target" class="input" type="number" min="1" max="99" bind:value={editing.target} /></div>
      <div class="field-row"><label class="small muted" for="hb-unit">{t('hb.unit')}</label><input id="hb-unit" class="input" placeholder={t('hb.unitPh')} bind:value={editing.unit} disabled={editing.target <= 1} /></div>
    </div>
    <div class="field-row"><span class="small muted">{t('hb.group')}</span>
      <Select bind:value={editing.group_id} label={t('hb.group')} options={[{ value: null as number | null, label: t('todo.ungrouped') }, ...groups.map((g) => ({ value: g.id as number | null, label: g.name, color: hex(g.color) }))]} />
    </div>
    {@const lk = linkOf(editing)}
    <div class="two">
      <div class="field-row"><span class="small muted">{t('hb.link')}</span>
        <Select value={linkKey(lk)} label={t('hb.link')} options={linkOptions} onchange={setLink} />
      </div>
      {#if lk.type === 'exercise'}
        <div class="field-row"><label class="small muted" for="hb-min">{t('hb.linkMinutes')}</label><input id="hb-min" class="input" type="number" min="1" max="600" value={lk.minutes ?? 60} onchange={(e) => setLinkMinutes(Number(e.currentTarget.value))} /></div>
      {/if}
    </div>
    {#if lk.type}<p class="small muted hint-link">{lk.type === 'water' ? t('hb.linkWaterHint') : t('hb.linkWorkoutHint')}</p>{/if}
    {#if editing.id}<label class="row act"><input type="checkbox" class="switch" bind:checked={editing.active} /> {t('hb.active')}</label>{/if}
    {#snippet footer()}
      {#if editing?.id}<ConfirmButton onconfirm={() => editing && mutate(api.deleteRoutine(editing.id)).then(() => (editing = null))} />{/if}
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
  .tabs .n { font-weight: 500; color: var(--muted); margin-left: 5px; font-variant-numeric: tabular-nums; }
  .gfilter, .schips { display: flex; gap: 6px; flex-wrap: wrap; padding-bottom: 6px; }
  .schips { margin-bottom: 16px; }
  .opt { border: 1px solid var(--surface-3); background: none; color: var(--text); font: inherit; font-size: 13px; padding: 4px 11px; border-radius: 999px; cursor: pointer; display: inline-flex; align-items: center; gap: 6px; }
  .opt i { width: 8px; height: 8px; border-radius: 50%; }
  .opt.on { background: var(--text); color: var(--bg); border-color: var(--text); }
  .empty { margin-top: 6px; }

  .weeknav { display: flex; align-items: center; gap: 6px; margin: -6px 0 10px; font-variant-numeric: tabular-nums; }
  .weeknav b { min-width: 92px; text-align: center; font-size: 14px; }
  .wtable { max-width: 860px; border-top: 1px solid var(--text); }
  .wrow { display: grid; grid-template-columns: minmax(160px, 1fr) repeat(7, 56px); align-items: center; border-bottom: 1px dashed var(--border); min-height: 54px; }
  .wrow.head { min-height: 40px; border-bottom: 1px solid var(--border); }
  .wrow.paused { opacity: .5; }
  .wrow:not(.head) { cursor: grab; }
  .wrow.dragging { opacity: .4; }
  .wrow.drop-target { box-shadow: inset 0 2px 0 var(--text); }
  .dh { text-align: center; font-size: 12px; color: var(--muted); display: flex; flex-direction: column; line-height: 1.25; }
  .dh small { font-size: 11px; color: var(--faint); }
  .dh.now { color: var(--text); font-weight: 700; }
  .hname { border: 0; background: none; font: inherit; color: var(--text); text-align: left; cursor: pointer; padding: 8px 10px 8px 12px; display: flex; flex-direction: column; box-shadow: inset 3px 0 0 var(--hc); }
  .hname b { font-size: 14.5px; font-weight: 600; }
  .hname small { font-size: 12px; color: var(--muted); margin-top: 1px; }
  .dcell { display: grid; place-items: center; align-self: stretch; }
  .dcell.now { background: color-mix(in srgb, var(--hc) 18%, transparent); }
  .stamp { width: 32px; height: 32px; border-radius: 50%; border: 1.5px solid color-mix(in srgb, var(--hc) 70%, var(--text)); padding: 0; cursor: pointer; display: grid; place-items: center;
    background: conic-gradient(var(--hc) calc(var(--f) * 360deg), transparent 0); color: color-mix(in srgb, var(--hc) 25%, var(--text)); }
  .stamp em { font-style: normal; font-size: 11px; font-weight: 700; background: var(--bg); border-radius: 50%; width: 20px; height: 20px; display: grid; place-items: center; }
  .stamp.full { background: var(--hc); }
  .stamp.off:not(.full) { border-style: dashed; border-color: var(--surface-3); }
  .stamp.future { opacity: .35; cursor: default; }
  .stamp:not(:disabled):hover { transform: scale(1.06); }

  .progress { height: 5px; background: var(--border); max-width: 420px; }
  .progress i { display: block; height: 100%; background: var(--text); transition: width .2s; }
  .pline { margin: 6px 0 14px; }
  .tlist { max-width: 640px; display: flex; flex-direction: column; gap: 6px; }
  .trow { display: flex; align-items: center; gap: 8px; padding: 6px 10px 6px 14px; background: color-mix(in srgb, var(--hc) 38%, transparent); box-shadow: inset 3px 0 0 color-mix(in srgb, var(--hc) 70%, var(--text)); border-radius: 2px; min-height: 48px; }
  .trow.done { background: color-mix(in srgb, var(--hc) 16%, transparent); }
  .trow.done .tt { text-decoration: line-through; color: var(--muted); }
  .tt { flex: 1; min-width: 0; border: 0; background: none; font: inherit; font-size: 15px; color: var(--text); text-align: left; cursor: pointer; padding: 0; }
  .cnt { font-size: 13px; color: var(--muted); font-variant-numeric: tabular-nums; margin-right: 4px; }
  .cnt b { color: var(--text); font-size: 15px; }
  .box { width: 24px; height: 24px; border: 1.5px solid color-mix(in srgb, var(--hc) 60%, var(--text)); border-radius: 2px; background: var(--bg); padding: 0; display: grid; place-items: center; cursor: pointer; color: var(--bg); flex: none; }
  .box.on { background: var(--text); border-color: var(--text); }
  .rest { margin-top: 16px; }

  .ogrid { display: grid; grid-template-columns: repeat(auto-fill, minmax(420px, 1fr)); gap: 14px; }
  .ocard { border: 1px solid var(--border); border-top: 3px solid var(--hc); padding: 12px 14px 14px; background: var(--surface); }
  .ohead { display: flex; align-items: center; gap: 10px; margin-bottom: 10px; }
  .ohead .tt { font-weight: 600; }
  .heat { display: flex; gap: 2px; }
  .hcol { display: flex; flex-direction: column; gap: 2px; flex: 1; }
  .hcol i { aspect-ratio: 1; border-radius: 1px; background: color-mix(in srgb, var(--hc) calc(var(--f) * 100%), var(--surface-2)); }
  .hcol i.future { background: transparent; }

  .tiles { display: grid; grid-template-columns: repeat(4, 1fr); gap: 10px; max-width: 860px; }
  .tiles div { border: 1px solid var(--border); border-left: 3px solid var(--hc); padding: 12px 14px; display: flex; flex-direction: column; background: var(--surface); }
  .tiles b { font-size: 26px; font-weight: 700; font-variant-numeric: tabular-nums; }
  .tiles b small { font-size: 15px; margin-left: 1px; }
  .tiles span { font-size: 12.5px; color: var(--muted); }
  .charts { display: grid; grid-template-columns: 1fr 1fr; gap: 14px; max-width: 860px; margin-top: 14px; }
  @media (max-width: 1000px) { .charts { grid-template-columns: 1fr; } .tiles { grid-template-columns: 1fr 1fr; } }
  .charts section { border: 1px solid var(--border); padding: 12px 14px 8px; background: var(--surface); }
  .charts h3 { font-size: 13px; font-weight: 600; margin: 0 0 6px; }
  svg { width: 100%; display: block; }
  svg text { font-size: 10px; fill: var(--muted); font-family: inherit; }
  svg .grid { stroke: var(--border); stroke-dasharray: 2 3; }
  svg .bar { fill: var(--hc); stroke: color-mix(in srgb, var(--hc) 60%, var(--text)); stroke-width: 1; }
  svg .line { fill: none; stroke: color-mix(in srgb, var(--hc) 55%, var(--text)); stroke-width: 2; }
  svg .pt { fill: var(--surface); stroke: color-mix(in srgb, var(--hc) 55%, var(--text)); stroke-width: 1.5; }

  .counter { display: flex; flex-direction: column; align-items: center; gap: 18px; padding: 4px 0 6px; }
  .crow { display: flex; align-items: center; gap: 22px; }
  .crow .btn { width: 52px; height: 52px; justify-content: center; padding: 0; }
  .ring { width: 120px; height: 120px; border-radius: 50%; display: grid; place-items: center;
    background: radial-gradient(closest-side, var(--surface) 84%, transparent 85%), conic-gradient(color-mix(in srgb, var(--hc) 70%, var(--text)) calc(var(--f) * 360deg), var(--surface-2) 0); }
  .ring b { font-size: 38px; font-weight: 700; font-variant-numeric: tabular-nums; }
  .done-btn { font-weight: 600; }

  .field-row { display: flex; flex-direction: column; gap: 6px; margin-bottom: 14px; }
  .input.big { font-size: 17px; font-weight: 600; }
  .swatches, .days { display: flex; gap: 6px; flex-wrap: wrap; }
  .sw { width: 26px; height: 26px; border-radius: 50%; border: 1px solid color-mix(in srgb, var(--text) 12%, transparent); cursor: pointer; padding: 0; }
  .sw.on { box-shadow: 0 0 0 2px var(--bg), 0 0 0 4px var(--text); }
  .opt.day { width: 36px; justify-content: center; padding: 4px 0; }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .act { gap: 8px; }
  .hint-link { margin: -6px 0 14px; }
</style>
