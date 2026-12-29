import { api, Offline } from './api.js';
import { formatLocale, t } from './i18n.svelte.js';
import { syncPush } from './push.js';

const CACHE_KEY = 'jo-state';

export const app = $state({
  /** loading | ok | login | offline */
  status: 'loading',
  data: null,
  /** Time (ms) of the last state while only the saved one is being shown. */
  staleSince: null,
  route: location.pathname,
});

export function go(path) {
  if (path !== location.pathname) history.pushState({}, '', path);
  app.route = path;
  window.scrollTo(0, 0);
}
window.addEventListener('popstate', () => (app.route = location.pathname));

export async function refresh() {
  try {
    const data = await api('/api/app/state');
    app.data = data;
    app.status = 'ok';
    app.staleSince = null;
    try {
      localStorage.setItem(CACHE_KEY, JSON.stringify({ at: Date.now(), data }));
    } catch {}
    setBadge(data);
    syncPush(data.vapid_key, false).catch(() => {});
  } catch (e) {
    if (e instanceof Offline) {
      if (!app.data) {
        try {
          const saved = JSON.parse(localStorage.getItem(CACHE_KEY));
          if (saved) {
            app.data = saved.data;
            app.staleSince = saved.at;
          }
        } catch {}
      } else if (!app.staleSince) {
        app.staleSince = Date.now();
      }
      app.status = 'offline';
    } else if (e.status === 401) {
      app.status = 'login';
      app.data = null;
      try {
        localStorage.removeItem(CACHE_KEY);
      } catch {}
    } else {
      app.status = 'offline';
    }
  }
}

function setBadge(data) {
  if (!navigator.setAppBadge) return;
  const quiet = new Set(data.streams.filter((s) => s.push === 'off').map((s) => s.id));
  const n = data.messages.filter((m) => !quiet.has(m.stream)).length;
  (n ? navigator.setAppBadge(n) : navigator.clearAppBadge()).catch(() => {});
}

/** Removes a message from the inbox once the server has confirmed it is closed. */
export function removeMessage(id) {
  if (app.data) app.data.messages = app.data.messages.filter((m) => m.id !== id);
  if (app.data) setBadge(app.data);
}

export function streamOf(id) {
  return (app.data && app.data.streams.find((s) => s.id === id)) || { id, name: id, color: '#9a9aa3', push: 'loud' };
}

export function hasActions(m) {
  const a = m.actions || {};
  return !!((a.buttons && a.buttons.length) || a.select || a.text);
}

export function clock(ts) {
  const d = new Date(ts * 1000);
  const locale = formatLocale();
  const time = d.toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' });
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(d).setHours(0, 0, 0, 0)) / 86400000);
  if (days === 0) return time;
  if (days === 1) return `${new Intl.RelativeTimeFormat(locale, { numeric: 'auto' }).format(-1, 'day')}, ${time}`;
  return `${d.toLocaleDateString(locale, { day: '2-digit', month: '2-digit' })}, ${time}`;
}

export function remaining(expiresAt) {
  const s = expiresAt - Date.now() / 1000;
  if (s <= 0) return t('expired');
  const [n, unit] = s < 90 ? [Math.max(1, Math.round(s)), 'second'] : s < 5400 ? [Math.round(s / 60), 'minute'] : s < 172800 ? [Math.round(s / 3600), 'hour'] : [Math.round(s / 86400), 'day'];
  const time = new Intl.NumberFormat(formatLocale(), { style: 'unit', unit, unitDisplay: unit === 'day' ? 'long' : 'short' }).format(n);
  return t('timeLeft', { time });
}

/** Describes an answer for the user. Given the message `m`, the server's "read" marker on a message without choices is translated. */
export function describeAnswer(a, m) {
  if (!a) return '';
  const parts = [];
  if (a.action) parts.push(m && !hasActions(m) && a.action === 'read' ? t('read') : a.action);
  if (a.selected && a.selected.length) parts.push(a.selected.join(', '));
  if (a.text) parts.push(t('quote', { text: a.text }));
  return parts.join(' · ');
}
