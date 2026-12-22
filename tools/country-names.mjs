#!/usr/bin/env node
/*
Writes the Radio plugin's names of countries: a code on each line, then what the country is called
at home, in English and in every language the plugin is translated into, in lower case and with
and without accents.

    node tools/country-names.mjs

Writes plugins/radio/src/countries.txt from the Unicode CLDR names Node carries. Run it again
after adding a language.
*/
import fs from 'node:fs';

const RADIO = new URL('../plugins/radio/', import.meta.url);
const LANGUAGES = fs.readdirSync(new URL('locales/', RADIO)).filter((file) => file.endsWith('.po')).map((file) => file.slice(0, -3)).sort();
/** Languages spoken in a country besides its most common one, where Lounge does not have them. */
const ALSO = { FI: ['sv'], IE: ['ga'], IL: ['ar'], LU: ['lb'], NZ: ['mi'] };
/** Codes that stand for no country. */
const NONE = ['AC', 'CP', 'CQ', 'DG', 'EA', 'EU', 'EZ', 'IC', 'QO', 'TA', 'UN', 'XA', 'XB', 'ZZ'];
const LETTERS = { ł: 'l', đ: 'd', ð: 'd', ø: 'o', ı: 'i', ß: 'ss', æ: 'ae', ə: 'e' };

function bare(name) {
  const plain = name.normalize('NFD').replace(/[\u0300-\u036f]/g, '').normalize('NFC');
  return plain.replace(/[łđðøıßæə]/g, (letter) => LETTERS[letter]);
}

function called(code, language, style) {
  const names = new Intl.DisplayNames(language, { type: 'region', fallback: 'none', style });
  // A language Node has no names in answers in another one.
  if (names.resolvedOptions().locale.split('-')[0] !== language.split('-')[0]) return [];
  const name = names.of(code)?.toLocaleLowerCase(language).replace(/[’ʻ]/g, "'").normalize('NFC');
  if (!name) return [];
  const written = [name, bare(name)];
  if (name.includes('.')) written.push(bare(name).replace(/\./g, ''), bare(name).replace(/[. ]/g, ''));
  // Two plain letters are read as a country's code.
  return written.filter((text) => !/^[a-z]{1,2}$/.test(text));
}

const letters = [...'ABCDEFGHIJKLMNOPQRSTUVWXYZ'];
const lines = [];
const owner = new Map();
for (const code of letters.flatMap((a) => letters.map((b) => a + b))) {
  const region = new Intl.Locale(`und-${code}`);
  if (NONE.includes(code) || region.region !== code || !called(code, 'en', 'long').length) continue;
  const languages = [region.maximize().language, ...(ALSO[code] ?? []), 'en', ...LANGUAGES];
  const names = new Set(languages.flatMap((language) => [...called(code, language, 'long'), ...called(code, language, 'short')]));
  for (const name of names) {
    if (owner.has(name)) throw new Error(`${name} is both ${owner.get(name)} and ${code}`);
    owner.set(name, code);
  }
  lines.push([code, ...names].join(';'));
}
const heading = `# Written by tools/country-names.mjs from Unicode CLDR ${process.versions.cldr}, in: ${LANGUAGES.join(' ')}`;
fs.writeFileSync(new URL('src/countries.txt', RADIO), [heading, ...lines, ''].join('\n'));
