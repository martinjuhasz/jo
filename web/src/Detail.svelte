<script>
  import Card from './lib/Card.svelte';
  import Icon from './lib/Icon.svelte';
  import { api, Offline } from './lib/api.js';
  import { t } from './lib/i18n.svelte.js';
  import { app, describeAnswer, go, refresh, removeMessage } from './lib/store.svelte.js';

  let { id } = $props();
  let msg = $state(null);
  let problem = $state('');

  async function load() {
    problem = '';
    try {
      msg = await api(`/api/app/messages/${id}`);
    } catch (e) {
      // Without the server, fall back to what the last inbox state still holds.
      msg = (app.data && app.data.messages.find((m) => m.id === id)) || null;
      if (e instanceof Offline) problem = msg ? '' : t('messageNotSaved');
      else if (e.status === 404) problem = t('messageGone');
      else if (e.status !== 401) problem = e.message;
    }
  }
  $effect(() => {
    id;
    load();
  });

  const state = $derived(
    !msg || msg.status === 'open'
      ? ''
      : msg.status === 'answered'
        ? t('answeredWith', { answer: describeAnswer(msg.answer, msg) })
        : msg.status === 'expired'
          ? t('expiredNoAnswer')
          : msg.status === 'resolved'
            ? t('resolvedBySender')
            : t('withdrawnBySender'),
  );

  function done() {
    removeMessage(id);
    refresh();
    go('/');
  }

  function back(e) {
    e.preventDefault();
    if (history.length > 1) history.back();
    else go('/');
  }
</script>

<a class="back muted" href="/" onclick={back}><Icon name="back" size={16} width={2.4} />{t('back')}</a>

{#if msg}
  <Card {msg} linked={false} onDone={done} />
  {#if state}<p class={['state', { bad: msg.status === 'expired' }]}>{state}</p>{/if}
  {#if msg.has_image}
    <a class="photo" href="/api/app/messages/{msg.id}/image" target="_blank" rel="noopener noreferrer">
      <img src="/api/app/messages/{msg.id}/image" alt="" loading="lazy" />
    </a>
  {/if}
  {#if msg.body_html}
    <!-- The sender's Markdown, rendered and sanitised by the server. -->
    <div class="body">{@html msg.body_html}</div>
  {/if}
  {#if msg.link}
    <a class="link" href={msg.link} target="_blank" rel="noopener noreferrer"><span>{t('openHost', { host: new URL(msg.link).host })}</span><Icon name="out" size={16} width={2.4} /></a>
  {/if}
{:else if problem}
  <p class="state">{problem}</p>
{/if}

<style>
  .back {
    height: 44px;
    margin-bottom: 8px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 14px;
    font-weight: 600;
  }
  .state {
    margin: 16px 4px 0;
    font-weight: 700;
  }
  .state.bad {
    color: var(--dg);
  }
  .photo {
    display: block;
    margin-top: 14px;
    border-radius: 22px;
    overflow: hidden;
    background: var(--sf);
  }
  .photo img {
    display: block;
    width: 100%;
    max-height: 420px;
    object-fit: contain;
    background: var(--sf);
  }
  .body {
    margin: 18px 4px 0;
    overflow-wrap: anywhere;
  }
  .body :global(p),
  .body :global(ul),
  .body :global(ol),
  .body :global(pre),
  .body :global(blockquote) {
    margin: 0 0 12px;
  }
  .body :global(ul),
  .body :global(ol) {
    padding-left: 18px;
  }
  .body :global(a) {
    text-decoration: underline;
  }
  .body :global(code) {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 13px;
    padding: 2px 6px;
    border-radius: 8px;
    background: var(--s2);
  }
  .body :global(pre) {
    padding: 12px;
    border-radius: 16px;
    background: var(--sf);
    overflow-x: auto;
  }
  .body :global(pre code) {
    padding: 0;
    background: none;
  }
  .link {
    margin-top: 12px;
    min-height: 54px;
    padding: 0 18px;
    border-radius: 27px;
    background: var(--sf);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 14px;
    font-weight: 700;
  }
</style>
