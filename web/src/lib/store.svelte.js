import { api, Offline } from './api.js';
import { syncPush } from './push.js';

const CACHE_KEY = 'jo-state';

export const app = $state({
  /** loading | ok | login | offline */
  status: 'loading',
  data: null,
  /** Zeitpunkt (ms) des letzten Stands, wenn gerade nur der gespeicherte angezeigt wird. */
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
  const quiet = new Set(data.streams.filter((s) => s.push === 'aus').map((s) => s.id));
  const n = data.messages.filter((m) => !quiet.has(m.stream)).length;
  (n ? navigator.setAppBadge(n) : navigator.clearAppBadge()).catch(() => {});
}

/** Nimmt eine Meldung aus dem Posteingang, sobald der Server ihr Ende bestätigt hat. */
export function removeMessage(id) {
  if (app.data) app.data.messages = app.data.messages.filter((m) => m.id !== id);
  if (app.data) setBadge(app.data);
}

export function streamOf(id) {
  return (app.data && app.data.streams.find((s) => s.id === id)) || { id, name: id, color: '#9a9aa3', push: 'laut' };
}

export function hasActions(m) {
  const a = m.actions || {};
  return !!((a.buttons && a.buttons.length) || a.select || a.text);
}

export function clock(ts) {
  const d = new Date(ts * 1000);
  const time = d.toLocaleTimeString('de-DE', { hour: '2-digit', minute: '2-digit' });
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(d).setHours(0, 0, 0, 0)) / 86400000);
  if (days === 0) return time;
  if (days === 1) return `gestern, ${time}`;
  return `${d.toLocaleDateString('de-DE', { day: '2-digit', month: '2-digit' })}, ${time}`;
}

export function remaining(expiresAt) {
  const s = expiresAt - Date.now() / 1000;
  if (s <= 0) return 'abgelaufen';
  if (s < 90) return `noch ${Math.max(1, Math.round(s))} s`;
  if (s < 5400) return `noch ${Math.round(s / 60)} min`;
  if (s < 172800) return `noch ${Math.round(s / 3600)} h`;
  return `noch ${Math.round(s / 86400)} Tage`;
}

export function describeAnswer(a) {
  if (!a) return '';
  const parts = [];
  if (a.action) parts.push(a.action);
  if (a.selected && a.selected.length) parts.push(a.selected.join(', '));
  if (a.text) parts.push(`„${a.text}“`);
  return parts.join(' · ');
}
