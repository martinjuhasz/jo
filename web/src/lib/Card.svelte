<script>
  import Answer from './Answer.svelte';
  import Icon from './Icon.svelte';
  import { t } from './i18n.svelte.js';
  import { clock, go, hasActions, remaining, streamOf } from './store.svelte.js';

  let { msg, limit = 0, linked = true, onDone = () => {} } = $props();
  const stream = $derived(streamOf(msg.stream));
  const preview = $derived((msg.body || '').replace(/[*_`#>\[\]]/g, '').trim());
  const big = $derived(!msg.actions || !msg.actions.select);
</script>

<article class="card" style="background: {stream.color}">
  <header>
    <span class="who">{hasActions(msg) ? t('streamAsks', { stream: stream.name }) : stream.name}</span>
    <span class="when">
      {#if msg.expires_at && msg.status === 'open'}<Icon name="clock" size={14} width={2.4} />{remaining(msg.expires_at)}{:else}{clock(msg.created_at)}{/if}
    </span>
  </header>
  {#if linked}
    <a class={['title', { big }]} href="/m/{msg.id}" onclick={(e) => (e.preventDefault(), go(`/m/${msg.id}`))}>{msg.title}</a>
    {#if preview}<p class="text">{preview}</p>{/if}
    {#if msg.has_image}
      <a class="thumb" href="/m/{msg.id}" onclick={(e) => (e.preventDefault(), go(`/m/${msg.id}`))}>
        <img src="/api/app/messages/{msg.id}/image" alt="" loading="lazy" />
      </a>
    {/if}
  {:else}
    <h1 class={['title', { big }]}>{msg.title}</h1>
    <p class="by">{t('fromSender', { sender: msg.sender })} · {clock(msg.created_at)}</p>
  {/if}
  {#if msg.status === 'open'}
    <div class="actions"><Answer {msg} color={stream.color} {limit} {onDone} /></div>
  {/if}
</article>

<style>
  .card {
    position: relative;
    padding: 18px;
    border-radius: 28px;
    color: var(--ink);
    /* Always draw form controls on the coloured card in the light scheme. */
    color-scheme: light;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
  }
  .who {
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--ink-soft);
  }
  .when {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    font-weight: 600;
  }
  .title {
    margin-top: 12px;
    font-size: 26px;
    font-weight: 700;
    letter-spacing: -0.03em;
    line-height: 1.1;
    overflow-wrap: anywhere;
  }
  .title.big {
    font-size: 30px;
    line-height: 1.08;
  }
  .text {
    margin-top: 8px;
    color: var(--ink-soft);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .thumb {
    display: block;
    margin-top: 12px;
    border-radius: 16px;
    overflow: hidden;
    background: var(--well);
  }
  .thumb img {
    display: block;
    width: 100%;
    max-height: 180px;
    object-fit: cover;
  }
  .by {
    margin-top: 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-soft);
  }
  .actions {
    margin-top: 16px;
  }
</style>
