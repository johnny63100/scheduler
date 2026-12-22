<script lang="ts">
  import Select from '../components/Select.svelte';
  import { onMount } from 'svelte';
  import {
    BookOpenCheck, Brush, CalendarDays, CreditCard, ChevronLeft, ChevronRight, CopyPlus, HandCoins, Pencil, PiggyBank, Plus, Scale, Settings2, Shapes, Trash, TrendingDown, TrendingUp, Wallet,
  } from '@lucide/svelte';
  import Modal from '../components/Modal.svelte';
  import DateField from '../components/DateField.svelte';
  import StatCard from '../components/StatCard.svelte';
  import BarChart from '../components/BarChart.svelte';
  import BudgetView from '../components/BudgetView.svelte';
  import MoneyCalendar from '../components/MoneyCalendar.svelte';
  import YearReview from '../components/YearReview.svelte';
  import CategoryManager from '../components/CategoryManager.svelte';
  import ConfirmButton from '../components/ConfirmButton.svelte';
  import { api, type Commission, type Expense, type ExpenseKind, type Installment } from '../lib/api';
  import { commissionFocus, netPayment } from '../lib/commissions.svelte';
  import { addMonths, fmt, monthStart, parseYmd, range, today } from '../lib/dates';
  import {
    CURRENCIES, categoriesFor, categoryOf, countsInStats, currencySymbol, expenseSettings, fmtMoney, fmtMoneyShort,
    categoryBudgetTotal, loadExpenseSettings, monthlyBudget, saveExpenseSettings, installmentPayments, INSTALLMENT_DAY,
  } from '../lib/expenses.svelte';
  import { t } from '../lib/i18n.svelte';
  import { openMenu } from '../lib/menu.svelte';
  import { data, load, mutate, toast, ui } from '../lib/state.svelte';

  let month = $state(monthStart(today()));
  let expenses = $state<Expense[]>([]);
  let lastMonth = $state<Expense[]>([]);
  let editing = $state<Expense | null>(null);
  let settingsOpen = $state(false);
  let settingsForm = $state({ currency: '', budget: '', linkCommissions: true });
  let commissions = $state<Commission[]>([]);
  /** Records (history and quick add) or budget targets. */
  let view = $state<'records' | 'budget' | 'calendar' | 'year'>('records');
  let categoriesOpen = $state(false);

  // Quick-add form: spending or income.
  let kind = $state<ExpenseKind>('expense');
  let amount = $state('');
  let category = $state('food');
  function setKind(k: ExpenseKind) {
    kind = k;
    category = categoriesFor(k)[0].id;
  }
  let date = $state(today());
  let note = $state('');
  /** Quick add as a card installment: the amount is the whole price, paid over `instMonths` months. */
  let instOn = $state(false);
  let instMonths = $state('3');
  let plans = $state<Installment[]>([]);
  let askRemove = $state<string | null>(null);
  $effect(() => {
    data.version;
    api.installments().then((p) => (plans = p)).catch(() => {});
  });
  const instPreview = $derived.by(() => {
    const total = Number(amount), months = Math.round(Number(instMonths));
    if (!instOn || !(total > 0) || !(months >= 2 && months <= 60)) return null;
    const pays = installmentPayments({ total, months, bought: date || today() });
    return { each: pays[pays.length - 1].amount, last: pays[pays.length - 1].date };
  });
  /** Plans still being paid, with how far along they are. */
  const activePlans = $derived(
    plans
      .map((p) => {
        const pays = installmentPayments(p);
        const done = pays.filter((x) => p.posted?.[x.month]).length;
        const left = pays.filter((x) => !p.posted?.[x.month]).reduce((s, x) => s + x.amount, 0);
        return { p, done, left, each: pays[pays.length - 1].amount, next: pays.find((x) => !p.posted?.[x.month]) };
      })
      .filter((x) => x.done < x.p.months),
  );
  async function removePlan(p: Installment) {
    await mutate(api.removeInstallment(p.id), t('ex.instRemoved', { name: p.name }));
  }
  let amountInput = $state<HTMLInputElement>();

  const daysInMonth = $derived(new Date(parseYmd(month).getFullYear(), parseYmd(month).getMonth() + 1, 0).getDate());
  const monthEnd = $derived(month.slice(0, 8) + String(daysInMonth).padStart(2, '0'));

  onMount(() => {
    if (!expenseSettings.loaded) loadExpenseSettings();
  });

  $effect(() => {
    data.version;
    const [from, to] = [month, monthEnd];
    load(api.expensesBetween(from, to), []).then((e) => (expenses = e));
    const prev = addMonths(from, -1);
    const prevEnd = new Date(parseYmd(prev).getFullYear(), parseYmd(prev).getMonth() + 1, 0).getDate();
    load(api.expensesBetween(prev, prev.slice(0, 8) + String(prevEnd).padStart(2, '0')), []).then((e) => (lastMonth = e));
    load(api.commissions(), []).then((c) => (commissions = c));
  });

  // Categories marked "not in stats" (e.g. paying for friends, being paid back) stay in the list but out of every total.
  const spending = $derived(expenses.filter((e) => e.kind !== 'income' && countsInStats(e.category)));
  const incomes = $derived(expenses.filter((e) => e.kind === 'income' && countsInStats(e.category)));
  /**
   * Payments recorded in the commission manager, shown here as income after platform fees.
   * They are read from there (not copied), so the two never disagree; edit them over there.
   */
  type Linked = { key: string; date: string; amount: number; title: string; id: number };
  const linked = $derived<Linked[]>(
    expenseSettings.linkCommissions
      ? commissions.flatMap((c) =>
          c.payments
            .map((p, i) => ({ key: `c${c.id}-${i}`, date: p.date, amount: netPayment(c, p.amount), title: c.title, id: c.id }))
            .filter((p) => p.date >= month && p.date <= monthEnd && p.amount > 0),
        )
      : [],
  );
  const linkedTotal = $derived(linked.reduce((s, p) => s + p.amount, 0));
  const incomeTotal = $derived(incomes.reduce((s, x) => s + x.amount, 0) + linkedTotal);
  const total = $derived(spending.reduce((s, x) => s + x.amount, 0));
  const balance = $derived(incomeTotal - total);
  const isCurrentMonth = $derived(month === monthStart(today()));
  const daysSoFar = $derived(isCurrentMonth ? parseYmd(today()).getDate() : daysInMonth);
  // Compare with the same days of last month (e.g. Oct 1–7 vs Sep 1–7), not the whole month.
  const lastMonthSamePeriod = $derived(
    lastMonth.filter((e) => e.kind !== 'income' && countsInStats(e.category) && Number(e.date.slice(8)) <= daysSoFar).reduce((s, x) => s + x.amount, 0),
  );
  const change = $derived(lastMonthSamePeriod > 0 ? (total - lastMonthSamePeriod) / lastMonthSamePeriod : null);
  const budget = $derived(monthlyBudget());
  const budgetUsed = $derived(budget ? total / budget : 0);

  /** Which side the category breakdown shows. */
  let breakdown = $state<ExpenseKind>('expense');
  const byCategory = $derived.by(() => {
    const list = breakdown === 'income' ? incomes : spending;
    const extra = breakdown === 'income' ? linkedTotal : 0;
    const counted = categoriesFor(breakdown, true)
      .filter((c) => !c.excluded)
      .map((c) => ({ ...c, value: list.filter((e) => e.category === c.id).reduce((s, e) => s + e.amount, 0) + (c.id === 'commission' ? extra : 0) }))
      .filter((c) => c.value > 0)
      .sort((a, b) => b.value - a.value);
    // Categories left out of stats (e.g. paying for friends / being paid back) go last, faded and
    // without a share, so you can still see whether a group bill has been paid back.
    const aside = categoriesFor(breakdown, true)
      .filter((c) => c.excluded)
      .map((c) => ({ ...c, value: expenses.filter((e) => e.category === c.id && (e.kind === 'income') === (breakdown === 'income')).reduce((s, e) => s + e.amount, 0) }))
      .filter((c) => c.value > 0)
      .sort((a, b) => b.value - a.value);
    return [...counted, ...aside];
  });
  const barMax = $derived(Math.max(1, ...byCategory.map((c) => c.value)));
  const breakdownTotal = $derived(breakdown === 'income' ? incomeTotal : total);
  const perDay = $derived(
    range(month, daysInMonth).map((d) => ({
      label: String(Number(d.slice(8))),
      value: spending.filter((e) => e.date === d).reduce((s, e) => s + e.amount, 0),
    })),
  );
  /** History by day, newest first: entries of both kinds plus linked commission payments. */
  type Row = { type: 'entry'; e: Expense } | { type: 'linked'; p: Linked };
  const groups = $derived.by(() => {
    const rows: [string, Row][] = [
      ...expenses.map((e): [string, Row] => [e.date, { type: 'entry', e }]),
      ...linked.map((p): [string, Row] => [p.date, { type: 'linked', p }]),
    ];
    const map = new Map<string, Row[]>();
    for (const [date, row] of rows.sort((a, b) => b[0].localeCompare(a[0]))) map.set(date, [...(map.get(date) ?? []), row]);
    return [...map.entries()];
  });
  const rowAmount = (r: Row) => (r.type === 'linked' ? r.p.amount : !countsInStats(r.e.category) ? 0 : r.e.kind === 'income' ? r.e.amount : -r.e.amount);

  function openCommission(id: number) {
    commissionFocus.id = id;
    ui.page = 'commissions';
  }

  function pct(n: number) {
    return `${Math.round(n * 100)}%`;
  }

  async function add() {
    const value = Number(amount);
    if (!(value > 0)) {
      toast(t('ex.invalidAmount'), 'error');
      amountInput?.focus();
      return;
    }
    if (instOn && kind === 'expense') {
      const months = Math.round(Number(instMonths));
      if (!(months >= 2 && months <= 60)) return toast(t('ex.instInvalid'), 'error');
      const name = note.trim() || categoryOf(category).name;
      const pays = installmentPayments({ total: value, months, bought: date || today() });
      const lastPay = pays[pays.length - 1].date;
      const ok = await mutate(
        api.addInstallment({ id: '', name, total: value, months, category, bought: date || today() }),
        t('ex.instAdded', { name, date: fmt(lastPay, { year: '2-digit', month: 'long' }) }),
      );
      if (ok !== undefined) {
        amount = '';
        note = '';
        instOn = false;
        amountInput?.focus();
      }
      return;
    }
    const ok = await mutate(
      api.saveExpense({ id: 0, amount: value, category, date: date || today(), note: note.trim(), kind }),
      kind === 'income' ? t('ex.incomeAdded') : t('ex.added'),
    );
    if (ok !== undefined) {
      amount = '';
      note = '';
      amountInput?.focus();
    }
  }

  async function saveEdit() {
    if (!editing) return;
    if (!(editing.amount > 0)) return toast(t('ex.invalidAmount'), 'error');
    const ok = await mutate(api.saveExpense({ ...editing, note: editing.note.trim() }), t('ex.saved'));
    if (ok !== undefined) editing = null;
  }

  async function remove(e: Expense) {
    try {
      const stored = await api.deleteExpense(e.id);
      data.version++;
      toast(t('clip.deleted', { name: fmtMoney(e.amount) }), 'info', {
        label: t('common.undo'),
        run: () => stored && mutate(api.saveExpense({ ...stored, id: 0 }), t('ex.saved')),
      });
    } catch (err) {
      toast(String(err), 'error');
    }
  }

  function rowMenu(ev: MouseEvent, e: Expense) {
    openMenu(ev, [
      { label: t('menu.edit'), icon: Pencil, action: () => (editing = { ...e }) },
      { label: t('menu.duplicate'), icon: CopyPlus, action: () => mutate(api.saveExpense({ ...e, id: 0 }), t('ex.added')) },
      'separator',
      { label: t('menu.delete'), icon: Trash, danger: true, action: () => remove(e) },
    ]);
  }

  function openSettings() {
    settingsForm = {
      currency: expenseSettings.currency,
      budget: expenseSettings.budget ? String(expenseSettings.budget) : '',
      linkCommissions: expenseSettings.linkCommissions,
    };
    settingsOpen = true;
  }

  async function saveSettings() {
    await saveExpenseSettings(settingsForm.currency, settingsForm.budget ? Number(settingsForm.budget) : null, settingsForm.linkCommissions);
    settingsOpen = false;
  }
</script>

<div class="page">
  <div class="page-header">
    <div>
      <h1>{t('nav.expenses')}</h1>
      <p class="sub">{t('ex.subtitle')}</p>
    </div>
    <span class="spacer"></span>
    <div class="month-nav">
      <!-- On the Year tab the arrows move a whole year. -->
      <button class="icon-btn" onclick={() => (month = addMonths(month, view === 'year' ? -12 : -1))} aria-label={t('common.previous')}><ChevronLeft size={18} /></button>
      <span class="month-label">{view === 'year' ? fmt(month, { year: 'numeric' }) : fmt(month, { year: 'numeric', month: 'long' })}</span>
      <button class="icon-btn" onclick={() => (month = addMonths(month, view === 'year' ? 12 : 1))} aria-label={t('common.next')}><ChevronRight size={18} /></button>
      {#if !isCurrentMonth}<button class="btn small" onclick={() => (month = monthStart(today()))}>{t('common.today')}</button>{/if}
    </div>
    <button class="btn" onclick={() => (categoriesOpen = true)}><Shapes size={16} /> {t('xc.button')}</button>
    <button class="btn" onclick={openSettings}><Settings2 size={16} /> {t('ex.settings')}</button>
  </div>

  <div class="segmented view-tabs">
    <button class:active={view === 'records'} onclick={() => (view = 'records')}><Wallet size={15} /> {t('bd.tabRecords')}</button>
    <button class:active={view === 'budget'} onclick={() => (view = 'budget')}><PiggyBank size={15} /> {t('bd.tabBudget')}</button>
    <button class:active={view === 'calendar'} onclick={() => (view = 'calendar')}><CalendarDays size={15} /> {t('mc.tab')}</button>
    <button class:active={view === 'year'} onclick={() => (view = 'year')}><BookOpenCheck size={15} /> {t('yr.tab')}</button>
  </div>

  {#if view === 'budget'}
    <BudgetView {month} {spending} />
  {:else if view === 'calendar'}
    <MoneyCalendar {month} {expenses} onedit={(e) => (editing = { ...e })} />
  {:else if view === 'year'}
    <YearReview
      year={parseYmd(month).getFullYear()}
      {commissions}
      onmonth={(m) => {
        month = m;
        view = 'calendar';
      }}
    />
  {:else}

  <div class="stats">
    <StatCard
      label={t('ex.thisMonth')}
      value={fmtMoney(total)}
      sub={change === null ? '' : change === 0 ? t('ex.sameAsLast') : t('ex.vsLast', { pct: `${change > 0 ? '+' : ''}${pct(change)}` })}
      icon={change !== null && change > 0 ? TrendingUp : TrendingDown}
    />
    <StatCard
      label={t('ex.incomeMonth')}
      value={fmtMoney(incomeTotal)}
      sub={linkedTotal > 0 ? t('ex.incomeLinked', { amount: fmtMoney(linkedTotal) }) : ''}
      icon={HandCoins}
      tint="var(--success)"
    />
    <StatCard
      label={t('ex.balance')}
      value={`${balance < 0 ? '−' : ''}${fmtMoney(Math.abs(balance))}`}
      sub={t('ex.balanceSub')}
      icon={Scale}
      tint={balance < 0 ? 'var(--danger)' : 'var(--long-break)'}
    />
    <div class="budget-card">
      {#if budget}
        <StatCard
          label={budgetUsed > 1 ? t('ex.overBudget') : t('ex.budgetLeft')}
          value={fmtMoney(Math.abs(budget - total))}
          sub={t('ex.ofBudget', { pct: pct(budgetUsed), budget: fmtMoney(budget) })}
          icon={PiggyBank}
          tint={budgetUsed > 1 ? 'var(--danger)' : budgetUsed > 0.8 ? 'var(--warning)' : 'var(--success)'}
        />
        <div class="budget-bar" class:over={budgetUsed > 1}><span style:width="{Math.min(100, budgetUsed * 100)}%"></span></div>
      {:else}
        <button class="set-budget" onclick={() => (view = 'budget')}>
          <PiggyBank size={20} />
          <span class="strong">{t('ex.setBudget')}</span>
          <span class="faint small">{t('ex.noBudget')}</span>
        </button>
      {/if}
    </div>
  </div>

  <div class="layout">
    <div class="card quick" class:income={kind === 'income'}>
      <div class="quick-head">
        <h3>{kind === 'income' ? t('ex.quickAddIncome') : t('ex.quickAdd')}</h3>
        <div class="segmented kind-pick">
          <button class:active={kind === 'expense'} onclick={() => setKind('expense')}>{t('ex.kindExpense')}</button>
          <button class:active={kind === 'income'} onclick={() => setKind('income')}>{t('ex.kindIncome')}</button>
        </div>
      </div>
      <div class="amount-row">
        <span class="symbol">{currencySymbol()}</span>
        <input
          bind:this={amountInput}
          class="amount"
          type="number"
          inputmode="decimal"
          min="0"
          step="any"
          placeholder="0"
          bind:value={amount}
          onkeydown={(e) => e.key === 'Enter' && add()}
          aria-label={t('ex.amount')}
        />
      </div>
      <div class="cats">
        {#each categoriesFor(kind) as c (c.id)}
          <button type="button" class="cat" class:on={category === c.id} style:--c={c.color} onclick={() => (category = c.id)} title={c.name}>
            <span class="cat-icon"><c.icon size={18} /></span>
            <span class="truncate">{c.name}</span>
          </button>
        {/each}
      </div>
      <div class="row">
        <div class="date"><DateField value={date} label={t('common.date')} onchange={(v) => v && (date = v)} /></div>
        <input class="input" placeholder={kind === 'income' ? t('ex.incomeNotePlaceholder') : t('ex.notePlaceholder')} bind:value={note} onkeydown={(e) => e.key === 'Enter' && add()} />
      </div>
      {#if kind === 'expense'}
        <div class="inst">
          <label class="inst-check"><input type="checkbox" bind:checked={instOn} /> {t('ex.inst')}</label>
          {#if instOn}
            <input class="input inst-months tabular" type="number" inputmode="numeric" min="2" max="60" bind:value={instMonths} aria-label={t('ex.instMonths')} />
            <span class="muted small">{t('ex.instMonths')}</span>
            {#if instPreview}
              <span class="small tabular inst-preview">{t('ex.instPreview', { amount: fmtMoney(instPreview.each), date: fmt(instPreview.last, { year: '2-digit', month: 'long' }) })}</span>
            {/if}
          {/if}
        </div>
      {/if}
      {#if kind === 'income' && category === 'commission' && expenseSettings.linkCommissions}
        <p class="faint small link-hint"><Brush size={13} /> {t('ex.commissionHint')}</p>
      {/if}
      <button class="btn primary add-btn" onclick={add}><Plus size={17} /> {kind === 'income' ? t('ex.addIncome') : instOn ? t('ex.instAdd') : t('ex.add')}</button>
      {#if activePlans.length}
        <div class="plans">
          <div class="plans-head"><CreditCard size={15} /> <span class="strong">{t('ex.inst')}</span><span class="faint small">{t('ex.instDay', { day: INSTALLMENT_DAY })}</span></div>
          {#each activePlans as a (a.p.id)}
            {@const c = categoryOf(a.p.category)}
            <div class="plan" style:--c={c.color}>
              <span class="cat-icon small-icon"><c.icon size={15} /></span>
              <span class="plan-text">
                <span class="strong truncate">{a.p.name} <span class="plan-no tabular">{a.done}/{a.p.months}</span></span>
                <span class="faint small tabular">{t('ex.instLeft', { amount: fmtMoney(a.left) })}</span>
              </span>
              <span class="tabular strong">{fmtMoney(a.each)}</span>
              {#if askRemove === a.p.id}
                <button class="btn small danger" onclick={() => { askRemove = null; removePlan(a.p); }}>{t('common.yesDelete')}</button>
                <button class="btn small ghost" onclick={() => (askRemove = null)}>{t('common.keep')}</button>
              {:else}
                <button class="icon-btn plan-x" onclick={() => (askRemove = a.p.id)} title={t('menu.delete')} aria-label={t('menu.delete')}><Trash size={14} /></button>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    </div>

    <div class="charts">
      <div class="card">
        <div class="card-head">
          <h3>{t('ex.byCategory')}</h3>
          <div class="segmented small-seg">
            <button class:active={breakdown === 'expense'} onclick={() => (breakdown = 'expense')}>{t('ex.kindExpense')}</button>
            <button class:active={breakdown === 'income'} onclick={() => (breakdown = 'income')}>{t('ex.kindIncome')}</button>
          </div>
        </div>
        {#if byCategory.length}
          <div class="cat-list">
            {#each byCategory as c (c.id)}
              <div class="cat-row" class:aside={c.excluded} style:--c={c.color}>
                <span class="cat-icon small-icon"><c.icon size={15} /></span>
                <span class="cat-name truncate">{c.name}</span>
                <span class="cat-bar"><span style:width="{(c.value / barMax) * 100}%"></span></span>
                <span class="cat-amount tabular">{fmtMoney(c.value)}</span>
                <span class="cat-pct faint small">{c.excluded ? '' : pct(c.value / breakdownTotal)}</span>
              </div>
            {/each}
          </div>
        {:else}
          <p class="muted small">{t('ex.emptyBody')}</p>
        {/if}
      </div>
      <div class="card">
        <h3>{t('ex.byDay')}</h3>
        <BarChart data={perDay} color="var(--primary)" height={170} format={(v) => fmtMoneyShort(v)} />
      </div>
    </div>
  </div>

  <div class="card history">
    <h3>{t('ex.list')}</h3>
    {#each groups as [day, list] (day)}
      {@const net = list.reduce((s, r) => s + rowAmount(r), 0)}
      <div class="day-head">
        <span class="strong">{fmt(day, { weekday: 'short', month: 'short', day: 'numeric' })}</span>
        <span class="muted small tabular">{t('ex.dayTotal', { amount: `${net > 0 ? '+' : net < 0 ? '−' : ''}${fmtMoney(Math.abs(net))}` })}</span>
      </div>
      {#each list as r (r.type === 'entry' ? `e${r.e.id}` : r.p.key)}
        {#if r.type === 'entry'}
          {@const e = r.e}
          {@const c = categoryOf(e.category)}
          <button class="expense" class:income={e.kind === 'income'} class:excluded={c.excluded} style:--c={c.color} onclick={() => (editing = { ...e })} oncontextmenu={(ev) => rowMenu(ev, e)}>
            <span class="cat-icon"><c.icon size={18} /></span>
            <span class="exp-text">
              <span class="strong">{e.note || c.name}</span>
              {#if e.note || c.excluded}<span class="faint small">{e.note ? c.name : ''}{#if c.excluded}{e.note ? ' · ' : ''}{t('xc.excludedTag')}{/if}</span>{/if}
            </span>
            <span class="exp-amount tabular">{e.kind === 'income' ? '+' : ''}{fmtMoney(e.amount)}</span>
          </button>
        {:else}
          {@const c = categoryOf('commission')}
          <button class="expense income" style:--c={c.color} onclick={() => openCommission(r.p.id)} title={t('ex.linkedHint')}>
            <span class="cat-icon"><c.icon size={18} /></span>
            <span class="exp-text">
              <span class="strong">{r.p.title}</span>
              <span class="faint small">{t('ex.linkedLabel')}</span>
            </span>
            <span class="exp-amount tabular">+{fmtMoney(r.p.amount)}</span>
          </button>
        {/if}
      {/each}
    {:else}
      <div class="empty">
        <span class="empty-icon"><Wallet size={30} /></span>
        <h2>{t('ex.emptyTitle')}</h2>
        <p>{t('ex.emptyBody')}</p>
      </div>
    {/each}
  </div>
  {/if}
</div>

{#if editing}
  <Modal title={editing.kind === 'income' ? t('ex.editIncome') : t('ex.edit')} onclose={() => (editing = null)} width={480}>
    <div class="segmented kind-pick">
      {#each ['expense', 'income'] as ExpenseKind[] as k (k)}
        <button type="button" class:active={editing.kind === k} onclick={() => {
          if (!editing || editing.kind === k) return;
          editing.kind = k;
          editing.category = categoriesFor(k)[0].id;
        }}>{k === 'income' ? t('ex.kindIncome') : t('ex.kindExpense')}</button>
      {/each}
    </div>
    <div class="field">
      <label for="ex-amount">{t('ex.amount')}</label>
      <div class="amount-row in-modal">
        <span class="symbol">{currencySymbol()}</span>
        <input id="ex-amount" class="amount" type="number" inputmode="decimal" min="0" step="any" bind:value={editing.amount}
          onkeydown={(e) => e.key === 'Enter' && saveEdit()} />
      </div>
    </div>
    <div class="field">
      <span class="label">{t('ex.category')}</span>
      <div class="cats">
        {#each [...categoriesFor(editing.kind), ...(categoriesFor(editing.kind, true).filter((x) => x.hidden && x.id === editing?.category))] as c (c.id)}
          <button type="button" class="cat" class:on={editing.category === c.id} style:--c={c.color} onclick={() => editing && (editing.category = c.id)}>
            <span class="cat-icon"><c.icon size={18} /></span>
            <span class="truncate">{c.name}</span>
          </button>
        {/each}
      </div>
    </div>
    <div class="row">
      <div class="date"><DateField value={editing.date} label={t('common.date')} onchange={(v) => editing && v && (editing.date = v)} /></div>
      <input class="input" placeholder={editing.kind === 'income' ? t('ex.incomeNotePlaceholder') : t('ex.notePlaceholder')} bind:value={editing.note} />
    </div>
    {#snippet footer()}
      <ConfirmButton onconfirm={() => { const e = editing; editing = null; if (e) remove(e); }} />
      <span class="spacer"></span>
      <button class="btn ghost" onclick={() => (editing = null)}>{t('common.cancel')}</button>
      <button class="btn primary" onclick={saveEdit}>{t('common.save')}</button>
    {/snippet}
  </Modal>
{/if}

{#if categoriesOpen}
  <CategoryManager onclose={() => (categoriesOpen = false)} />
{/if}

{#if settingsOpen}
  <Modal title={t('ex.settings')} onclose={() => (settingsOpen = false)} width={420}>
    <div class="field">
      <label for="ex-currency">{t('ex.currency')}</label>
      <Select id="ex-currency" bind:value={settingsForm.currency} options={CURRENCIES.map((c) => ({ value: c as string, label: `${c} · ${currencySymbol(c)}` }))} />
    </div>
    <div class="field">
      <label for="ex-budget">{t('ex.budget')}</label>
      {#if categoryBudgetTotal() > 0}
        <p class="muted small budget-note">{t('bd.settingsNote', { amount: fmtMoney(categoryBudgetTotal()) })}</p>
      {:else}
        <input id="ex-budget" class="input" type="number" min="0" step="any" placeholder={t('ex.budgetPlaceholder')} bind:value={settingsForm.budget} />
      {/if}
    </div>
    <label class="link-setting">
      <span>
        <span class="strong">{t('ex.linkCommissions')}</span>
        <span class="muted small">{t('ex.linkCommissionsBody')}</span>
      </span>
      <input type="checkbox" class="switch" bind:checked={settingsForm.linkCommissions} />
    </label>
    {#snippet footer()}
      <span class="spacer"></span>
      <button class="btn ghost" onclick={() => (settingsOpen = false)}>{t('common.cancel')}</button>
      <button class="btn primary" onclick={saveSettings}>{t('common.save')}</button>
    {/snippet}
  </Modal>
{/if}

<style>
  .month-nav {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .month-label {
    min-width: 120px;
    text-align: center;
    font-weight: 700;
  }
  .view-tabs {
    margin-bottom: 16px;
  }
  .view-tabs button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .budget-note {
    margin: 2px 0 0;
  }
  .stats {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(200px, 100%), 1fr));
    gap: 14px;
    margin-bottom: 16px;
  }
  .budget-card {
    position: relative;
  }
  .budget-bar {
    position: absolute;
    left: 18px;
    right: 18px;
    bottom: 12px;
    height: 5px;
    border-radius: 2px;
    background: var(--surface-2);
    overflow: hidden;
  }
  .budget-bar span {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: var(--success);
  }
  .budget-bar.over span {
    background: var(--danger);
  }
  .set-budget {
    width: 100%;
    height: 100%;
    min-height: 130px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    border: 2px dashed var(--border);
    border-radius: var(--radius-lg);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }
  .set-budget:hover {
    border-color: var(--primary);
    color: var(--primary);
  }
  .strong {
    font-weight: 650;
  }
  .layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.1fr);
    gap: 16px;
    margin-bottom: 16px;
    align-items: start;
  }
  .quick {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .inst {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    min-height: 34px;
  }
  .inst-check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-weight: 600;
    cursor: pointer;
  }
  .inst-months {
    width: 64px;
    height: 32px;
    text-align: right;
  }
  .inst-preview {
    margin-left: auto;
    font-weight: 600;
  }
  .plans {
    border-top: 1px solid var(--text);
    padding-top: 10px;
    display: flex;
    flex-direction: column;
  }
  .plans-head {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-bottom: 6px;
  }
  .plans-head .faint {
    margin-left: auto;
  }
  .plan {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 0;
    border-bottom: 1px dashed var(--border);
  }
  .plan-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .plan-x {
    color: var(--faint);
  }
  .plan-x:hover {
    color: var(--danger);
  }
  .plan-no {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--muted);
    margin-left: 4px;
  }
  .amount-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 16px;
    border-radius: var(--radius);
    background: var(--surface-2);
    border: 1px solid var(--border);
  }
  .amount-row:focus-within {
    border-color: var(--primary);
    box-shadow: 0 0 0 4px color-mix(in srgb, var(--primary) 18%, transparent);
  }
  .symbol {
    font-size: 24px;
    font-weight: 700;
    color: var(--muted);
  }
  .amount {
    flex: 1;
    min-width: 0;
    height: 52px;
    border: none;
    background: none;
    outline: none;
    font-size: 30px;
    font-weight: 750;
    letter-spacing: -0.02em;
    font-variant-numeric: tabular-nums;
  }
  .amount::-webkit-inner-spin-button,
  .amount::-webkit-outer-spin-button {
    -webkit-appearance: none;
    margin: 0;
  }
  .amount-row.in-modal .amount {
    height: 42px;
    font-size: 22px;
  }
  .cats {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(96px, 1fr));
    gap: 6px;
  }
  .cat {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding: 10px 6px;
    border: 1.5px solid var(--border);
    border-radius: 3px;
    background: var(--surface);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: border-color 0.12s, background 0.12s;
  }
  .cat:hover {
    border-color: var(--c);
  }
  .cat.on {
    border-color: var(--c);
    background: color-mix(in srgb, var(--c) 10%, var(--surface));
  }
  .cat .truncate {
    max-width: 100%;
  }
  .cat-icon {
    width: 36px;
    height: 36px;
    flex: none;
    border-radius: 3px;
    display: grid;
    place-items: center;
    color: var(--c);
    background: color-mix(in srgb, var(--c) 14%, transparent);
  }
  .small-icon {
    width: 28px;
    height: 28px;
    border-radius: 3px;
  }
  .date {
    flex: 0 0 210px;
    min-width: 0;
  }
  .add-btn {
    height: 44px;
  }
  .charts {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .charts h3,
  .quick h3,
  .history h3 {
    margin-bottom: 4px;
  }
  .cat-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 10px;
  }
  .cat-row {
    display: grid;
    grid-template-columns: 28px minmax(70px, 1fr) minmax(0, 1.4fr) auto 38px;
    align-items: center;
    gap: 10px;
  }
  .cat-name {
    font-weight: 600;
  }
  .cat-bar {
    height: 8px;
    border-radius: 3px;
    background: var(--surface-2);
    overflow: hidden;
  }
  .cat-bar span {
    display: block;
    height: 100%;
    border-radius: 3px;
    background: var(--c);
  }
  .cat-amount {
    font-weight: 650;
    font-size: 13px;
  }
  .cat-pct {
    text-align: right;
  }
  .day-head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    padding: 14px 6px 6px;
    border-bottom: 1px solid var(--border);
    margin-bottom: 4px;
  }
  .expense {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 8px 6px;
    border: none;
    border-radius: 3px;
    background: none;
    text-align: left;
    cursor: pointer;
  }
  .expense:hover {
    background: var(--surface-2);
  }
  .exp-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .exp-amount {
    font-weight: 750;
  }
  @container main (max-width: 860px) {
    .layout {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .quick-head,
  .card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .card-head {
    margin-bottom: 4px;
  }
  .small-seg button {
    height: 26px;
    padding: 0 10px;
    font-size: 12.5px;
  }
  .quick.income .amount-row:focus-within {
    border-color: var(--success);
    box-shadow: 0 0 0 4px color-mix(in srgb, var(--success) 18%, transparent);
  }
  .quick.income .add-btn {
    background: var(--success);
  }
  .link-hint {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
  }
  .expense.income .exp-amount {
    color: var(--success);
  }
  .link-setting {
    display: flex;
    align-items: center;
    gap: 12px;
    cursor: pointer;
  }
  .link-setting > span {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .expense.excluded .exp-amount {
    color: var(--faint);
  }
  .cat-row.aside {
    opacity: 0.45;
  }
</style>
