<script>
  import { onMount } from 'svelte';
  import Detail from './Detail.svelte';
  import History from './History.svelte';
  import Inbox from './Inbox.svelte';
  import Settings from './Settings.svelte';
  import Icon from './lib/Icon.svelte';
  import { formatLocale, i18n, t } from './lib/i18n.svelte.js';
  import { app, go, refresh } from './lib/store.svelte.js';

  let scroller = $state(null);
  let pull = $state(0);
  let reloading = $state(false);
  let touchStart = null;
  let pulling = false;
  const PULL_THRESHOLD = 56;

  onMount(() => {
    refresh();
    const tick = setInterval(() => document.visibilityState === 'visible' && refresh(), 20000);
    const wake = () => document.visibilityState === 'visible' && refresh();
    document.addEventListener('visibilitychange', wake);
    window.addEventListener('online', wake);
    return () => {
      clearInterval(tick);
      document.removeEventListener('visibilitychange', wake);
      window.removeEventListener('online', wake);
    };
  });

  $effect(() => {
    app.route;
    if (scroller) scroller.scrollTop = 0;
  });

  function onTouchStart(e) {
    if (reloading || !scroller || scroller.scrollTop > 0 || e.touches.length !== 1) return;
    if (e.target.closest('input, textarea')) return;
    touchStart = { x: e.touches[0].clientX, y: e.touches[0].clientY };
    pulling = false;
  }

  function onTouchMove(e) {
    if (!touchStart || reloading || e.touches.length !== 1) return;
    const dx = e.touches[0].clientX - touchStart.x;
    const dy = e.touches[0].clientY - touchStart.y;
    if (!pulling) {
      if (dy <= 6 || Math.abs(dx) > dy) {
        if (Math.abs(dx) > 10 || dy < -6) touchStart = null;
        return;
      }
      if (scroller && scroller.scrollTop > 0) {
        touchStart = null;
        return;
      }
      pulling = true;
    }
    if (dy > 0) {
      e.preventDefault();
      pull = Math.min(84, dy * 0.45);
    } else {
      pull = 0;
    }
  }

  async function onTouchEnd() {
    if (!touchStart) return;
    const triggered = pulling && pull >= PULL_THRESHOLD;
    touchStart = null;
    pulling = false;
    if (!triggered) {
      pull = 0;
      return;
    }
    reloading = true;
    pull = 44;
    try {
      const r = await fetch('/healthz', { cache: 'no-store' });
      if (r.ok) {
        location.reload();
        return;
      }
    } catch {}
    await refresh();
    reloading = false;
    pull = 0;
  }

  const detail = $derived(app.route.startsWith('/m/') ? decodeURIComponent(app.route.slice(3)) : null);
  const tab = $derived(detail ? '' : app.route === '/settings' ? 'settings' : app.route === '/history' ? 'history' : 'inbox');
  const since = $derived(app.staleSince ? new Date(app.staleSince).toLocaleTimeString(formatLocale(), { hour: '2-digit', minute: '2-digit' }) : '');
  const tabs = [
    { id: 'inbox', path: '/', icon: 'inbox' },
    { id: 'history', path: '/history', icon: 'clock' },
    { id: 'settings', path: '/settings', icon: 'sliders' },
  ];
  $effect(() => {
    document.documentElement.lang = i18n.locale;
  });
</script>

<div class="shell">
  <div class="scroll" bind:this={scroller} ontouchstart={onTouchStart} ontouchmove={onTouchMove} ontouchend={onTouchEnd} ontouchcancel={onTouchEnd}>
    {#if pull > 0}
      <div class="ptr" style="height: {pull}px" role="status">
        <span class="muted small">
          {reloading ? t('pullReloading') : pull >= PULL_THRESHOLD ? t('pullRelease') : t('pullHint')}
        </span>
      </div>
    {/if}
    <main>
      {#if app.status === 'offline'}
        <div class="banner" role="status">
          <span class="bad"><Icon name="nowifi" size={20} /></span>
          <div>
            <strong>{t('serverUnreachable')}</strong><br />
            <span class="muted">{t('offlineHint')}{since ? ` ${t('showingStateFrom', { time: since })}` : ''}</span>
          </div>
          <button class="pill retry" onclick={refresh}>{t('retry')}</button>
        </div>
      {/if}

      {#if app.status === 'login'}
        <section class="center">
          <h1>Jo</h1>
          <p class="muted">{t('tagline')}</p>
          <a class="pill primary" href="/auth/login">{t('signIn')}</a>
        </section>
      {:else if app.status === 'loading'}
        <p class="muted wait">{t('loading')}</p>
      {:else if !app.data}
        <p class="muted wait">{t('noSavedState')}</p>
      {:else if detail}
        <Detail id={detail} />
      {:else if tab === 'history'}
        <History />
      {:else if tab === 'settings'}
        <Settings />
      {:else}
        <Inbox />
      {/if}
    </main>
  </div>

  {#if app.data}
    <nav aria-label={t('mainNav')}>
      {#each tabs as item (item.id)}
        <a class={{ on: tab === item.id }} href={item.path} aria-current={tab === item.id ? 'page' : undefined} onclick={(e) => (e.preventDefault(), go(item.path))}>
          <Icon name={item.icon} size={22} width={1.9} />{t(item.id)}
        </a>
      {/each}
    </nav>
  {/if}
</div>

<style>
  .shell {
    height: 100%;
    min-height: 100dvh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    padding-top: env(safe-area-inset-top);
    overflow-y: auto;
    overscroll-behavior-y: contain;
    -webkit-overflow-scrolling: touch;
  }
  .ptr {
    display: flex;
    align-items: flex-end;
    justify-content: center;
    padding-bottom: 6px;
    overflow: hidden;
    font-weight: 600;
  }
  main {
    max-width: 480px;
    margin: 0 auto;
    padding: 22px 20px 28px;
    display: flex;
    flex-direction: column;
  }
  .banner {
    margin-bottom: 16px;
    padding: 12px 12px 12px 16px;
    border-radius: 24px;
    background: var(--sf);
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 13px;
  }
  .banner div {
    flex: 1;
  }
  .bad {
    color: var(--dg);
    display: flex;
  }
  .retry {
    height: 44px;
    padding: 0 14px;
    font-size: 13px;
  }
  .center {
    min-height: 70vh;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    justify-content: center;
    gap: 16px;
  }
  .center h1 {
    font-size: 56px;
    font-weight: 700;
    letter-spacing: -0.04em;
  }
  .wait {
    margin-top: 40px;
  }
  nav {
    flex: none;
    padding: 6px 16px max(calc(env(safe-area-inset-bottom) - 14px), 8px);
    background: var(--bg);
    border-top: 1px solid var(--ln);
    display: flex;
    justify-content: center;
    font-size: 11px;
    font-weight: 600;
  }
  nav a {
    flex: 1;
    max-width: 160px;
    min-height: 44px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
    color: var(--mu);
  }
  nav a.on {
    color: var(--fg);
  }
</style>
