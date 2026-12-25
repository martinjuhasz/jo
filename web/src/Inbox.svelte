<script>
  import Card from './lib/Card.svelte';
  import Icon from './lib/Icon.svelte';
  import { api } from './lib/api.js';
  import { app, clock, go, hasActions, refresh, removeMessage, streamOf } from './lib/store.svelte.js';

  const messages = $derived(app.data ? app.data.messages : []);
  // Älteste Frage zuerst: was am längsten wartet, liegt oben auf dem Stapel.
  const questions = $derived(messages.filter(hasActions).slice().reverse());
  const infos = $derived(messages.filter((m) => !hasActions(m)));
  const loud = $derived(infos.filter((m) => streamOf(m.stream).push !== 'aus'));
  const quiet = $derived(
    app.data ? app.data.streams.filter((s) => s.push === 'aus').map((s) => ({ stream: s, items: infos.filter((m) => m.stream === s.id) })).filter((g) => g.items.length) : [],
  );
  const hasInfos = $derived(loud.length > 0 || quiet.length > 0);

  let currentId = $state(null);
  let opened = $state({});
  let busy = $state({});
  const index = $derived(Math.max(0, questions.findIndex((q) => q.id === currentId)));
  const current = $derived(questions[index] || null);
  const next = $derived(questions.length > 1 ? questions[(index + 1) % questions.length] : null);

  function later() {
    if (next) currentId = next.id;
  }
  function answered(id) {
    if (next && next.id !== id) currentId = next.id;
    removeMessage(id);
    refresh();
  }

  async function markRead(list) {
    for (const m of list) busy[m.id] = true;
    await Promise.all(
      list.map((m) =>
        api(`/api/app/messages/${m.id}/answer`, { method: 'POST', body: { answer_id: `read-${m.id}` } })
          .then(() => removeMessage(m.id))
          .catch((e) => (e.status === 409 || e.status === 410 ? removeMessage(m.id) : null)),
      ),
    );
    for (const m of list) delete busy[m.id];
    refresh();
  }

  // Wischen nach links oder rechts blättert zur nächsten Frage.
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

  const summary = $derived(questions.length === 0 ? '' : questions.length === 1 ? '1 Frage' : `${questions.length} Fragen`);
  const today = new Date().toLocaleDateString('de-DE', { weekday: 'short', day: 'numeric', month: 'short' });
</script>

<header class="top">
  <h1>Posteingang</h1>
  {#if summary}<span class="muted">{summary}</span>{/if}
</header>

{#if !current && !hasInfos}
  <article class="empty" aria-label="Leer">
    <header>
      <span class="who">Ruhe</span>
      <span class="when">{today}</span>
    </header>
    <p class="done-title">Alles erledigt.</p>
  </article>
{:else}
  {#if current}
    <section class="stack" aria-label="Fragen" onpointerdown={down} onpointerup={up}>
      {#if next}<div class="peek" aria-hidden="true" style="background: {streamOf(next.stream).color}"></div>{/if}
      {#key current.id}
        <Card msg={current} limit={4} onDone={() => answered(current.id)} />
      {/key}
    </section>

    {#if questions.length > 1}
      <div class="pager">
        <span class="muted small">Frage {index + 1} von {questions.length}</span>
        <button onclick={later}>Später, nächste <Icon name="arrow" size={16} width={2.4} /></button>
      </div>
    {/if}
  {/if}

  {#if hasInfos}
    <div class="head">
      <h2>Zur Kenntnis · {loud.length + quiet.reduce((n, g) => n + g.items.length, 0)}</h2>
      {#if loud.length > 1}<button onclick={() => markRead(loud)}>Alle gelesen</button>{/if}
    </div>
    <div class="list">
      {#each loud as m (m.id)}
        {@render row(m)}
      {/each}
      {#each quiet as g (g.stream.id)}
        <button class="row group" aria-expanded={!!opened[g.stream.id]} onclick={() => (opened[g.stream.id] = !opened[g.stream.id])}>
          <span class="chip" style="background: {g.stream.color}">{g.items.length}</span>
          <span class="what"><strong>{g.stream.name}</strong><span class="muted small">gesammelt, ohne Push</span></span>
          <span class={['end muted', { open: opened[g.stream.id] }]}><Icon name="chevron" size={16} /></span>
        </button>
        {#if opened[g.stream.id]}
          {#each g.items as m (m.id)}
            {@render row(m)}
          {/each}
        {/if}
      {/each}
    </div>
  {/if}
{/if}

{#snippet row(m)}
  <div class="row">
    <span class="chip" style="background: {streamOf(m.stream).color}">{m.value || ''}</span>
    <a class="what" href="/m/{m.id}" onclick={(e) => (e.preventDefault(), go(`/m/${m.id}`))}>
      <strong>{m.title}</strong>
      <span class="muted small">{streamOf(m.stream).name}{m.priority === 'high' ? ' · dringend' : ''} · {clock(m.created_at)}</span>
    </a>
    <button class="done" aria-label="Als gelesen markieren" disabled={busy[m.id]} onclick={() => markRead([m])}><Icon name="check" width={2.4} /></button>
  </div>
{/snippet}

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
  .empty {
    margin-top: 18px;
    min-height: 168px;
    padding: 18px;
    border-radius: 28px;
    background: #6ee7b7;
    color: var(--ink);
    display: flex;
    flex-direction: column;
    justify-content: space-between;
  }
  .empty header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
  }
  .empty .who {
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--ink-soft);
  }
  .empty .when {
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-soft);
  }
  .empty .done-title {
    margin-top: 28px;
    font-size: 30px;
    font-weight: 700;
    letter-spacing: -0.03em;
    line-height: 1.08;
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
    font-weight: 600;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .head {
    margin: 22px 4px 8px;
    min-height: 24px;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h2 {
    font-size: 13px;
    font-weight: 600;
    color: var(--mu);
  }
  .head button {
    height: 44px;
    margin: -10px 0;
    font-size: 13px;
    font-weight: 700;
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
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    text-align: left;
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
  .done,
  .end {
    width: 44px;
    height: 44px;
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .done {
    border-radius: 50%;
    background: var(--s2);
  }
  .end.open {
    transform: rotate(90deg);
  }
</style>
