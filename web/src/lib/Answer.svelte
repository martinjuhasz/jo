<script>
  // Every way to answer a message, as shown on the coloured card.
  // An answer only counts once the server has confirmed it; if sending fails, it stays visible.
  import { api, Offline } from './api.js';
  import { t } from './i18n.svelte.js';
  import { describeAnswer, go } from './store.svelte.js';
  import Icon from './Icon.svelte';

  let { msg, color, limit = 0, onDone = () => {} } = $props();

  const actions = $derived(msg.actions || {});
  const buttons = $derived(actions.buttons || []);
  const select = $derived(actions.select || null);
  const options = $derived(select ? select.options : []);
  const shown = $derived(limit && options.length > limit ? options.slice(0, limit) : options);

  let picked = $state([]);
  let single = $state('');
  let text = $state('');
  let confirm = $state(null);
  /** idle | sending | failed | settled */
  let phase = $state('idle');
  let pending = $state(null);
  let note = $state('');
  let error = $state('');

  const chosen = $derived(select ? (select.multiple ? picked : single ? [single] : []) : []);
  const canToggleAll = $derived(Boolean(select && select.multiple && options.length > 1 && shown.length === options.length));
  const allPicked = $derived(options.length > 0 && options.every((o) => picked.includes(o)));
  const canSend = $derived(chosen.length > 0 || text.trim() !== '');

  function toggleAll() {
    picked = allPicked ? [] : [...options];
  }

  function newId() {
    return crypto.randomUUID ? crypto.randomUUID() : `${Date.now()}-${Math.random().toString(36).slice(2)}`;
  }

  async function send(payload) {
    // The same answer_id on every attempt: a second tap or "Send again" stays the same answer.
    pending = pending && pending.sent === JSON.stringify(payload) ? pending : { id: newId(), payload, sent: JSON.stringify(payload) };
    phase = 'sending';
    error = '';
    try {
      const done = await api(`/api/app/messages/${msg.id}/answer`, { method: 'POST', body: { answer_id: pending.id, ...payload } });
      settle(t('youAnswered', { answer: describeAnswer(done.answer, done) }), done);
    } catch (e) {
      if (e instanceof Offline) {
        phase = 'failed';
      } else if (e.status === 409 && e.data && e.data.message) {
        const m = e.data.message;
        settle(m.status === 'answered' ? t('alreadyAnswered', { answer: describeAnswer(m.answer, m) }) : m.status === 'resolved' ? t('resolvedMeanwhile') : t('withdrawnBySender'), m);
      } else if (e.status === 410) {
        settle(t('expiredAnswerVoid'), e.data && e.data.message);
      } else if (e.status === 401) {
        phase = 'failed';
        error = t('signedOut');
      } else {
        phase = 'idle';
        error = e.message;
      }
    }
  }

  function settle(text, m) {
    note = text;
    phase = 'settled';
    setTimeout(() => onDone(m), 1100);
  }

  function press(b) {
    if (b.danger) confirm = b.label;
    else send({ action: b.label });
  }
  function submit(e) {
    e.preventDefault();
    if (canSend) send({ selected: chosen, text: text.trim() || null });
  }
</script>

<div class="answer" style="--stream: {color}">
  {#if phase === 'settled'}
    <p class="note" role="status"><span class="tick"><Icon name="check" size={18} width={2.6} /></span>{note}</p>
  {:else if phase === 'failed'}
    <p class="warn" role="alert">
      <strong>{t('notSent', { answer: describeAnswer({ action: pending.payload.action, selected: pending.payload.selected, text: pending.payload.text }) || t('read') })}</strong><br />
      {error || t('offlineAnswerPending')}
    </p>
    <div class="row">
      <button class="btn soft" onclick={() => ((phase = 'idle'), (pending = null))}>{t('discard')}</button>
      <button class="btn dark wide" onclick={() => send(pending.payload)}>{t('resend')}</button>
    </div>
  {:else if confirm}
    <p class="warn"><strong>{t('confirmAnswer', { label: confirm })}</strong><br />{t('cannotUndo')}</p>
    <div class="row">
      <button class="btn soft" onclick={() => (confirm = null)} disabled={phase === 'sending'}>{t('cancel')}</button>
      <button class="btn dark wide danger" onclick={() => send({ action: confirm })} disabled={phase === 'sending'}>{t('confirm')}</button>
    </div>
  {:else if buttons.length}
    <div class={['row', { stack: buttons.length > 2 }]}>
      {#each buttons as b, i (b.label)}
        <button class={['btn', { soft: !b.danger && i < buttons.length - 1, dark: b.danger || i === buttons.length - 1, danger: b.danger, wide: i === buttons.length - 1 && buttons.length === 2 }]} onclick={() => press(b)} disabled={phase === 'sending'}>{b.label}</button>
      {/each}
    </div>
  {:else if select || actions.text}
    <form onsubmit={submit}>
      {#if select}
        <div class="group" role="group" aria-labelledby="select-legend-{msg.id}">
          <div class="select-head">
            <span id="select-legend-{msg.id}" class="legend">{select.multiple ? t('chooseSeveral') : t('chooseOne')}{shown.length < options.length ? ` · ${t('shownOf', { shown: shown.length, total: options.length })}` : ''}</span>
            {#if canToggleAll}
              <button class="toggle-all" type="button" onclick={toggleAll} disabled={phase === 'sending'}>{allPicked ? t('deselectAll') : t('selectAll')}</button>
            {/if}
          </div>
          {#each shown as o (o)}
            <label class="opt">
              <span>{o}</span>
              {#if select.multiple}
                <input type="checkbox" value={o} bind:group={picked} />
              {:else}
                <input type="radio" name="opt-{msg.id}" value={o} bind:group={single} />
              {/if}
            </label>
          {/each}
          {#if shown.length < options.length}
            <a class="more" href="/m/{msg.id}" onclick={(e) => (e.preventDefault(), go(`/m/${msg.id}`))}>{t('showAll', { count: options.length })} <Icon name="chevron" size={16} width={2.4} /></a>
          {/if}
        </div>
      {/if}
      {#if actions.text}
        <input class="field" type="text" bind:value={text} aria-label={select ? t('note') : t('answer')} placeholder={select ? t('noteOptional') : t('writeAnswer')} maxlength="2000" enterkeyhint="send" />
      {/if}
      <button class="btn dark full" type="submit" disabled={!canSend || phase === 'sending'}>{phase === 'sending' ? t('sending') : t('sendAnswer')}</button>
    </form>
  {:else}
    <button class="btn dark full" onclick={() => send({})} disabled={phase === 'sending'}>{t('read')}</button>
  {/if}
  {#if error && phase === 'idle'}<p class="warn" role="alert">{error}</p>{/if}
</div>

<style>
  .answer {
    display: flex;
    flex-direction: column;
    gap: 12px;
    color: var(--ink);
  }
  form,
  .group {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0;
    padding: 0;
    min-width: 0;
  }
  .select-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 0 0 2px;
  }
  .legend {
    font-size: 12px;
    font-weight: 600;
    color: var(--ink-soft);
  }
  .toggle-all {
    min-height: 30px;
    padding: 0 10px;
    border-radius: 15px;
    background: var(--well);
    font-size: 12px;
    font-weight: 700;
    color: var(--ink);
    flex: none;
  }
  .opt,
  .field {
    min-height: 46px;
    padding: 0 14px;
    border-radius: 16px;
    background: var(--well);
    font-weight: 600;
  }
  .opt {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-block: 8px;
  }
  .opt input {
    width: 22px;
    height: 22px;
    margin: 0;
    flex: none;
    accent-color: var(--ink);
  }
  .field {
    width: 100%;
    border: 0;
    color: var(--ink);
    font-size: 16px;
  }
  .field::placeholder {
    color: rgba(11, 11, 12, 0.62);
  }
  .more {
    height: 44px;
    padding: 0 14px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 14px;
    font-weight: 700;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .row.stack {
    flex-direction: column;
  }
  .btn {
    flex: 1;
    min-height: 50px;
    padding: 6px 16px;
    border-radius: 25px;
    font-weight: 700;
  }
  .btn.soft {
    background: var(--well);
    color: var(--ink);
  }
  .btn.dark {
    background: var(--ink);
    color: var(--stream);
  }
  .btn.danger {
    color: var(--red);
  }
  .btn.wide {
    flex: 1.5;
  }
  .btn.full {
    margin-top: 6px;
    width: 100%;
  }
  .warn {
    font-size: 14px;
    color: var(--ink-soft);
  }
  .warn strong {
    color: var(--ink);
  }
  .note {
    min-height: 50px;
    display: flex;
    align-items: center;
    gap: 12px;
    font-weight: 700;
  }
  .tick {
    width: 36px;
    height: 36px;
    flex: none;
    border-radius: 50%;
    background: var(--ink);
    color: var(--stream);
    display: flex;
    align-items: center;
    justify-content: center;
  }
</style>
