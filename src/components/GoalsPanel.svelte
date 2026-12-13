<script lang="ts">
  import { Pencil, Plus, Trash, X } from '@lucide/svelte';
  import TodoItem from '../pages/TodoItem.svelte';
  import DeadlinePicker from './DeadlinePicker.svelte';
  import { api, type Todo, type TodoGroup } from '../lib/api';
  import { today } from '../lib/dates';
  import { mutate } from '../lib/state.svelte';
  import { t } from '../lib/i18n.svelte';

  let {
    all,
    groups,
    showDone,
    onedit,
  }: { all: Todo[]; groups: Map<number, TodoGroup>; showDone: boolean; onedit: (t: Todo) => void } = $props();

  let pinTitle = $state('');
  let goalTitle = $state('');
  let goalDue = $state<string | null>(null);
  let goalTime = $state<string | null>(null);
  let stepTitles = $state<Record<number, string>>({});

  const todayStr = today();
  const pins = $derived(all.filter((x) => x.kind === 'pin'));
  const goals = $derived(all.filter((x) => x.kind === 'goal'));
  const open = $derived(goals.filter((g) => !g.done));
  const achieved = $derived(goals.filter((g) => g.done));
  const children = $derived.by(() => {
    const map = new Map<number, Todo[]>();
    for (const x of all) if (x.parent_id !== null) map.set(x.parent_id, [...(map.get(x.parent_id) ?? []), x]);
    return map;
  });
  const steps = (g: Todo) =>
    (children.get(g.id) ?? []).slice().sort((a, b) => Number(a.done) - Number(b.done) || (a.due ?? '9999').localeCompare(b.due ?? '9999'));

  function daysLeft(due: string) {
    const ms = new Date(due + 'T00:00').getTime() - new Date(todayStr + 'T00:00').getTime();
    return Math.round(ms / 86_400_000);
  }

  async function addPin() {
    const title = pinTitle.trim();
    if (!title) return;
    pinTitle = '';
    const id = await mutate(api.addTodo(null, null, title));
    if (id !== undefined) await mutate(api.setTodoKind(id, 'pin'));
  }

  async function addGoal() {
    const title = goalTitle.trim();
    if (!title) return;
    const due = goalDue;
    goalTitle = '';
    goalDue = null;
    goalTime = null;
    const id = await mutate(api.addTodo(null, null, title, due));
    if (id !== undefined) await mutate(api.setTodoKind(id, 'goal'));
  }

  async function addStep(g: Todo) {
    const title = (stepTitles[g.id] ?? '').trim();
    if (!title) return;
    stepTitles[g.id] = '';
    await mutate(api.addTodo(g.group_id, g.id, title));
  }
</script>

<div class="goals">
  <section class="block">
    <h3>{t('gl.keep')}</h3>
    {#each pins as p (p.id)}
      <div class="pin">
        <span class="mark"></span>
        <button class="pin-title" onclick={() => onedit(p)}>{p.title}</button>
        <button class="icon-btn" onclick={() => mutate(api.deleteTodo(p.id), t('todo.deleted'))} title={t('common.delete')}><X size={15} /></button>
      </div>
    {/each}
    <input class="input line" placeholder={t('gl.keepPlaceholder')} bind:value={pinTitle} onkeydown={(e) => e.key === 'Enter' && addPin()} />
  </section>

  <section class="block">
    <h3>{t('gl.inProgress')} <small>{open.length}</small></h3>
    <div class="new-goal">
      <span class="plus"><Plus size={18} /></span>
      <input class="input" placeholder={t('gl.newPlaceholder')} bind:value={goalTitle} onkeydown={(e) => e.key === 'Enter' && addGoal()} />
      <div class="due"><DeadlinePicker bind:due={goalDue} bind:time={goalTime} compact /></div>
    </div>
    {#each open as g (g.id)}
      {@render goalCard(g)}
    {:else}
      <p class="muted small empty">{t('gl.empty')}</p>
    {/each}
  </section>

  {#if achieved.length}
    <details class="block achieved">
      <summary>{t('gl.achieved')} <small>{achieved.length}</small></summary>
      {#each achieved as g (g.id)}
        {@render goalCard(g)}
      {/each}
    </details>
  {/if}
</div>

{#snippet goalCard(g: Todo)}
  {@const st = steps(g)}
  {@const done = st.filter((x) => x.done).length}
  {@const pct = st.length ? Math.round((done / st.length) * 100) : g.done ? 100 : 0}
  <div class="goal" class:done={g.done}>
    <div class="gh">
      <input type="checkbox" class="check" checked={g.done} onchange={(e) => mutate(api.setTodoDone(g.id, e.currentTarget.checked))} title={t('gl.done')} />
      <button class="gtitle" onclick={() => onedit(g)}>{g.title}</button>
      {#if st.length}<span class="pct">{done}/{st.length}</span>{/if}
      <button class="icon-btn" onclick={() => onedit(g)} title={t('common.edit')}><Pencil size={14} /></button>
      <button class="icon-btn danger" onclick={() => mutate(api.deleteTodo(g.id), t('todo.deletedWithSubs'))} title={t('common.delete')}><Trash size={14} /></button>
    </div>
    {#if g.due}
      {@const left = daysLeft(g.due)}
      <div class="gmeta">~ {g.due.replaceAll('-', '.')}{#if !g.done} · {left >= 0 ? t('gl.daysLeft', { n: left }) : t('gl.overdue')}{/if}</div>
    {/if}
    <div class="gbar"><i style:width="{pct}%"></i></div>
    <div class="steps">
      {#each st.filter((x) => showDone || !x.done) as s (s.id)}
        <TodoItem todo={s} {children} {groups} {showDone} showGroup={false} {onedit} />
      {/each}
      {#if !g.done}
        <input
          class="input line step-input"
          placeholder={t('gl.stepPlaceholder')}
          value={stepTitles[g.id] ?? ''}
          oninput={(e) => (stepTitles[g.id] = e.currentTarget.value)}
          onkeydown={(e) => e.key === 'Enter' && addStep(g)}
        />
      {/if}
    </div>
  </div>
{/snippet}

<style>
  .goals { display: flex; flex-direction: column; gap: 22px; }
  .block h3, .achieved summary { display: flex; align-items: baseline; gap: 6px; font-size: 15px; font-weight: 800; margin: 0 0 6px; padding-bottom: 6px; border-bottom: 1px solid var(--text); }
  .block h3 small, .achieved summary small { color: var(--muted); font-weight: 500; font-size: 12px; }
  .achieved summary { cursor: pointer; list-style: none; }
  .achieved summary::-webkit-details-marker { display: none; }
  .pin { display: flex; align-items: center; gap: 10px; padding: 8px 4px; border-bottom: 1px dashed var(--border); }
  .pin .mark { width: 6px; height: 6px; background: var(--text); flex: none; }
  .pin-title { flex: 1; text-align: left; background: none; border: 0; font: inherit; color: var(--text); padding: 0; cursor: text; }
  .input.line { background: transparent; border: 0; border-bottom: 1px dashed var(--border); border-radius: 0; padding: 9px 4px; width: 100%; }
  .input.line:focus { border-bottom-color: var(--text); box-shadow: none; }
  .new-goal { display: flex; align-items: center; gap: 8px; margin: 4px 0 10px; }
  .new-goal .plus { color: var(--muted); display: grid; place-items: center; }
  .new-goal .input { flex: 1; }
  .empty { padding: 6px 4px; }
  .goal { padding: 12px 4px 8px; border-top: 1px solid var(--border); }
  .goal .gh { display: flex; align-items: center; gap: 10px; }
  .gtitle { flex: 1; text-align: left; background: none; border: 0; font: inherit; font-size: 15.5px; font-weight: 700; color: var(--text); padding: 0; cursor: pointer; }
  .goal.done .gtitle { color: var(--faint); text-decoration: line-through; }
  .pct { font-size: 12px; font-weight: 700; color: var(--muted); font-variant-numeric: tabular-nums; }
  .gmeta { font-size: 12px; color: var(--muted); margin: 2px 0 0 30px; }
  .gbar { height: 4px; background: var(--border); margin: 8px 0 6px 30px; }
  .gbar i { display: block; height: 100%; background: var(--text); }
  .steps { margin-left: 18px; }
  .step-input { font-size: 13.5px; margin-left: 12px; width: calc(100% - 12px); }
</style>
