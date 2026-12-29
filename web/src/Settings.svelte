<script>
  import Icon from './lib/Icon.svelte';
  import { api, Offline } from './lib/api.js';
  import { i18n, languages, setLanguage, t } from './lib/i18n.svelte.js';
  import { currentEndpoint, isIos, isStandalone, pushSupported, syncPush } from './lib/push.js';
  import { app, clock, refresh } from './lib/store.svelte.js';

  let mine = $state(null);
  let message = $state('');
  let busy = $state(false);
  const permission = $derived(pushSupported() ? Notification.permission : 'unsupported');
  const devices = $derived(app.data ? app.data.devices : []);
  const active = $derived(devices.filter((d) => !d.gone_at));
  const streams = $derived(app.data ? app.data.streams : []);
  const senders = $derived(app.data && app.data.senders ? app.data.senders : []);
  const needsInstall = isIos() && !isStandalone();

  currentEndpoint().then((e) => (mine = e));

  const modes = { loud: 'pushLoud', silent: 'pushSilent', off: 'pushOff' };
  const palette = ['#ff8577', '#9d8cff', '#ffc857', '#6ee7b7', '#5cc8ff', '#f497da', '#ffa36c', '#a3e635'];

  // Managing devices (push recipients)
  let editingDevice = $state(null);
  let deviceLabel = $state('');
  let confirmDeleteDevice = $state(null);

  // Managing streams
  let editingStream = $state(null);
  let streamForm = $state({ id: '', name: '', push: 'loud', color: '#9d8cff' });
  let addingStream = $state(false);
  let streamError = $state('');

  // Managing senders
  let addingSender = $state(false);
  let editingSender = $state(null);
  let senderForm = $state({ name: '', streams: [], hooksText: '', inbound: '' });
  let presets = $state([]);
  let senderError = $state('');
  let createdToken = $state('');
  let createdUrl = $state('');
  let copied = $state('');
  let confirmRevoke = $state(null);

  async function enable() {
    busy = true;
    message = '';
    try {
      mine = await syncPush(app.data.vapid_key, true);
      message = mine ? '' : t('notificationsDenied');
      await refresh();
    } catch (e) {
      message = e instanceof Offline ? t('offline') : t('pushEnableFailed', { error: e.message });
    }
    busy = false;
  }

  async function test() {
    busy = true;
    message = '';
    try {
      const r = await api(`/api/app/push/test?locale=${i18n.locale}`, { method: 'POST' });
      app.data.devices = r.devices;
      message = t('pushAccepted', { delivered: r.delivered, total: active.length });
    } catch (e) {
      message = e instanceof Offline ? t('offline') : e.message;
    }
    busy = false;
  }

  function startEditStream(s) {
    addingStream = false;
    streamError = '';
    if (editingStream === s.id) {
      editingStream = null;
      return;
    }
    editingStream = s.id;
    streamForm = { id: s.id, name: s.name, push: s.push, color: s.color };
  }

  function startAddStream() {
    editingStream = null;
    streamError = '';
    addingStream = !addingStream;
    streamForm = { id: '', name: '', push: 'loud', color: palette[streams.length % palette.length] };
  }

  async function saveStream(e) {
    e.preventDefault();
    streamError = '';
    busy = true;
    try {
      if (addingStream) {
        await api('/api/app/streams', { method: 'POST', body: streamForm });
        addingStream = false;
      } else if (editingStream) {
        await api(`/api/app/streams/${encodeURIComponent(editingStream)}`, {
          method: 'PATCH',
          body: { name: streamForm.name, push: streamForm.push, color: streamForm.color },
        });
        editingStream = null;
      }
      await refresh();
    } catch (err) {
      streamError = err instanceof Offline ? t('offline') : err.message;
    }
    busy = false;
  }

  async function removeStream(id) {
    streamError = '';
    busy = true;
    try {
      await api(`/api/app/streams/${encodeURIComponent(id)}`, { method: 'DELETE' });
      editingStream = null;
      await refresh();
    } catch (err) {
      streamError = err instanceof Offline ? t('offline') : err.message;
    }
    busy = false;
  }

  function startAddSender() {
    editingSender = null;
    senderError = '';
    createdToken = '';
    addingSender = !addingSender;
    senderForm = { name: '', streams: streams.length ? [streams[0].id] : [], hooksText: '', inbound: '' };
    loadPresets();
  }

  function startEditSender(s) {
    addingSender = false;
    senderError = '';
    confirmRevoke = null;
    if (editingSender === s.id) {
      editingSender = null;
      return;
    }
    editingSender = s.id;
    senderForm = { name: s.name, streams: [...s.streams], hooksText: (s.hooks || []).join('\n'), inbound: s.inbound || '' };
    loadPresets();
  }

  async function loadPresets() {
    if (!presets.length) presets = await api('/api/app/presets').catch(() => []);
  }

  function toggleStream(id) {
    if (senderForm.streams.includes(id)) senderForm.streams = senderForm.streams.filter((x) => x !== id);
    else senderForm.streams = [...senderForm.streams, id];
  }

  function parseHooks(txt) {
    return txt
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter(Boolean);
  }

  async function saveSender(e) {
    e.preventDefault();
    senderError = '';
    busy = true;
    try {
      const hooks = parseHooks(senderForm.hooksText);
      if (addingSender) {
        const r = await api('/api/app/senders', { method: 'POST', body: { name: senderForm.name, streams: senderForm.streams, hooks, inbound: senderForm.inbound } });
        createdToken = r.token;
        createdUrl = r.sender.inbound ? `${location.origin}/api/v1/hooks/${r.token}` : '';
        copied = '';
        addingSender = false;
      } else if (editingSender !== null) {
        await api(`/api/app/senders/${editingSender}`, { method: 'PATCH', body: { streams: senderForm.streams, hooks, inbound: senderForm.inbound } });
        editingSender = null;
      }
      await refresh();
    } catch (err) {
      senderError = err instanceof Offline ? t('offline') : err.message;
    }
    busy = false;
  }

  async function revoke(id) {
    if (confirmRevoke !== id) {
      confirmRevoke = id;
      return;
    }
    busy = true;
    senderError = '';
    try {
      await api(`/api/app/senders/${id}/revoke`, { method: 'POST' });
      confirmRevoke = null;
      editingSender = null;
      await refresh();
    } catch (err) {
      senderError = err instanceof Offline ? t('offline') : err.message;
    }
    busy = false;
  }

  async function copy(text) {
    try {
      await navigator.clipboard.writeText(text);
      copied = text;
    } catch {}
  }

  function startEditDevice(d) {
    message = '';
    confirmDeleteDevice = null;
    if (editingDevice === d.endpoint) {
      editingDevice = null;
      return;
    }
    editingDevice = d.endpoint;
    deviceLabel = d.label || (d.endpoint === mine ? t('thisDevice') : '');
  }

  async function saveDevice(e) {
    e.preventDefault();
    if (!editingDevice) return;
    busy = true;
    message = '';
    try {
      const r = await api('/api/app/push/devices', { method: 'PATCH', body: { endpoint: editingDevice, label: deviceLabel } });
      app.data.devices = r.devices;
      editingDevice = null;
    } catch (err) {
      message = err instanceof Offline ? t('offline') : err.message;
    }
    busy = false;
  }

  async function removeDevice(endpoint) {
    if (confirmDeleteDevice !== endpoint) {
      confirmDeleteDevice = endpoint;
      return;
    }
    busy = true;
    message = '';
    try {
      if (endpoint === mine && 'serviceWorker' in navigator) {
        const reg = await navigator.serviceWorker.getRegistration();
        const sub = reg && (await reg.pushManager.getSubscription());
        if (sub && sub.endpoint === endpoint) await sub.unsubscribe().catch(() => {});
        mine = null;
      }
      const r = await api('/api/app/push/devices', { method: 'DELETE', body: { endpoint } });
      app.data.devices = r.devices;
      confirmDeleteDevice = null;
      editingDevice = null;
    } catch (err) {
      message = err instanceof Offline ? t('offline') : err.message;
    }
    busy = false;
  }

  async function logout() {
    await api('/auth/logout', { method: 'POST' }).catch(() => {});
    try {
      localStorage.clear();
    } catch {}
    // The language is a device preference, not account data: keep it across sign-out.
    setLanguage(i18n.choice);
    location.href = '/';
  }
</script>

{#snippet inboundField()}
  <div class="fld">
    <span>{t('inboundLabel')}</span>
    {#if presets.length}
      <div class="checks">
        {#each presets as p (p.name)}
          <button type="button" class={['chk', { on: senderForm.inbound === p.mapping }]} onclick={() => (senderForm.inbound = p.mapping)}>{t('presetName', { name: p.name })}</button>
        {/each}
      </div>
    {/if}
    <textarea
      class="code"
      rows={senderForm.inbound ? 12 : 2}
      bind:value={senderForm.inbound}
      aria-label={t('inboundAria')}
      autocapitalize="off"
      autocomplete="off"
      spellcheck="false"
    ></textarea>
    {#if senderForm.inbound}
      <span>{t('url')}: <span class="addr">{location.origin}/api/v1/hooks/&lt;token&gt;</span></span>
    {/if}
  </div>
{/snippet}

<h1>{t('settings')}</h1>

<h2>{t('push')}</h2>
<div class="card">
  {#if needsInstall}
    <p class="pad">{t('installFirst')}</p>
  {:else if permission === 'unsupported'}
    <p class="pad">{t('pushUnsupported')}</p>
  {:else if !mine}
    <div class="pad"><button class="pill primary" onclick={enable} disabled={busy || !app.data}>{t('enablePush')}</button></div>
  {/if}
  {#each devices as d (d.endpoint)}
    <button class="line btn-line" onclick={() => startEditDevice(d)}>
      <div class="two">
        <strong>{d.label || (d.endpoint === mine ? t('thisDevice') : t('device'))}{#if d.label && d.endpoint === mine} <span class="small muted">· {t('thisDeviceSuffix')}</span>{/if}</strong>
        {#if d.gone_at}
          <span class="small bad">{t('subscriptionGone')}</span>
        {:else if d.last_error}
          <span class="small bad">{d.last_error}</span>
        {:else}
          <span class="small muted">{d.last_ok_at ? t('lastDelivered', { time: clock(d.last_ok_at) }) : t('subscribedNothingYet')}</span>
        {/if}
      </div>
      <span class={['dot', { off: d.gone_at || d.last_error }]} role="img" aria-label={d.gone_at || d.last_error ? t('statusFailing') : t('statusActive')}></span>
    </button>
    {#if editingDevice === d.endpoint}
      <form class="form" onsubmit={saveDevice}>
        <label class="fld"><span>{t('name')}</span><input type="text" bind:value={deviceLabel} required maxlength="60" placeholder={t('deviceNameExample')} /></label>
        <div class="btns">
          <button class="pill primary slim" type="submit" disabled={busy}>{t('save')}</button>
          <button class="pill slim danger" type="button" disabled={busy} onclick={() => removeDevice(d.endpoint)}>
            {confirmDeleteDevice === d.endpoint ? t('confirmDelete') : t('delete')}
          </button>
        </div>
      </form>
    {/if}
  {/each}
  {#if active.length}
    <div class="pad"><button class="pill" onclick={test} disabled={busy}>{t('testPush')}</button></div>
  {/if}
</div>
{#if message}<p class="hint" role="status">{message}</p>{/if}
<p class="hint muted">{t('pushHint')}</p>

<div class="sec">
  <h2>{t('streams')}</h2>
  <button class="act" onclick={startAddStream}><Icon name="plus" size={15} width={2.4} />{t('add')}</button>
</div>
<div class="card">
  {#if addingStream}
    <form class="form" onsubmit={saveStream}>
      <label class="fld"><span>{t('streamIdLabel')}</span><input type="text" bind:value={streamForm.id} required maxlength="32" /></label>
      <label class="fld"><span>{t('name')}</span><input type="text" bind:value={streamForm.name} placeholder={streamForm.id || t('displayName')} maxlength="40" /></label>
      <div class="seg">
        {#each ['loud', 'silent', 'off'] as m}
          <button type="button" class={{ on: streamForm.push === m }} onclick={() => (streamForm.push = m)}>{t(modes[m])}</button>
        {/each}
      </div>
      <div class="colors">
        {#each palette as col}
          <button type="button" class={['col', { on: streamForm.color === col }]} style="background: {col}" aria-label={col} onclick={() => (streamForm.color = col)}></button>
        {/each}
      </div>
      <div class="btns">
        <button class="pill primary slim" type="submit" disabled={busy}>{t('create')}</button>
        <button class="pill slim" type="button" onclick={() => (addingStream = false)}>{t('cancel')}</button>
      </div>
    </form>
  {/if}
  {#each streams as s (s.id)}
    <button class="line btn-line" onclick={() => startEditStream(s)}>
      <span class="name"><span class="swatch" style="background: {s.color}"></span><strong>{s.name}</strong></span>
      <span class="muted">{modes[s.push] ? t(modes[s.push]) : s.push}</span>
    </button>
    {#if editingStream === s.id}
      <form class="form" onsubmit={saveStream}>
        <label class="fld"><span>{t('nameWithId', { id: s.id })}</span><input type="text" bind:value={streamForm.name} required maxlength="40" /></label>
        <div class="seg">
          {#each ['loud', 'silent', 'off'] as m}
            <button type="button" class={{ on: streamForm.push === m }} onclick={() => (streamForm.push = m)}>{t(modes[m])}</button>
          {/each}
        </div>
        <div class="colors">
          {#each palette as col}
            <button type="button" class={['col', { on: streamForm.color === col }]} style="background: {col}" aria-label={col} onclick={() => (streamForm.color = col)}></button>
          {/each}
        </div>
        <div class="btns">
          <button class="pill primary slim" type="submit" disabled={busy}>{t('save')}</button>
          <button class="pill slim danger" type="button" disabled={busy} onclick={() => removeStream(s.id)}>{t('delete')}</button>
        </div>
      </form>
    {/if}
  {/each}
</div>
{#if streamError}<p class="hint bad" role="alert">{streamError}</p>{/if}

<div class="sec">
  <h2>{t('senders')}</h2>
  <button class="act" onclick={startAddSender}><Icon name="plus" size={15} width={2.4} />{t('add')}</button>
</div>
{#if createdToken}
  <div class="token-box" role="status">
    <strong>{t('newToken')}</strong>
    <code>{createdToken}</code>
    {#if createdUrl}
      <strong>{t('webhookUrlWithToken')}</strong>
      <code>{createdUrl}</code>
    {/if}
    <div class="btns">
      <button class="pill primary slim" onclick={() => copy(createdToken)}><Icon name="copy" size={15} />{copied === createdToken ? t('copied') : t('copy')}</button>
      {#if createdUrl}
        <button class="pill slim" onclick={() => copy(createdUrl)}>{copied === createdUrl ? t('copied') : t('copyUrl')}</button>
      {/if}
      <button class="pill slim" onclick={() => (createdToken = '')}>{t('hide')}</button>
    </div>
  </div>
{/if}
<div class="card">
  {#if addingSender}
    <form class="form" onsubmit={saveSender}>
      <label class="fld"><span>{t('senderNameLabel')}</span><input type="text" bind:value={senderForm.name} required maxlength="60" /></label>
      <div class="fld">
        <span>{t('allowedStreams')}</span>
        <div class="checks">
          {#each streams as s (s.id)}
            <button type="button" class={['chk', { on: senderForm.streams.includes(s.id) }]} onclick={() => toggleStream(s.id)}>
              <span class="mini-dot" style="background: {s.color}"></span>{s.name}
            </button>
          {/each}
        </div>
      </div>
      <label class="fld">
        <span>{t('hookPrefixesOptional')}</span>
        <textarea rows="2" bind:value={senderForm.hooksText} placeholder="http://nodered:1880/hooks/"></textarea>
      </label>
      {@render inboundField()}
      <div class="btns">
        <button class="pill primary slim" type="submit" disabled={busy || !senderForm.streams.length}>{t('create')}</button>
        <button class="pill slim" type="button" onclick={() => (addingSender = false)}>{t('cancel')}</button>
      </div>
    </form>
  {/if}
  {#each senders as s (s.id)}
    <button class="line btn-line" disabled={!!s.revoked_at} onclick={() => startEditSender(s)}>
      <div class="two">
        <strong>{s.name}</strong>
        <span class="small muted">
          {s.streams.join(', ')}
          {#if s.revoked_at} · {t('revoked')}{:else if s.last_used_at} · {t('lastUsed', { time: clock(s.last_used_at) })}{:else} · {t('neverUsed')}{/if}
        </span>
      </div>
      <span class={['dot', { off: !!s.revoked_at }]} role="img" aria-label={s.revoked_at ? t('revoked') : t('statusActive')}></span>
    </button>
    {#if editingSender === s.id && !s.revoked_at}
      <form class="form" onsubmit={saveSender}>
        <div class="fld">
          <span>{t('allowedStreams')}</span>
          <div class="checks">
            {#each streams as st (st.id)}
              <button type="button" class={['chk', { on: senderForm.streams.includes(st.id) }]} onclick={() => toggleStream(st.id)}>
                <span class="mini-dot" style="background: {st.color}"></span>{st.name}
              </button>
            {/each}
          </div>
        </div>
        <label class="fld">
          <span>{t('hookPrefixes')}</span>
          <textarea rows="2" bind:value={senderForm.hooksText} placeholder="http://nodered:1880/hooks/"></textarea>
        </label>
        {@render inboundField()}
        <div class="btns">
          <button class="pill primary slim" type="submit" disabled={busy || !senderForm.streams.length}>{t('save')}</button>
          <button class="pill slim danger" type="button" disabled={busy} onclick={() => revoke(s.id)}>
            {confirmRevoke === s.id ? t('confirmRevoke') : t('revoke')}
          </button>
        </div>
      </form>
    {/if}
  {/each}
  {#if !senders.length && !addingSender}
    <p class="pad muted small">{t('noSenders')}</p>
  {/if}
</div>
{#if senderError}<p class="hint bad" role="alert">{senderError}</p>{/if}

<h2>{t('general')}</h2>
<div class="card">
  <label class="line">
    <strong>{t('language')}</strong>
    <select value={i18n.choice || ''} onchange={(e) => setLanguage(e.currentTarget.value)}>
      <option value="">{t('languageAuto')}</option>
      {#each Object.entries(languages) as [code, name] (code)}
        <option value={code}>{name}</option>
      {/each}
    </select>
  </label>
  <div class="line">
    <strong>{t('signedIn')}</strong>
    <button class="pill slim" onclick={logout}>{t('signOut')}</button>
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
  .sec {
    margin: 26px 4px 8px;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .sec h2 {
    margin: 0;
  }
  .act {
    height: 36px;
    padding: 0 12px;
    border-radius: 18px;
    background: var(--sf);
    font-size: 13px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .card {
    background: var(--sf);
    border-radius: 24px;
    padding: 0 16px;
  }
  .line {
    min-height: 60px;
    width: 100%;
    padding: 10px 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    text-align: left;
    border-bottom: 1px solid var(--ln);
  }
  .btn-line:disabled {
    opacity: 0.55;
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
  select {
    height: 44px;
    padding: 0 12px;
    border: 0;
    border-radius: 22px;
    background: var(--s2);
    color: var(--fg);
    font: inherit;
    font-size: 13px;
    font-weight: 700;
  }
  .pill.slim {
    height: 44px;
    padding: 0 16px;
    font-size: 13px;
  }
  .pill.danger {
    color: var(--dg);
  }
  .form {
    padding: 14px 0;
    display: flex;
    flex-direction: column;
    gap: 12px;
    border-bottom: 1px solid var(--ln);
  }
  .fld {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
    font-weight: 600;
    color: var(--mu);
  }
  .fld input,
  .fld textarea {
    width: 100%;
    padding: 10px 12px;
    border-radius: 14px;
    border: 1px solid var(--ln);
    background: var(--bg);
    color: var(--fg);
    font-weight: 500;
  }
  .fld .code {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    white-space: pre;
    overflow-x: auto;
  }
  .addr {
    overflow-wrap: anywhere;
  }
  .seg {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
    padding: 4px;
    border-radius: 16px;
    background: var(--bg);
  }
  .seg button {
    height: 36px;
    border-radius: 12px;
    font-size: 13px;
    font-weight: 700;
    color: var(--mu);
  }
  .seg button.on {
    background: var(--fg);
    color: var(--bg);
  }
  .colors {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
  }
  .col {
    width: 28px;
    height: 28px;
    border-radius: 10px;
  }
  .col.on {
    outline: 2px solid var(--fg);
    outline-offset: 2px;
  }
  .checks {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .chk {
    height: 36px;
    padding: 0 12px;
    border-radius: 18px;
    background: var(--bg);
    color: var(--mu);
    font-size: 13px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .chk.on {
    background: var(--fg);
    color: var(--bg);
  }
  .mini-dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
  }
  .btns {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .token-box {
    margin-bottom: 12px;
    padding: 16px;
    border-radius: 24px;
    background: var(--sf);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .token-box code {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 13px;
    padding: 10px 12px;
    border-radius: 12px;
    background: var(--bg);
    word-break: break-all;
    user-select: all;
  }
</style>
