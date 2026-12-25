<script>
  import { onMount } from 'svelte';
  import Detail from './Detail.svelte';
  import History from './History.svelte';
  import Inbox from './Inbox.svelte';
  import Settings from './Settings.svelte';
  import Icon from './lib/Icon.svelte';
  import { app, go, refresh } from './lib/store.svelte.js';

  let scroller = $state(null);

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

  const detail = $derived(app.route.startsWith('/m/') ? decodeURIComponent(app.route.slice(3)) : null);
  const tab = $derived(app.route === '/einstellungen' ? 'settings' : app.route === '/verlauf' ? 'history' : 'inbox');
  const since = $derived(app.staleSince ? new Date(app.staleSince).toLocaleTimeString('de-DE', { hour: '2-digit', minute: '2-digit' }) : '');
  const tabs = [
    { id: 'inbox', path: '/', label: 'Posteingang', icon: 'inbox' },
    { id: 'history', path: '/verlauf', label: 'Verlauf', icon: 'clock' },
    { id: 'settings', path: '/einstellungen', label: 'Einstellungen', icon: 'sliders' },
  ];
</script>

<div class="shell">
  <div class="scroll" bind:this={scroller}>
    <main>
      {#if app.status === 'offline'}
        <div class="banner" role="status">
          <span class="bad"><Icon name="nowifi" size={20} /></span>
          <div>
            <strong>Server nicht erreichbar</strong><br />
            <span class="muted">Ist WireGuard an?{since ? ` Angezeigt wird der Stand von ${since}.` : ''}</span>
          </div>
          <button class="pill retry" onclick={refresh}>Erneut</button>
        </div>
      {/if}

      {#if app.status === 'login'}
        <section class="center">
          <h1>Jo</h1>
          <p class="muted">Posteingang für alles, was dein Server und deine Agenten melden oder fragen.</p>
          <a class="pill primary" href="/auth/login">Anmelden</a>
        </section>
      {:else if app.status === 'loading'}
        <p class="muted wait">Lädt …</p>
      {:else if !app.data}
        <p class="muted wait">Noch kein gespeicherter Stand auf diesem Gerät.</p>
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

  {#if app.data && !detail}
    <nav aria-label="Hauptnavigation">
      {#each tabs as t (t.id)}
        <a class={{ on: tab === t.id }} href={t.path} aria-current={tab === t.id ? 'page' : undefined} onclick={(e) => (e.preventDefault(), go(t.path))}>
          <Icon name={t.icon} size={22} width={1.9} />{t.label}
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
    overflow-y: auto;
    overscroll-behavior-y: contain;
    -webkit-overflow-scrolling: touch;
  }
  main {
    max-width: 480px;
    margin: 0 auto;
    padding: calc(env(safe-area-inset-top) + 22px) 20px 28px;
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
    padding: 10px 20px calc(env(safe-area-inset-bottom) + 10px);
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
    min-height: 48px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    color: var(--mu);
  }
  nav a.on {
    color: var(--fg);
  }
</style>
