<script>
  import Card from './lib/Card.svelte';
  import Icon from './lib/Icon.svelte';
  import { api } from './lib/api.js';
  import { t } from './lib/i18n.svelte.js';
  import { app, clock, go, hasActions, refresh, removeMessage, streamOf } from './lib/store.svelte.js';

  const messages = $derived(app.data ? app.data.messages : []);
  // Oldest question first: whatever has waited longest is on top of the stack.
  const questions = $derived(messages.filter(hasActions).slice().reverse());
  const infos = $derived(messages.filter((m) => !hasActions(m)));

  let currentId = $state(null);
  const index = $derived(Math.max(0, questions.findIndex((q) => q.id === currentId)));
  const current = $derived(questions[index] || null);
  const next = $derived(questions.length > 1 ? questions[(index + 1) % questions.length] : null);

  let markingAll = $state(false);
  let busy = $state({});

  function later() {
    if (next) currentId = next.id;
  }

  function answered(id) {
    if (next && next.id !== id) currentId = next.id;
    done(id);
  }

  function done(id) {
    removeMessage(id);
    refresh();
  }

  async function markRead(list) {
    await Promise.all(
      list.map((m) => {
        busy[m.id] = true;
        return api(`/api/app/messages/${m.id}/answer`, { method: 'POST', body: { answer_id: `read-${m.id}` } })
          .then(() => removeMessage(m.id))
          .catch((e) => (e.status === 409 || e.status === 410 ? removeMessage(m.id) : null))
          .finally(() => delete busy[m.id]);
      }),
    );
    refresh();
  }

  async function markAllRead() {
    if (!infos.length || markingAll) return;
    markingAll = true;
    await markRead(infos);
    markingAll = false;
  }

  // Swiping left or right moves on to the next question.
  let start = null;
  function down(e) {
    start = e.target.closest('input, textarea') ? null : { x: e.clientX, y: e.clientY };
  }
  function up(e) {
    if (!start) return;
    const [dx, dy] = [e.clientX - start.x, e.clientY - start.y];
    start = null;
    if (Math.abs(dx) > 70 && Math.abs(dx) > Math.abs(dy) * 1.5) later();
  }
</script>

<header class="top">
  <h1>{t('inbox')}</h1>
  {#if questions.length}<span class="muted">{t('questionsWaiting', { count: questions.length })}</span>{/if}
</header>

{#if !messages.length}
  <section class="empty">
    <div class="zero" aria-hidden="true"><span></span><span></span></div>
    <p><span class="what">{t('openCount')}</span><strong>{t('allDone')}</strong></p>
  </section>
{/if}

{#if current}
  <section class="stack" aria-label={t('questions')} onpointerdown={down} onpointerup={up}>
    {#if next}<div class="peek" aria-hidden="true" style="background: {streamOf(next.stream).color}"></div>{/if}
    {#key current.id}
      <Card msg={current} limit={4} onDone={() => answered(current.id)} />
    {/key}
  </section>
  {#if next}
    <div class="pager">
      <span class="muted small">{t('questionOf', { index: index + 1, total: questions.length })}</span>
      <button onclick={later}>{t('laterNext')} <Icon name="arrow" size={16} width={2.4} /></button>
    </div>
  {/if}
{/if}

{#if infos.length}
  <div class="head">
    <h2>{t('fyiCount', { count: infos.length })}</h2>
    <button class="all-read" onclick={markAllRead} disabled={markingAll}>
      {markingAll ? t('loading') : t('markAllRead')}
    </button>
  </div>
  <section class="list" aria-label={t('messages')}>
    {#each infos as m (m.id)}
      <div class="row">
        <span class="chip" style="background: {streamOf(m.stream).color}">
          {#if m.value}{m.value}{:else if m.has_image}<Icon name="image" size={18} />{/if}
        </span>
        <a class="what" href="/m/{m.id}" onclick={(e) => (e.preventDefault(), go(`/m/${m.id}`))}>
          <strong>{m.title}</strong>
          <span class="muted small">{streamOf(m.stream).name} · {clock(m.created_at)}</span>
        </a>
        <button class="done" aria-label={t('markRead')} disabled={busy[m.id]} onclick={() => markRead([m])}><Icon name="check" width={2.4} /></button>
      </div>
    {/each}
  </section>
{/if}

<style>
  .top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
  }
  h1 {
    font-size: 28px;
    font-weight: 700;
    letter-spacing: -0.03em;
  }
  .top span {
    font-size: 14px;
  }
  .stack {
    position: relative;
    margin-top: 18px;
    touch-action: pan-y;
  }
  .peek {
    position: absolute;
    inset: 16px 16px -16px 16px;
    border-radius: 28px;
  }
  .pager {
    margin: 20px 0 0 4px;
    height: 44px;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .pager span {
    font-weight: 600;
  }
  .pager button {
    height: 44px;
    padding-left: 12px;
    font-size: 14px;
    font-weight: 700;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .head {
    margin: 24px 4px 10px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  h2 {
    font-size: 13px;
    font-weight: 600;
    color: var(--mu);
  }
  .all-read {
    height: 38px;
    padding: 0 14px;
    border-radius: 19px;
    background: var(--sf);
    font-size: 13px;
    font-weight: 700;
    flex: none;
  }
  .list {
    border-radius: 24px;
    background: var(--sf);
    padding: 0 12px;
    display: flex;
    flex-direction: column;
  }
  .row {
    min-height: 66px;
    display: flex;
    align-items: center;
    gap: 12px;
    border-bottom: 1px solid var(--ln);
  }
  .row:last-child {
    border-bottom: 0;
  }
  .chip {
    width: 62px;
    height: 42px;
    flex: none;
    border-radius: 14px;
    color: var(--ink);
    font-size: 15px;
    font-weight: 700;
    letter-spacing: -0.02em;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    white-space: nowrap;
  }
  .what {
    flex: 1;
    min-width: 0;
    padding: 10px 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .what strong {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .done {
    width: 44px;
    height: 44px;
    flex: none;
    border-radius: 50%;
    background: var(--s2);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  /* A zero in the shape of a card, with one more card peeking out behind it. */
  .empty {
    min-height: 60vh;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 22px;
  }
  .zero {
    position: relative;
    width: 104px;
    height: 150px;
    flex: none;
  }
  .zero span {
    position: absolute;
    inset: 0;
    border-radius: 34px;
  }
  .zero span:first-child {
    background: #9d8cff;
    transform: rotate(8deg);
  }
  .zero span:last-child {
    border: 14px solid var(--fg);
    background: var(--bg);
  }
  .empty p {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .empty .what {
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--mu);
  }
  .empty strong {
    max-width: 5.5em;
    font-size: 22px;
    font-weight: 700;
    letter-spacing: -0.02em;
    line-height: 1.2;
  }
</style>
