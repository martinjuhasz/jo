<script>
  import Icon from './lib/Icon.svelte';
  import { api, Offline } from './lib/api.js';
  import { app, clock, describeAnswer, go, streamOf } from './lib/store.svelte.js';

  let stream = $state('');
  let status = $state('');
  let items = $state([]);
  let hasMore = $state(false);
  let loading = $state(false);
  let problem = $state('');

  const streams = $derived(app.data ? app.data.streams : []);
  const statuses = [
    { id: '', label: 'Alle' },
    { id: 'answered', label: 'Beantwortet' },
    { id: 'expired', label: 'Abgelaufen' },
    { id: 'resolved', label: 'Erledigt' },
    { id: 'withdrawn', label: 'Zurückgezogen' },
  ];

  async function load(append = false) {
    loading = true;
    problem = '';
    const params = new URLSearchParams();
    if (stream) params.set('stream', stream);
    if (status) params.set('status', status);
    if (append && items.length) params.set('before', String(items[items.length - 1].updated_at));
    try {
      const r = await api(`/api/app/history?${params.toString()}`);
      items = append ? [...items, ...r.messages] : r.messages;
      hasMore = !!r.has_more;
    } catch (e) {
      problem = e instanceof Offline ? 'Server nicht erreichbar.' : e.message;
    }
    loading = false;
  }

  $effect(() => {
    stream;
    status;
    load(false);
  });

  function statusText(m) {
    if (m.status === 'answered') return describeAnswer(m.answer) || 'Beantwortet';
    if (m.status === 'expired') return 'Abgelaufen';
    if (m.status === 'resolved') return 'Erledigt';
    if (m.status === 'withdrawn') return 'Zurückgezogen';
    return m.status;
  }
</script>

<header class="top">
  <h1>Verlauf</h1>
</header>

<div class="filters" role="group" aria-label="Stream filtern">
  <button class={['chip-btn', { on: stream === '' }]} onclick={() => (stream = '')}>Alle</button>
  {#each streams as s (s.id)}
    <button class={['chip-btn', { on: stream === s.id }]} onclick={() => (stream = s.id)}>
      <span class="dot" style="background: {s.color}"></span>{s.name}
    </button>
  {/each}
</div>

<div class="filters" role="group" aria-label="Status filtern">
  {#each statuses as st (st.id)}
    <button class={['chip-btn', { on: status === st.id }]} onclick={() => (status = st.id)}>{st.label}</button>
  {/each}
</div>

{#if problem}
  <p class="muted small none">{problem}</p>
{:else if loading && !items.length}
  <p class="muted small none">Lädt …</p>
{:else if !items.length}
  <p class="muted small none">Noch keine abgeschlossenen Meldungen.</p>
{:else}
  <div class="list">
    {#each items as m (m.id)}
      <a class="row" href="/m/{m.id}" onclick={(e) => (e.preventDefault(), go(`/m/${m.id}`))}>
        <span class="chip" style="background: {streamOf(m.stream).color}">
          {#if m.value}{m.value}{:else if m.has_image}<Icon name="image" size={18} />{/if}
        </span>
        <span class="what">
          <strong>{m.title}</strong>
          <span class={['small', m.status === 'expired' ? 'bad' : 'muted']}>
            {streamOf(m.stream).name} · {statusText(m)} · {clock(m.updated_at)}
          </span>
        </span>
        <span class="end muted"><Icon name="chevron" size={16} /></span>
      </a>
    {/each}
  </div>
  {#if hasMore}
    <div class="more">
      <button class="pill" onclick={() => load(true)} disabled={loading}>{loading ? 'Lädt …' : 'Mehr laden'}</button>
    </div>
  {/if}
{/if}

<style>
  .top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
  }
  h1 {
    font-size: 28px;
    font-weight: 700;
    letter-spacing: -0.03em;
  }
  .filters {
    margin-top: 12px;
    display: flex;
    gap: 8px;
    overflow-x: auto;
    padding-bottom: 2px;
    scrollbar-width: none;
  }
  .filters::-webkit-scrollbar {
    display: none;
  }
  .chip-btn {
    flex: none;
    height: 36px;
    padding: 0 14px;
    border-radius: 18px;
    background: var(--sf);
    color: var(--mu);
    font-size: 13px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }
  .chip-btn.on {
    background: var(--fg);
    color: var(--bg);
  }
  .dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    flex: none;
  }
  .list {
    margin-top: 16px;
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
  .bad {
    color: var(--dg);
  }
  .end {
    width: 32px;
    height: 44px;
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .more {
    margin-top: 14px;
    display: flex;
    justify-content: center;
  }
  .none {
    margin: 22px 4px 0;
  }
</style>
