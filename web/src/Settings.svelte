<script>
  import { api, Offline } from './lib/api.js';
  import { currentEndpoint, isIos, isStandalone, pushSupported, syncPush } from './lib/push.js';
  import { app, clock, refresh } from './lib/store.svelte.js';

  let mine = $state(null);
  let message = $state('');
  let busy = $state(false);
  const permission = $derived(pushSupported() ? Notification.permission : 'unsupported');
  const devices = $derived(app.data ? app.data.devices : []);
  const active = $derived(devices.filter((d) => !d.gone_at));
  const needsInstall = isIos() && !isStandalone();

  currentEndpoint().then((e) => (mine = e));

  async function enable() {
    busy = true;
    message = '';
    try {
      mine = await syncPush(app.data.vapid_key, true);
      message = mine ? '' : 'Mitteilungen sind für Jo nicht erlaubt. Das lässt sich in den Einstellungen des Geräts ändern.';
      await refresh();
    } catch (e) {
      message = e instanceof Offline ? 'Server nicht erreichbar.' : `Push ließ sich nicht einschalten: ${e.message}`;
    }
    busy = false;
  }

  async function test() {
    busy = true;
    message = '';
    try {
      const r = await api('/api/app/push/test', { method: 'POST' });
      app.data.devices = r.devices;
      message = `Vom Push-Dienst angenommen: ${r.delivered} von ${active.length}.`;
    } catch (e) {
      message = e instanceof Offline ? 'Server nicht erreichbar.' : e.message;
    }
    busy = false;
  }

  async function logout() {
    await api('/auth/logout', { method: 'POST' }).catch(() => {});
    try {
      localStorage.clear();
    } catch {}
    location.href = '/';
  }

  const modes = { laut: 'Laut', leise: 'Leise', aus: 'Aus' };
</script>

<h1>Einstellungen</h1>

<h2>Push</h2>
<div class="card">
  {#if needsInstall}
    <p class="pad">Auf dem iPhone gibt es Push nur für die installierte App: in Safari „Teilen“, dann „Zum Home-Bildschirm“, und Jo von dort öffnen.</p>
  {:else if permission === 'unsupported'}
    <p class="pad">Dieser Browser kann keine Push-Mitteilungen empfangen.</p>
  {:else if !mine}
    <div class="pad"><button class="pill primary" onclick={enable} disabled={busy || !app.data}>Push auf diesem Gerät einschalten</button></div>
  {/if}
  {#each devices as d (d.endpoint)}
    <div class="line">
      <div class="two">
        <strong>{d.endpoint === mine ? 'Dieses Gerät' : d.label || 'Gerät'}</strong>
        {#if d.gone_at}
          <span class="small bad">Anmeldung abgelaufen. Jo dort öffnen, dann erneuert sie sich.</span>
        {:else if d.last_error}
          <span class="small bad">{d.last_error}</span>
        {:else}
          <span class="small muted">{d.last_ok_at ? `zuletzt zugestellt ${clock(d.last_ok_at)}` : 'angemeldet, noch nichts zugestellt'}</span>
        {/if}
      </div>
      <span class={['dot', { off: d.gone_at || d.last_error }]} role="img" aria-label={d.gone_at || d.last_error ? 'gestört' : 'aktiv'}></span>
    </div>
  {/each}
  {#if active.length}
    <div class="pad"><button class="pill" onclick={test} disabled={busy}>Test-Push an alle Geräte</button></div>
  {/if}
</div>
{#if message}<p class="hint" role="status">{message}</p>{/if}
<p class="hint muted">Jede Meldung geht an alle Geräte, auf denen Jo installiert und Push erlaubt ist.</p>

<h2>Streams</h2>
<div class="card">
  {#each app.data ? app.data.streams : [] as s (s.id)}
    <div class="line">
      <span class="name"><span class="swatch" style="background: {s.color}"></span><strong>{s.name}</strong></span>
      <span class="muted">{modes[s.push] || s.push}</span>
    </div>
  {/each}
</div>

<h2>Allgemein</h2>
<div class="card">
  <div class="line">
    <strong>Angemeldet</strong>
    <button class="pill slim" onclick={logout}>Abmelden</button>
  </div>
</div>

<style>
  h1 {
    font-size: 28px;
    font-weight: 700;
    letter-spacing: -0.03em;
  }
  h2 {
    margin: 26px 4px 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--mu);
  }
  .card {
    background: var(--sf);
    border-radius: 24px;
    padding: 0 16px;
  }
  .line {
    min-height: 60px;
    padding: 10px 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    border-bottom: 1px solid var(--ln);
  }
  .card > :last-child {
    border-bottom: 0;
  }
  .pad {
    padding: 14px 0;
    display: flex;
    border-bottom: 1px solid var(--ln);
  }
  .pad .pill {
    flex: 1;
  }
  .two {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .bad {
    color: var(--dg);
    overflow-wrap: anywhere;
  }
  .dot {
    width: 12px;
    height: 12px;
    flex: none;
    border-radius: 50%;
    background: #6ee7b7;
  }
  .dot.off {
    background: var(--dg);
  }
  .name {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .swatch {
    width: 22px;
    height: 22px;
    border-radius: 8px;
  }
  .hint {
    margin: 8px 4px 0;
    font-size: 13px;
  }
  .pill.slim {
    height: 44px;
    padding: 0 16px;
    font-size: 13px;
  }
</style>
