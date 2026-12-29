// Every locale must have exactly the keys, plural forms and placeholders of en.js.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import de from './de.js';
import en from './en.js';

const placeholders = (msg) => [...new Set(Object.values(typeof msg === 'object' ? msg : { other: msg }).flatMap((s) => s.match(/\{\w+\}/g) || []))].sort();

for (const [name, locale] of Object.entries({ de })) {
  test(`${name} has the same keys as en`, () => {
    assert.deepEqual(Object.keys(locale).sort(), Object.keys(en).sort());
  });
  test(`${name} uses the same placeholders as en`, () => {
    for (const key of Object.keys(en)) {
      assert.equal(typeof locale[key], typeof en[key], key);
      assert.deepEqual(placeholders(locale[key]), placeholders(en[key]), key);
      if (typeof en[key] === 'object') assert.ok(locale[key].other, `${key} needs the plural form "other"`);
    }
  });
}
