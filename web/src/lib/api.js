import { t } from './i18n.svelte.js';

/** The server could not be reached: no network, no VPN, or the proxy in front reports it as gone. */
export class Offline extends Error {}

export async function api(path, { method = 'GET', body } = {}) {
  const headers = {};
  if (method !== 'GET') headers['x-jo'] = '1';
  if (body !== undefined) headers['content-type'] = 'application/json';
  let res;
  try {
    res = await fetch(path, { method, headers, body: body === undefined ? undefined : JSON.stringify(body), credentials: 'same-origin' });
  } catch {
    throw new Offline();
  }
  if ([502, 503, 504].includes(res.status)) throw new Offline();
  const data = res.status === 204 ? null : await res.json().catch(() => null);
  if (!res.ok) {
    const err = new Error((data && data.error) || t('errorStatus', { status: res.status }));
    err.status = res.status;
    err.data = data;
    throw err;
  }
  return data;
}
