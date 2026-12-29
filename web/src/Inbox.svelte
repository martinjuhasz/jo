<script>
  import Card from './lib/Card.svelte';
  import { api } from './lib/api.js';
  import { formatLocale, t } from './lib/i18n.svelte.js';
  import { app, hasActions, refresh, removeMessage } from './lib/store.svelte.js';

  const messages = $derived(app.data ? app.data.messages : []);
  const confirmable = $derived(messages.filter((m) => !hasActions(m)));

  let markingAll = $state(false);

  function done(id) {
    removeMessage(id);
    refresh();
  }

  async function markAllRead() {
    if (!confirmable.length || markingAll) return;
    markingAll = true;
    await Promise.all(
      confirmable.map((m) =>
        api(`/api/app/messages/${m.id}/answer`, { method: 'POST', body: { answer_id: `read-${m.id}` } })
          .then(() => removeMessage(m.id))
          .catch((e) => (e.status === 409 || e.status === 410 ? removeMessage(m.id) : null)),
      ),
    );
    markingAll = false;
    refresh();
  }

  const today = $derived(new Date().toLocaleDateString(formatLocale(), { weekday: 'short', day: 'numeric', month: 'short' }));
</script>

<header class="top">
  <h1>{t('inbox')}</h1>
  {#if confirmable.length}
    <button class="all-read" onclick={markAllRead} disabled={markingAll}>
      {markingAll ? t('loading') : t('markAllRead')}
    </button>
  {/if}
</header>

{#if !messages.length}
  <article class="empty" aria-label={t('emptyLabel')}>
    <header>
      <span class="who">{t('allQuiet')}</span>
      <span class="when">{today}</span>
    </header>
    <p class="done-title">{t('allDone')}</p>
  </article>
{:else}
  <section class="feed" aria-label={t('messages')}>
    {#each messages as m (m.id)}
      <Card msg={m} limit={4} onDone={() => done(m.id)} />
    {/each}
  </section>
{/if}

<style>
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  h1 {
    font-size: 28px;
    font-weight: 700;
    letter-spacing: -0.03em;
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
  .feed {
    margin-top: 18px;
    display: flex;
    flex-direction: column;
    gap: 14px;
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
</style>
