# Translating Lounge

Lounge is written in English and translated into Czech, Dutch, Filipino, French, German,
Hungarian, Indonesian, Italian, Polish, Brazilian Portuguese, European Portuguese, Romanian,
Russian, Simplified and Traditional Chinese, Spanish and Turkish. It follows the TV's language, and
Settings has a Language choice for a TV set to something else. The phone app follows the TV.

This page says where the text lives, how to write text so it can be translated, how each
language should sound, and how to add a language.

## Where the text lives

| What | Text is written in | Translations |
|---|---|---|
| The TV app (`android/`) | `res/values/*.xml` in each module | `res/values-<tag>/` beside it, such as `values-de/` and `values-ru/`; `values-pt/` is Brazil's, `values-pt-rPT/` Portugal's, `values-in/` Indonesian, `values-zh-rCN/` Simplified Chinese and `values-zh-rTW/` Traditional |
| The core (`core/`) | the Rust source, inside `t!` | `core/locales/<tag>.po` |
| The plugin SDK (`plugins/sdk/`) | the Rust source, inside `t!` | `plugins/sdk/locales/<tag>.po` |
| Each plugin (`plugins/<name>/`) | the Rust source, inside `t!` | `plugins/<name>/locales/<tag>.po` |
| The phone app (`companion/`) | the TypeScript and Svelte source, inside `t(...)` | `companion/locales/<tag>.po` |

The tags are `cs`, `de`, `es`, `fil`, `fr`, `hu`, `id`, `it`, `nl`, `pl`, `pt-BR`, `pt-PT`,
`ro`, `ru`, `tr`, `zh-CN` and `zh-TW`. Text with no translation is shown in English, so a
half-finished language never shows a blank.

The TV decides the language. Its resources carry a `language_tag` string, the home screen hands
that tag to the core with `set_locale`, the core writes everything it says in that language and
gives the tag to each plugin (`setting("$locale")`) and to the phone (`device.lang`).

`tools/words.py check` finds text that is missing, left over, untranslated, or that fills
different places than its English. CI runs it. `tools/words.py sync` rewrites the `.po`
catalogs from the source: new text is added empty, text that is gone is dropped, and
translations are kept. `lgp-tool words sync` does the same for one plugin and keeps the
translation of text that is gone as an obsolete entry, which this script drops.

## Writing text that can be translated

These hold everywhere: Kotlin, Rust, the phone app and plugins.

- **Whole sentences.** Never build a sentence from pieces. Word order, gender and case differ
  between languages, so `"Added to " + name + " today"` cannot be translated; a sentence with a
  place for the name can.
- **Named places.** A value goes in a named place, `{source}` in a catalog and `%1$s` in
  Android resources, so a translation can move it.
- **No grammar in code.** No `a`/`an` choice, no adding `s`, no lowercasing a word to fit it
  inside a sentence, no `to_uppercase` on the first letter. Write each wording out in full.
- **Counts go through the plural forms.** `tn!(n, "{n} app", "{n} apps")`, a `<plurals>`
  resource, or `tn(n, ...)` on the phone. Never `if n == 1`.
- **A word that fills a place must stand alone.** "Add the {label} in the plugin's settings"
  only works in English; other languages need the label's gender and case. Prefer a sentence
  where the name sits after a colon or in quotes, or pass a whole translated phrase.
- **One meaning per text.** When the same English words mean two things ("Play" a game, "Play"
  a film), give them a context: `tc!("games", "Play")` or two resource names.
- **Names stay as they are.** Lounge, Jellyfin, Plex, HDMI, Shizuku and other product names are
  not translated, and neither is anything a server or an app sent (titles, channel names).
- **Leave out what people never read.** Log lines, developer errors, test strings and
  identifiers stay plain English literals.
- **No space at either end** of a text; put spacing in the code or the layout.
- **Lists and numbers.** `words::list(&names)` writes "A, B and C" as the language does, and
  `words::decimal(7.5, 1)` uses its decimal mark. Clock times follow the TV's 24-hour setting.

### In Rust: the core, the SDK and plugins

```rust
use lounge_words::{t, tc, tn};          // in a plugin: use lounge_plugin_sdk::{t, tc, tn};

t!("Continue watching")                                  // a String
t!("Added to {source} today", source = name)             // values fill named places
tc!("games", "Play")                                     // a context first
tn!(count, "{n} channel", "{n} channels")                // {n} is the count
tn!(left, "{n} minute left of {title}", "{n} minutes left of {title}", title = title)
```

The first text must be a literal: the tools read it from the source. Text kept in a constant
or a table is named with `mark!("Sunny")`, which leaves it as written, and said with
`words::tr(text)` where it is shown. A `const` that held a sentence becomes a function that
returns `t!(...)`.

A line that starts `// Translators:` directly above a call is copied into the catalogs as a
note for translators. Use it when the text alone does not say where it appears or what a place
holds.

Tests run in English, so their expected strings stay as they are.

A plugin ships its catalogs by adding `sdk::locales!();` inside its `impl Plugin`, which reads
`locales/<tag>.po` beside its `Cargo.toml` for the languages Lounge ships; name the tags
(`sdk::locales!("de", "sv")`) to ship others. Its manifest is written with `t!` like the rest,
and the SDK records what each language says for the name, description, row titles, labels and
help. PLUGINS.md has the details.

### On the phone

```ts
import { t, tc, tn } from './lang.svelte';

t('Hide')
t('Opened {when}', { when })
tn(count, '{n} app', '{n} apps')
```

Call these where the text is drawn, in the markup or in a function, never at the top of a
module: text read once at load would stay in the language the page started in. A table of
labels holds `mark('...')` text and goes through `tr(...)` when shown, or becomes a function.
No template strings with `${}` inside `t`.

### In the TV app

Text lives in string resources, in the module that shows it. Each part of the app has its own
resource file, named after the source file it began in (`Kids.kt` → `res/values/strings_kids.xml`),
and its names start with the same word (`kids_title`). Settings and the sheets keep theirs in
`strings_sheets.xml`. Words many screens share, such as Cancel, live
in `core/design` (`tv.lounge.design.R.string.common_cancel`).

```kotlin
stringResource(R.string.kids_title)
stringResource(R.string.plugins_set_up, plugin.name)             // %1$s
pluralStringResource(R.plurals.apps_count, count, count)          // %1$d
context.getString(R.string.update_failed)                          // outside a composable
```

- In a composable always use `stringResource` and `pluralStringResource`, so text changes at
  once when the language does. Do not keep text in `remember`.
- Code with no composable and no `Context` at hand returns a resource id (`@StringRes`), or a
  small value that the screen turns into text, or takes `Resources` as a parameter.
- Places are numbered: `%1$s`, `%2$d`. A literal percent sign is `%%`.
- Apostrophes and quotes are escaped: `Don\'t`, `\"`. An `@` or `?` at the start is `\@`, `\?`.
- A resource that is not text for people (`translatable="false"`) stays in `values/` only.
- A `<plurals>` carries the quantities Android asks of the language: `one` and `other` in
  English, German, Dutch, Hungarian, Turkish and Filipino; also `many`, which reads the same as
  `other`, in Spanish, French, Italian and Portuguese; `one`, `few`, `many` and `other` in
  Polish, Czech and Russian; `one`, `few` and `other` in Romanian; `other` alone in Indonesian and Chinese. In
  Filipino Android's `one` covers most whole numbers, so both forms must read right with any.

## How each language sounds

DESIGN.md §10 is the voice: sentence case, plain verbs, present tense, buttons that say what
will happen, errors that state the cause and the fix, no exclamation marks, no emoji. A
translation keeps that voice in its own idiom. It is written as a native speaker would write
it for a TV in their living room, never word for word.

| | Addressing the person | Notes |
|---|---|---|
| German | `du`, lowercase | Buttons are infinitives ("Öffnen", "Ausblenden"). Compound nouns over genitive chains. „Quotes“ like this. |
| Spanish | `tú` | Neutral Spanish that reads well in Spain and the Americas; avoid "vosotros" and regional words. Buttons are infinitives ("Abrir"). Opening ¿ and ¡ where the sentence needs them. «Quotes» or "quotes" as the English has them. |
| French | `vous` | Buttons are infinitives ("Ouvrir", "Masquer"). A no-break space (U+00A0) before `:` `;` `?` `!` and inside « quotes ». Apostrophes are typographic (’). |
| Italian | `tu` | Buttons are imperatives, as Italian TVs and phones write them ("Apri", "Nascondi", "Annulla"). "Quotes" like the English. |
| Dutch | `je` | Buttons are infinitives ("Openen", "Verbergen"). English loanwords where Dutch TVs use them ("app", "streamen"). |
| Portuguese (Brazil) | `você` | Buttons are infinitives ("Abrir", "Ocultar"). "Tela", "aplicativo" or "app", "arquivo". |
| Portuguese (Portugal) | impersonal or formal third person, no `tu` | Buttons are infinitives ("Abrir", "Ocultar"). "Ecrã", "aplicação", "ficheiro", "definições". |
| Czech | `vy`, lowercase "vy", "vaše" | Buttons are infinitives ("Otevřít", "Skrýt", "Zrušit"); instructions use the vy imperative ("Podržte OK"). „Quotes“ like this. "Lounge" is masculine ("Lounge se nemohl…"); a dropped-in name stays in the nominative behind a noun that takes the case ("aplikace Lounge", "ve službě {service}", "{row} – {plugin}"). Three plural forms: 1, 2 to 4, 0 and 5 or more. A space before % and units (20 %, 5 GB). |
| Filipino | `ikaw` / `mo`, informal, no `po` | Buttons are plain imperatives ("Buksan", "Itago", "I-on"). “Quotes” like the English. Common technology words stay English (app, TV, Wi-Fi, server, setting, update); English verbs take a hyphenated affix ("i-restart", "mag-sign in", "naka-pin"). No "mga" after a number ("5 app"). |
| Hungarian | `te` (tegezés), never mixed with magázás | Buttons are verbal nouns in -ás/-és ("Megnyitás", "Elrejtés", "Mégse"). „Quotes” like this, »inner« ones. The noun stays singular after a number ("3 alkalmazás"). Never "a(z)" and never a suffix on a placeholder: put the name first ("{name} beállítása") or after a colon. The Phone companion's name goes in quotes inside a sentence („a „Lounge a telefonon” oldalon”). |
| Indonesian | `Anda`, capitalised, left out where the sentence reads without it | Buttons are the plain verb as Android writes them ("Buka", "Sembunyikan", "Batal"), never "Silakan" or a "-lah" ending. “Quotes” like this. Keep "plugin", "server", "remote", "screensaver", "login", "update", "Wi-Fi" as loanwords; "aplikasi", not "app". No plural after a number or quantity word ("3 aplikasi") and no reduplication. Inside a sentence the Phone companion's name goes in quotes: buka “Lounge di ponsel” di Setelan. |
| Polish | `ty`, lowercase; prefer no pronoun | Buttons are imperatives ("Otwórz", "Ukryj", "Anuluj"). Finished events take the impersonal past so no gender shows ("Wysłano", "Przypięto do Sceny"). A dropped-in name stays in the nominative behind a colon ("Ukryto: {name}") or after a lead-in noun or in quotes ("wtyczka {plugin}", "rzędu „Kontynuuj oglądanie”"). Three plural forms: 1, 2–4 (not 12–14), the rest. „Quotes” like this. |
| Romanian | `dumneavoastră`, through the verb only; "dvs." as the possessive | Buttons are plural imperatives ("Deschideți", "Ascundeți", "Anulați"). „Quotes” like this. Always ș ț with a comma below, never a cedilla. Counts from 20 take "de" ("20 de aplicații"). A feature's name is bare as a title ("Configurare avansată") and articled or quoted inside a sentence ("Conectați Configurarea avansată", „Întrebați AI-ul” este dezactivat). |
| Russian | `вы`, lowercase ("вы", "ваш"); prefer no pronoun | Buttons are perfective infinitives ("Открыть", "Скрыть", "Закрепить") or the usual nouns ("Отмена", "Готово"); instructions use the вы imperative ("Удерживайте OK"), never with "пожалуйста". Finished events take the neuter short form so no gender shows ("Отправлено", "Закреплено на Сцене"). «Quotes» like this, „inner“ ones. The letter ё is always written ("ещё", "подключён"). "Lounge" is masculine and never declined ("Lounge готов", "в Lounge"). A dropped-in name stays in the nominative, behind a colon ("Скрыто: {name}") or in quotes after a noun that takes the case ("приложение «{app}»", "в ряду «{row}»"). Three plural forms: 1, 21, 31; 2–4, 22–24; the rest. A no-break space before % and units and between a number and its noun (45 %, 5 ГБ, 3 фильма). The rest is in [Russian in detail](#russian-in-detail). |
| Turkish | `siz`, never `sen` | Buttons are the bare verb stem ("Aç", "Gizle", "İptal"); instructions use the polite `-In` form ("Tekrar deneyin"). “Quotes” like this. Never a suffix on a placeholder: add a noun that takes it ("{name} uygulamasını aç") or use a colon. An apostrophe before a suffix on a name ("Plex'e", "TV'de"). İ/i and I/ı are different letters. The percent sign goes before the number ("%40"). |
| Chinese (simplified, mainland China) | `你`, never `您`; prefer no pronoun | Buttons are a bare verb or a verb and its object ("打开", "隐藏", "固定到舞台"), never with "请". Finished events take 已 ("已发送"). Full-width marks, and “quotes” like this. One space between Chinese and Latin letters or digits ("打开 Lounge", "3 个应用"), none beside a full-width mark. A dropped-in name goes in quotes ("没能打开“{title}”。"). One plural form, with a measure word ("{n} 个应用"). Mainland words only: 视频, 软件, 设置, 网络, 屏幕, 默认. The rest is in [Chinese in detail](#chinese-in-detail). |
| Chinese (traditional, written for Taiwan) | `你`, never `您`; prefer no pronoun | Buttons are a bare verb or a verb and its object ("開啟", "隱藏", "釘選到舞台"), never with "請", which may open the fix in an error. Finished events take 已 ("已傳送"). Full-width marks and 「quotes」 like this, 『inner』 ones. One space between Chinese and Latin letters or digits ("{n} 個 App"). Taiwan's words: 影片, 軟體, 設定, 網路, 螢幕, 預設. Also shown in Hong Kong and Macau. The rest is in [Traditional Chinese in detail](#traditional-chinese-in-detail). |

Every language keeps:

- **Sentence case**, as far as the language has it. German nouns keep their capitals; nothing
  is set in capitals for emphasis.
- **The length.** A TV screen has little room. A button label stays within a few words; if the
  natural translation is much longer than the English, find a shorter one.
- **The same name for the same thing**, everywhere: on the TV, on the phone and in every
  plugin. The glossary below is the list.
- **The places.** Every `{name}` or `%1$s` in the English appears in the translation, spelled
  the same. A form for exactly one thing may spell the number out ("Ein Kanal").
- **Typography of the language**: its quotation marks, its decimal comma, its spacing before
  units. The ellipsis is one character (…), and a minus is U+2212 as in the English.
- **Words that stand alone need no agreement.** "On", "Off", "Hidden" and other one-word states
  are shown beside many different things, so they take a form that fits any gender and number,
  as in the glossary.
- **Names from Android's own screens** (Developer options, USB debugging, "Always allow") are
  written as the TV itself shows them in that language.
- **Names of themes, scenes and rows** are translated as names: short, evocative, capitalised
  as the language capitalises titles.
- **Some titles have a fixed width.** A note on the text says so, in pixels of Figtree
  SemiBold at 28 px: about 265 for a notice tile's title, which is roughly what "Turn on TV
  listings" takes in English, and about 140 for a small tile beside an icon. A longer title
  breaks at a word and ends in an ellipsis.
- **A plugin's row titles end the way the core expects.** The core has three patterns,
  "{row} on {plugin}", "{row} from {plugin}" and "{row} in {plugin}", and leaves that ending
  out where the plugin is already named. A row title such as "Recently added on Jellyfin" ends
  with one of them as the language's core catalog translates it.
- **Another product's words stay that product's.** A device that Home Assistant reports as on
  says so as Home Assistant's own interface does in that language, and its menus are named as
  it names them. The glossary's On and Off are for Lounge's own settings. Rows that an Android
  app publishes are that app's "channels" as Android TV calls them, which is not always the
  word for a TV channel.

### Glossary

The words Lounge uses for its own things. A translation uses the same word wherever the English
does.

| English | What it is | de | es | fr | it | nl | pt-BR | pt-PT |
|---|---|---|---|---|---|---|---|---|
| Lounge | the product; never translated | Lounge | Lounge | Lounge | Lounge | Lounge | Lounge | Lounge |
| Stage | the large area at the top of the home screen with one featured thing; "the Stage", "Pin to the Stage" | Bühne | Escenario | Scène | Palco | Podium | Palco | Palco |
| row | a line of tiles on the home screen | Reihe | fila | rangée | riga | rij | fileira | linha |
| tile | one item in a row | Kachel | tarjeta | vignette | riquadro | tegel | cartão | cartão |
| app |  | App | app | appli | app | app | app (o) | app (a) |
| Continue watching | the row of things to resume | Weiterschauen | Seguir viendo | Reprendre la lecture | Continua a guardare | Verder kijken | Continuar assistindo | Continuar a ver |
| Your apps | the row of pinned and recent apps | Deine Apps | Tus apps | Vos applis | Le tue app | Je apps | Seus apps | As suas apps |
| All apps | the screen listing every app | Alle Apps | Todas las apps | Toutes les applis | Tutte le app | Alle apps | Todos os apps | Todas as apps |
| group | a row of apps the person put together and named; "App groups", "Add to a group" | Gruppe | grupo | groupe | gruppo | groep | grupo | grupo |
| Games | row | Spiele | Juegos | Jeux | Giochi | Games | Jogos | Jogos |
| Live now | the row of channels on air | Jetzt live | En directo ahora | En direct | In diretta | Nu live | Ao vivo agora | Em direto agora |
| Inputs | the TV's HDMI and other inputs | Eingänge | Entradas | Entrées | Ingressi | Ingangen | Entradas | Entradas |
| TV controls | the sheet with the TV's power and inputs | TV-Steuerung | Controles de la TV | Commandes TV | Controlli TV | Tv-bediening | Controles da TV | Controlos da TV |
| the TV | in sentences | der Fernseher | la TV | la TV | la TV | de tv | a TV | a TV |
| the phone | in sentences | das Handy | el teléfono | le téléphone | il telefono | de telefoon | o celular | o telemóvel |
| Up next | the next episode of something being watched | Als Nächstes | A continuación | À suivre | A seguire | Hierna | A seguir | A seguir |
| Pictures | artwork shown as wallpaper and by the screensaver | Bilder | Imágenes | Images | Immagini | Afbeeldingen | Imagens | Imagens |
| plugin | an add-on that brings rows, channels and guide data | Plugin (das, die Plugins) | plugin (el, los plugins) | plugin (le, les plugins) | plugin (il, i plugin) | plug-in (de, de plug-ins) | plugin (o, os plugins) | plugin (o, os plugins) |
| Phone companion | Lounge's page on a phone, and its row in Settings; used as a name | Lounge fürs Handy | Lounge en el teléfono | Lounge sur téléphone | Lounge sul telefono | Lounge op je telefoon | Lounge no celular | Lounge no telemóvel |
| Power Setup | the feature that uses the TV's USB debugging to do what an app cannot; used as a name | Erweiterte Einrichtung | Configuración avanzada | Configuration avancée | Configurazione avanzata | Geavanceerde configuratie | Configuração avançada | Configuração avançada |
| Settings | Lounge's settings | Einstellungen | Ajustes | Paramètres | Impostazioni | Instellingen | Configurações | Definições |
| Ask AI | questions in one's own words, answered by an AI model; used as a name | KI fragen | Preguntar a la IA | Demander à l’IA | Chiedi all'IA | AI vragen | Perguntar à IA | Perguntar à IA |
| AI model | the model that answers Ask AI, and the plugin that reaches it | KI-Modell | modelo de IA | modèle d’IA | modello di IA | AI-model | modelo de IA | modelo de IA |
| Speak | the button that listens for something to search for | Sprechen | Hablar | Parler | Parla | Spreken | Falar | Falar |
| Search | the button and the screen | Suche | Buscar | Rechercher | Cerca | Zoeken | Pesquisar | Pesquisar |
| TV guide / the guide | channels and their programmes | TV-Programm | Guía de TV | Guide TV | Guida TV | Tv-gids | Guia de TV | Guia de TV |
| programme | one broadcast in the guide | Sendung | programa | programme | programma | programma | programa | programa |
| channel |  | Sender | canal | chaîne | canale | zender | canal | canal |
| Notifications |  | Benachrichtigungen | Notificaciones | Notifications | Notifiche | Meldingen | Notificações | Notificações |
| Now playing | what an app is playing | Läuft gerade | En reproducción | Lecture en cours | In riproduzione | Speelt nu | Reproduzindo agora | A reproduzir |
| Theme | the colours of the whole interface | Design | Tema | Thème | Tema | Thema | Tema | Tema |
| Background | what is behind the home screen | Hintergrund | Fondo | Arrière-plan | Sfondo | Achtergrond | Plano de fundo | Fundo |
| scene | a slow moving picture drawn as a background or screensaver | Szene | escena | décor | scena | scène | cena | cena |
| Screensaver |  | Bildschirmschoner | Salvapantallas | Économiseur d’écran | Salvaschermo | Screensaver | Protetor de tela | Proteção de ecrã |
| Lite mode | fewer effects, for a slow TV | Leichter Modus | Modo ligero | Mode léger | Modalità leggera | Lichte modus | Modo leve | Modo leve |
| Reduce motion |  | Bewegung reduzieren | Reducir movimiento | Réduire les animations | Riduci movimento | Beweging verminderen | Reduzir movimento | Reduzir movimento |
| Sounds |  | Töne | Sonidos | Sons | Suoni | Geluiden | Sons | Sons |
| home screen | what the Home button opens | Startbildschirm | pantalla de inicio | écran d’accueil | schermata Home | startscherm | tela inicial | ecrã principal |
| Hide / Show / Hidden | taking something off the home screen and bringing it back | Ausblenden / Einblenden / Ausgeblendet | Ocultar / Mostrar / Oculto | Masquer / Afficher / Masqué | Nascondi / Mostra / Nascosto | Verbergen / Tonen / Verborgen | Ocultar / Mostrar / Oculto | Ocultar / Mostrar / Oculto |
| Pin / Unpin / pinned | keeping something in place | Anheften / Loslösen / angeheftet | Fijar / Desfijar / fijado | Épingler / Désépingler / épinglé | Fissa / Stacca / fissato | Vastmaken / Losmaken / vastgemaakt | Fixar / Desafixar / fixado | Fixar / Desafixar / fixado |
| On / Off | a setting's state, standing alone | An / Aus | Sí / No | Oui / Non | Sì / No | Aan / Uit | Sim / Não | Sim / Não |
| Refresh / Refresh now | a plugin fetching its data again | Aktualisieren / Jetzt aktualisieren | Actualizar / Actualizar ahora | Actualiser / Actualiser maintenant | Aggiorna / Aggiorna ora | Vernieuwen / Nu vernieuwen | Atualizar / Atualizar agora | Atualizar / Atualizar agora |
| Set up | a plugin, or Lounge itself | Einrichten | Configurar | Configurer | Configura | Instellen | Configurar | Configurar |
| Pair / pairing code | joining a phone to the TV | Koppeln / Kopplungscode | Vincular / código de vinculación | Associer / code d’association | Abbina / codice di abbinamento | Koppelen / koppelcode | Parear / código de pareamento | Emparelhar / código de emparelhamento |
| Remote | the phone's remote control | Fernbedienung | Control remoto | Télécommande | Telecomando | Afstandsbediening | Controle remoto | Comando |
| Layout | the phone's tab for arranging the home screen | Anordnung | Organización | Disposition | Disposizione | Indeling | Layout | Disposição |
| TV listings | Android's access to channels and programmes | TV-Programmdaten | programación de TV | programmes TV | programmi TV | tv-programmagegevens | programação de TV | programação de TV |
| Notification access | Android's name for it | Benachrichtigungszugriff | Acceso a notificaciones | Accès aux notifications | Accesso alle notifiche | Toegang tot meldingen | Acesso a notificações | Acesso a notificações |
| Usage access | Android's name for it | Zugriff auf Nutzungsdaten | Acceso a datos de uso | Accès aux données d’utilisation | Accesso ai dati di utilizzo | Gebruikstoegang | Acesso ao uso | Acesso de utilização |
| USB debugging | Android's name for it | USB-Debugging | Depuración por USB | Débogage USB | Debug USB | USB-foutopsporing | Depuração USB | Depuração USB |
| Developer options | Android's name for it | Entwickleroptionen | Opciones para desarrolladores | Options pour les développeurs | Opzioni sviluppatore | Ontwikkelaarsopties | Opções do desenvolvedor | Opções de programador |
| Updates | new versions of Lounge | Updates | Actualizaciones | Mises à jour | Aggiornamenti | Updates | Atualizações | Atualizações |
| About Lounge |  | Über Lounge | Acerca de Lounge | À propos de Lounge | Informazioni su Lounge | Over Lounge | Sobre o Lounge | Acerca do Lounge |
| Support Lounge | the page for giving | Lounge unterstützen | Apoyar a Lounge | Soutenir Lounge | Sostieni Lounge | Lounge steunen | Apoiar o Lounge | Apoiar o Lounge |
| Options | a tile's menu | Optionen | Opciones | Options | Opzioni | Opties | Opções | Opções |
| source | the app, server or service a title comes from | Quelle | fuente | source | sorgente | bron | fonte | fonte |
| Open / Watch / Continue | buttons | Öffnen / Ansehen / Fortsetzen | Abrir / Ver / Continuar | Ouvrir / Regarder / Reprendre | Apri / Guarda / Continua | Openen / Kijken / Verder kijken | Abrir / Assistir / Continuar | Abrir / Ver / Continuar |
| Play | a game / something to watch or hear | Spielen / Abspielen | Jugar / Reproducir | Jouer / Lire | Gioca / Riproduci | Spelen / Afspelen | Jogar / Reproduzir | Jogar / Reproduzir |
| OK, Back, Home | keys on the remote | OK, Zurück, Home | OK, Atrás, Inicio | OK, Retour, Accueil | OK, Indietro, Home | OK, Terug, Home | OK, Voltar, Início | OK, Voltar, Início |
| Hold OK | how a tile's menu is opened | OK gedrückt halten | Mantén pulsado OK | Maintenez OK | Tieni premuto OK | Houd OK ingedrukt | Mantenha OK pressionado | Mantenha OK premido |
| Season 2, Episode 4 / S2 E4 |  | Staffel 2, Folge 4 / S2 F4 | Temporada 2, episodio 4 / T2 E4 | Saison 2, épisode 4 / S2 É4 | Stagione 2, episodio 4 / S2 E4 | Seizoen 2, aflevering 4 / S2 A4 | Temporada 2, episódio 4 / T2 E4 | Temporada 2, episódio 4 / T2 E4 |
| film / series / episode |  | Film / Serie / Folge | película / serie / episodio | film / série / épisode | film / serie / episodio | film / serie / aflevering | filme / série / episódio | filme / série / episódio |
| server address | a plugin's setting | Serveradresse | dirección del servidor | adresse du serveur | indirizzo del server | serveradres | endereço do servidor | endereço do servidor |
| sign in |  | anmelden | iniciar sesión | se connecter | accedere | inloggen | entrar | iniciar sessão |

The same words in the other languages:

| English | cs | fil | hu | id | pl | ro | ru | tr | zh-CN | zh-TW |
|---|---|---|---|---|---|---|---|---|---|---|
| Lounge | Lounge (m.; "aplikace Lounge" where a case is needed) | Lounge | Lounge (a Lounge, a Lounge-ot) | Lounge | Lounge (not declined; "aplikacja Lounge" where a case is needed) | Lounge | Lounge (m., not declined; "приложение Lounge" where a case is needed) | Lounge | Lounge | Lounge |
| Stage | Pódium | Entablado | Színpad | Sorotan | Scena (capitalised: "na Scenie", "Przypnij do Sceny") | Vitrină (Vitrina; "Fixați în Vitrină") | Сцена (capitalised and declined: "на Сцене", "Закрепить на Сцене") | Vitrin | 舞台 ("固定到舞台") | 舞台 ("釘選到舞台") |
| row | řada | hilera | sor | baris | rząd | rând (rânduri) | ряд (ряды; "в ряду", "во всех рядах") | sıra | 栏目 (个; "“{row}”栏目") | 區塊 (個; "「{row}」區塊") |
| tile | dlaždice | tile | kártya | kartu | kafelek | card (carduri) | плитка | kutucuk | 卡片 (张) | 卡片 (張) |
| app | aplikace | app (mga app) | alkalmazás | aplikasi | aplikacja | aplicație (aplicații) | приложение | uygulama | 应用 (个) | App (個; 應用程式 only in Android's own names) |
| Continue watching | Pokračovat ve sledování | Ituloy ang panonood | Nézd tovább | Lanjutkan menonton | Kontynuuj oglądanie (in a sentence: rząd „Kontynuuj oglądanie”) | Continuați vizionarea | Продолжить просмотр (in a sentence: ряд «Продолжить просмотр») | İzlemeye devam et | 继续观看 (in a sentence: “继续观看”栏目) | 繼續觀看 (in a sentence: 「繼續觀看」區塊) |
| Your apps | Vaše aplikace | Iyong mga app | Alkalmazásaid (in sentences: az Alkalmazásaid sor) | Aplikasi Anda | Twoje aplikacje | Aplicațiile dvs. | Ваши приложения (in a sentence: ряд «Ваши приложения») | Uygulamalarınız | 我的应用 (in a sentence: “我的应用”栏目) | 我的 App (in a sentence: 「我的 App」區塊) |
| All apps | Všechny aplikace | Lahat ng app | Összes alkalmazás | Semua aplikasi | Wszystkie aplikacje (small tile: Aplikacje) | Toate aplicațiile | Все приложения (small tile: Все) | Tüm uygulamalar | 全部应用 | 所有 App |
| group | skupina | grupo | csoport | grup | grupa | grup (grupuri) | группа | grup | 分组 (应用分组, 添加到分组) | 群組 (App 群組, 加到群組) |
| Games | Hry | Mga laro | Játékok | Game | Gry | Jocuri | Игры | Oyunlar | 游戏 | 遊戲 |
| Live now | Právě živě | Live ngayon | Most élőben | Sedang tayang | Teraz na żywo | În direct | Сейчас в эфире | Şu an canlı | 正在直播 | 正在直播 |
| Inputs | Vstupy | Mga input | Bemenetek | Input | Wejścia | Intrări | Входы | Girişler | 信号源 | 輸入來源 |
| TV controls | Ovládání TV | Mga kontrol ng TV | TV-vezérlés | Kontrol TV | Sterowanie | Comenzi TV | Управление ТВ (small tile: Телевизор) | TV kontrolleri | 电视控制 | 電視控制 |
| the TV | televize (TV where space is tight) | ang TV | a tévé | TV | telewizor | televizorul | телевизор (ТВ in a title) | TV (TV'yi, TV'de, TV'nizde) | 电视 (这台电视 where it matters which) | 電視 (這台電視 where it matters which) |
| the phone | telefon | ang telepono | a telefon | ponsel | telefon | telefonul | телефон | telefon (telefonunuz) | 手机 | 手機 (支) |
| Up next | Další díl | Susunod | Következik | Berikutnya | Następne | Urmează | На очереди | Sıradaki | 接下来 | 接下來 |
| Pictures | Obrázky | Mga larawan | Képek | Gambar | Obrazy | Imagini | Изображения | Görseller | 图片 | 圖片 |
| plugin | plugin (m., pl. pluginy) | plugin (mga plugin) | bővítmény (a bővítmény, a bővítmények) | plugin | wtyczka | plugin (pluginul, pluginuri) | плагин (m., pl. плагины) | eklenti (eklentiler) | 插件 | 外掛程式 |
| Phone companion | Lounge v telefonu | Lounge sa telepono | Lounge a telefonon | Lounge di ponsel | Lounge na telefonie | Lounge pe telefon | Lounge на телефоне (in a sentence: страница «Lounge на телефоне») | Telefonda Lounge | Lounge 手机端 (in a sentence: “Lounge 手机端”) | Lounge 手機版 (in a sentence: 「Lounge 手機版」) |
| Power Setup | Pokročilé nastavení | Advanced na setup | Haladó beállítás | Penyiapan lanjutan | Konfiguracja zaawansowana | Configurare avansată (in a sentence: Configurarea avansată) | Расширенный доступ (in a sentence: "подключите расширенный доступ") | Gelişmiş kurulum | 高级权限 (in a sentence: 开启高级权限, 需要高级权限) | 進階權限 (in a sentence: 開啟進階權限, 需要進階權限) |
| Settings | Nastavení | Mga Setting | Beállítások | Setelan | Ustawienia | Setări | Настройки | Ayarlar | 设置 | 設定 |
| Ask AI | Zeptat se AI | Magtanong sa AI | Kérdezd az MI-t | Tanya AI | Zapytaj AI | Întrebați AI-ul | Спросить ИИ (in a sentence: функция «Спросить ИИ») | Yapay zekaya sor | 问 AI (in a sentence: “问 AI”) | 問 AI (in a sentence: 「問 AI」) |
| AI model | model AI | AI model | MI-modell | model AI | model AI | model AI | модель ИИ | yapay zeka modeli | AI 模型 | AI 模型 |
| Speak | Mluvit | Magsalita | Beszéd | Bicara | Mów | Vorbiți | Сказать | Konuş | 语音 | 語音 |
| Search | Hledat | Maghanap / Paghahanap | Keresés | Cari | Szukaj (the screen: Wyszukiwanie) | Căutare | Поиск | Ara (button) / Arama (screen) | 搜索 | 搜尋 |
| TV guide / the guide | TV program | Gabay sa TV / ang gabay | Műsorújság / a műsorújság | Panduan TV | Program TV | Ghid TV / ghidul | Телегид / телегид | TV rehberi / rehber | 节目单 | 節目表 |
| programme | pořad | programa | műsor | acara | program | emisiune | передача | program | 节目 | 節目 |
| channel | kanál | channel | csatorna | saluran | kanał | canal | канал | kanal | 频道 | 頻道 |
| Notifications | Oznámení | Mga notification | Értesítések | Notifikasi | Powiadomienia | Notificări | Уведомления | Bildirimler | 通知 | 通知 |
| Now playing | Právě hraje | Nagpe-play ngayon | Épp megy | Sedang diputar | Teraz odtwarzane | Se redă acum | Сейчас играет | Şimdi oynatılıyor | 正在播放 | 正在播放 |
| Theme | Motiv | Tema | Téma | Tema | Motyw | Temă | Тема | Tema | 主题 | 主題 |
| Background | Pozadí | Background | Háttér | Latar belakang | Tło | Fundal | Фон | Arka plan | 背景 | 背景 |
| scene | scéna | eksena | jelenet | suasana | sceneria (never "scena", which is the Stage) | scenă | анимация (never "сцена", which is the Stage) | sahne | 动态画面 (never 场景, which is Home Assistant's) | 動態畫面 (never 場景, which is Home Assistant's) |
| Screensaver | Spořič obrazovky | Screensaver | Képernyővédő | Screensaver | Wygaszacz ekranu | Economizor de ecran | Заставка | Ekran koruyucu | 屏保 | 螢幕保護程式 |
| Lite mode | Odlehčený režim | Lite mode | Könnyített mód | Mode ringan | Tryb lekki | Mod ușor | Лёгкий режим | Hafif mod | 精简模式 | 精簡模式 |
| Reduce motion | Omezit pohyb | Bawasan ang galaw | Kevesebb mozgás | Kurangi gerakan | Ogranicz animacje | Reducere mișcare | Меньше движения | Hareketi azalt | 减少动画 | 減少動畫 |
| Sounds | Zvuky | Mga tunog | Hangok | Suara | Dźwięki | Sunete | Звуки | Sesler | 按键音 | 按鍵音 |
| home screen | domovská obrazovka | home screen | kezdőképernyő | layar utama | ekran główny | ecran de pornire | главный экран | ana ekran | 主屏幕 | 主畫面 |
| Hide / Show / Hidden | Skrýt / Zobrazit / Skryto | Itago / Ipakita / Nakatago | Elrejtés / Megjelenítés / Rejtett | Sembunyikan / Tampilkan / Disembunyikan | Ukryj / Pokaż / Ukryte | Ascundeți / Afișați / Ascuns | Скрыть / Показать / Скрыто | Gizle / Göster / Gizli | 隐藏 / 显示 / 已隐藏 | 隱藏 / 顯示 / 已隱藏 |
| Pin / Unpin / pinned | Připnout / Odepnout / připnuto | I-pin / I-unpin / naka-pin | Kitűzés / Levétel / kitűzve | Sematkan / Lepas sematan / disematkan | Przypnij / Odepnij / przypięte | Fixați / Anulați fixarea / fixat | Закрепить / Открепить / закреплено | Sabitle / Sabitlemeyi kaldır / sabitlenmiş | 固定 / 取消固定 / 已固定 | 釘選 / 取消釘選 / 已釘選 |
| On / Off | Zapnuto / Vypnuto | Naka-on / Naka-off | Be / Ki | Aktif / Nonaktif | Włączone / Wyłączone | Activat / Dezactivat | Включено / Выключено | Açık / Kapalı | 开 / 关 (in a sentence: 已开启 / 已关闭) | 開 / 關 (in a sentence: 已開啟 / 已關閉) |
| Refresh / Refresh now | Obnovit / Obnovit nyní | I-refresh / I-refresh ngayon | Frissítés / Frissítés most | Muat ulang / Muat ulang sekarang | Odśwież / Odśwież teraz | Actualizați / Actualizați acum | Обновить данные, for both ("обновить плагин" is a new version of it) | Yenile / Şimdi yenile | 刷新 / 立即刷新 | 重新整理 / 立即重新整理 |
| Set up | Nastavit | I-set up | Beállítás | Siapkan | Skonfiguruj | Configurați | Настроить | Kur (button) / kurulum | 设置 (a button alone: 去设置) | 設定 (a button alone: 開始設定) |
| Pair / pairing code | Spárovat / párovací kód | Ipares / code sa pagpapares | Párosítás / párosítókód | Sambungkan / kode penyambungan | Sparuj / kod parowania | Asociați / cod de asociere | Подключить / код подключения | Eşle / eşleme kodu | 配对 / 配对码 | 配對 / 配對碼 |
| Remote | Ovladač | Remote | Távirányító | Remote | Pilot | Telecomandă | Пульт | Kumanda | 遥控器 (the phone's tab: 遥控) | 遙控器 (the phone's tab: 遙控) |
| Layout | Rozvržení | Layout | Elrendezés | Tata letak | Układ | Aranjare | Расположение | Düzen | 布局 | 版面 |
| TV listings | data TV programu | iskedyul ng TV | TV-műsoradatok | jadwal TV | Ramówka | programul TV | Телепрограммы ("доступ к телепрограммам") | TV yayın akışı | 电视节目表 | 電視節目表 |
| Notification access | Přístup k oznámením | Access sa notification | Értesítési hozzáférés | Akses notifikasi | Dostęp do powiadomień | Acces la notificări | Доступ к уведомлениям | Bildirim erişimi | 通知使用权 | 通知存取權 |
| Usage access | Přístup k údajům o využití | Access sa paggamit | Használati hozzáférés | Akses penggunaan | Dostęp do danych o użytkowaniu | Acces la datele de utilizare | Доступ к истории использования | Kullanım erişimi | 使用情况访问权限 | 用量資料存取權 |
| USB debugging | Ladění přes USB | Pag-debug ng USB | USB-hibakeresés | Proses debug USB | Debugowanie USB | Remedierea erorilor prin USB | Отладка по USB | USB hata ayıklama | USB 调试 | USB 偵錯 |
| Developer options | Pro vývojáře | Mga opsyon ng developer | Fejlesztői beállítások | Opsi developer | Opcje programistyczne | Opțiuni pentru dezvoltatori | Для разработчиков (in a sentence: раздел «Для разработчиков») | Geliştirici seçenekleri | 开发者选项 | 開發人員選項 |
| Updates | Aktualizace | Mga update | Frissítések | Update | Aktualizacje | Actualizări | Обновления | Güncellemeler | 更新 | 更新 |
| About Lounge | O aplikaci Lounge | Tungkol sa Lounge | A Lounge névjegye | Tentang Lounge | O aplikacji Lounge | Despre Lounge | О приложении Lounge | Lounge hakkında | 关于 Lounge | 關於 Lounge |
| Support Lounge | Podpořit Lounge | Suportahan ang Lounge | A Lounge támogatása | Dukung Lounge | Wesprzyj Lounge | Sprijiniți Lounge | Поддержать Lounge | Lounge'u destekle | 支持 Lounge | 贊助 Lounge |
| Options | Možnosti | Mga opsyon | Lehetőségek | Opsi | Opcje | Opțiuni | Действия | Seçenekler | 选项 | 選項 |
| source | zdroj | pinagmulan | forrás | sumber | źródło | sursă | источник | kaynak | 来源 | 來源 |
| Open / Watch / Continue | Otevřít / Sledovat / Pokračovat | Buksan / Panoorin / Ituloy | Megnyitás / Megtekintés / Folytatás | Buka / Tonton / Lanjutkan | Otwórz / Oglądaj / Kontynuuj | Deschideți / Vizionați / Continuați | Открыть / Смотреть / Продолжить | Aç / İzle / Devam et | 打开 / 观看 / 继续 | 開啟 / 觀看 / 繼續 |
| Play | Hrát / Přehrát | Laruin / I-play | Indítás / Lejátszás | Main / Putar | Graj / Odtwórz | Jucați / Redați | Играть / Воспроизвести | Oyna / Oynat | 开始游戏 / 播放 | 開始遊戲 / 播放 |
| OK, Back, Home | OK, Zpět, Domů | OK, Bumalik, Home | OK, Vissza, Kezdőlap | OK, Kembali, Home | OK, Wstecz, Home ("przycisk Wstecz", "przycisk Home" in sentences) | OK, Înapoi, Home | OK, Назад, Домой (кнопка «Назад», кнопка «Домой» in sentences) | OK, Geri, Ana ekran | 确定, 返回, 主页 (in a sentence: 确定键, 返回键, 主页键) | OK, 返回, 主畫面 (in a sentence: OK 鍵, 返回鍵, 主畫面鍵) |
| Hold OK | Podržte OK | Pindutin nang matagal ang OK | Tartsd lenyomva az OK gombot (short hint: Tartsd nyomva az OK-t) | Tahan OK | Przytrzymaj OK | Țineți apăsat OK | Удерживайте OK | OK tuşunu basılı tutun | 长按确定键 | 長按 OK 鍵 |
| Season 2, Episode 4 / S2 E4 | Série 2, díl 4 / S2 D4 | Season 2, Episode 4 / S2 E4 | 2. évad, 4. rész / 2. évad 4. rész | Musim 2, Episode 4 / M2 E4 | Sezon 2, odcinek 4 / S2 O4 | Sezonul 2, episodul 4 / S2 E4 | Сезон 2, серия 4 / S2 E4 | Sezon 2, Bölüm 4 / S2 B4 | 第 2 季第 4 集 / S2 E4 | 第 2 季第 4 集 / S2 E4 |
| film / series / episode | film / seriál / díl | pelikula / serye / episode | film / sorozat / rész | film / serial / episode | film / serial / odcinek | film / serial / episod | фильм / сериал / серия (of a podcast: выпуск) | film / dizi / bölüm | 电影 / 剧集 / 集 (standing alone, and of a podcast: 单集) | 電影 / 影集 / 集 (standing alone, and of a podcast: 單集) |
| server address | adresa serveru | address ng server | szervercím | alamat server | adres serwera | adresa serverului | адрес сервера | sunucu adresi | 服务器地址 | 伺服器位址 |
| sign in | přihlásit se | mag-sign in | bejelentkezés (verb: jelentkezz be) | login | zaloguj się (verb: zalogować się; the act: logowanie) | conectați-vă | войти (the act: вход) | oturum aç | 登录 | 登入 |

### Russian in detail

What the tables above leave open, so that every part of Lounge is written in the same Russian.

#### Names dropped into a sentence

A value in a place cannot take a case ending, and nothing says its gender. Write the sentence so
that it needs neither.

- **Behind a noun, in quotes.** The noun takes the case: приложение, плагин, ряд, группа,
  комната, источник. The quotes hold the name together when it is itself Russian («Кинопоиск»).
- **After a verb, in quotes.** A quoted name with no noun stays as it is.
- **After a colon**, in a tile's title and wherever a noun would make the line too long.
- **The present tense for a service**, since "ответил" needs a gender and "не отвечает" does not.
- With вы the past tense is plural and shows no gender: "вы смотрели" is fine.
- A web address or a server's name goes bare after a noun: "по адресу {address}".

| English | Russian |
|---|---|
| Added to {group} | Добавлено в группу «{group}» |
| {row} row hidden | Ряд «{row}» скрыт |
| Hide everything from {source} | Скрыть всё из источника «{source}» |
| Couldn't open {title}. | Не удалось открыть «{title}». |
| {plugin} didn't answer in time. | Плагин «{plugin}» не ответил вовремя. |
| {service} didn't answer at {address}. | {service} не отвечает по адресу {address}. |
| Set up {plugin} | Настроить: {plugin} |
| Add the {label} in the plugin's settings. | Укажите в настройках плагина: {label}. |

The {label} there is lowercase and in the nominative: "адрес сервера", "ключ API".

A name written into the text itself needs no quotes when it is in Latin letters: "приложение
Jellyfin", "в Home Assistant". Latin names are never declined and never take an ending after an
apostrophe or a hyphen.

The core's three row endings are "{row} в {plugin}", "{row} из {plugin}" and "{row} в {plugin}".
A row title is a noun phrase before that ending: "Недавно добавленное в Jellyfin", "Избранное в
Emby", "На очереди в Trakt". A library's name goes after a colon: "Недавно добавленное: {library}
в Jellyfin".

#### Counts

A catalog has three forms, in this order.

```po
msgid "{n} app"
msgid_plural "{n} apps"
msgstr[0] "{n} приложение"
msgstr[1] "{n} приложения"
msgstr[2] "{n} приложений"
```

The first is for 1, 21, 31 and 101, the second for 2 to 4 and 22 to 24, the third for 0, 5 to 20
and 25 to 30. Android has four quantities. `one`, `few` and `many` are the same three. `other` is
for fractions such as 1,5 and takes the noun as `few` does, with any adjective in the genitive
singular too: "1,5 недавнего приложения".

```xml
<plurals name="kids_warn_time">
    <item quantity="one">Осталась %1$d минута</item>
    <item quantity="few">Остались %1$d минуты</item>
    <item quantity="many">Осталось %1$d минут</item>
    <item quantity="other">Осталось %1$d минуты</item>
</plurals>
```

- **The first form must read right with 21.** It always keeps the number: "Осталась {n} попытка",
  never "Осталась одна попытка", even where the English says "One". The check does not catch this.
- **The verb and the adjective agree too**: "{n} недавнее приложение", "{n} недавних приложения",
  "{n} недавних приложений".
- **After a preposition the second and third forms are often the same**: "в {n} комнате", "в
  {n} комнатах", "в {n} комнатах"; "больше {n} года", "больше {n} лет", "больше {n} лет". With
  "назад" and "через" they are three: "{n} минуту назад", "{n} минуты назад", "{n} минут назад".
- **"Every {n} minutes"** is "раз в {n} минуту", "раз в {n} минуты", "раз в {n} минут".
- **A count in the middle of a sentence** moves to the end, after a colon, where the sentence would
  have to bend around it: "Закреплено: {n}", "Найдено: {n} из {total}". All three forms are then
  the same, and all three are still filled in.
- **Two counts in one line** are each written in the nominative and joined after a colon:
  "Осталось: {hours} {minutes}" gives "Осталось: 1 час 20 минут".

#### Typography

- **ё** is written everywhere, not only where a word could be misread. "Все" is "all" and "всё" is
  "everything", and both are on the screen.
- **Capitals**: only the first word of a title, a button or a row's name, and proper names. Names
  of Lounge's features are ordinary words inside a sentence, lowercase and declined: "в детском
  режиме", "нужен расширенный доступ". "Сцена" keeps its capital. «Спросить ИИ» and «Lounge на
  телефоне» cannot be declined, so they stay whole and in quotes.
- **A name on the screen that a sentence points at** is in quotes, spelled as the screen spells it,
  with a noun to take the case: "в разделе «Доступ»", "на вкладке «Ещё»". "Settings, Rows" is
  "Настройки, раздел «Ряды»", or "в настройках, раздел «Ряды»" inside a sentence. "Настройки" on
  its own needs no quotes: "Откройте настройки Lounge", "в настройках телевизора". A sentence that
  is read on the phone says whose settings they are: "в настройках Lounge на телевизоре".
- **The noun before such a name**: whatever a row of Settings opens is a "раздел", and the row
  itself, where its value is meant, is a "пункт": "выберите «Включено» в пункте «Звуки»". «Все
  приложения» is an "экран". On the phone the five tabs are each a "вкладка" and «На экране» and
  «Lounge на телефоне» a "страница".
- **Dash**: "—" with a no-break space before it and a plain space after. A range of numbers or
  times has "–" with no spaces: "19:00–20:30". Where one text joins times or days alike, keep the
  spaces the English has.
- **Hyphen**: QR-код, PIN-код, HDMI-вход, USB-накопитель, ТВ-тюнер, 2D-анимация. Wi-Fi has the
  plain hyphen.
- **The no-break space** is U+00A0, typed as the character itself in a catalog and in an Android
  resource alike. Lounge's text face has neither the thin one (U+202F) nor the no-break hyphen
  (U+2011). It goes between a number and its noun or unit, whichever comes first ("3 фильма",
  "сезон 2", "канал 5"), before %, before "—" and before AM and PM. It is never put just inside
  «…», and short prepositions do not need one.
- **Numbers**: a decimal comma (7,5) and a no-break space between thousands (44 168). A currency's
  sign follows the amount: 44 168 $. Large counts are 2,7 тыс., 3 млн, 1 млрд.
- **Units** have no full stop: ч, мин, с, мс, КБ, МБ, ГБ, км/ч, мм. A temperature is 21°. Units
  that a server sends stay as they came.
- **Dates**: the day, then the month in the genitive, lowercase: "16 ноября". A weekday is
  lowercase inside a line and capital at its start. With the day of the month alone it is "Пятница,
  18-е", so that a time after it reads as one: "Пятница, 18-е, 19:00 – 20:30". Where a weekday
  fills a place inside a sentence it brings its preposition: "в понедельник", "во вторник".
- **Clock times**: "Сегодня, 15:30", "до 16:30", "в 21:00". On a TV set to 12 hours, "3:30 PM" with
  Latin AM and PM, as Android writes them in Russian.
- **Latin letters stay Latin.** OK, the controller's A, B, X and Y, and S2 E4 are typed in Latin
  letters, not in the Cyrillic ones that look the same.

Never translated: Lounge, the names of products, services and people, HDMI, HDMI-CEC, ARC, Wi-Fi,
Bluetooth, USB, VPN, API, M3U, XMLTV, RSS, OLED. Client ID and Client secret stay English, because
the sites that give them out are in English.

#### Why these words

- **Плагин**, not "расширение", which is also a file's ending and a browser's add-on. The media
  servers Lounge works with, Jellyfin among them, say "плагин" too.
- **Плитка**, not "карточка". A card is the small thing that slides in at a corner.
- **Ряд**, not "строка" or "лента". "Строка" is a line of text and "лента" a feed. "Ряд приложений"
  can be read as "a number of apps", so write "ряд с приложениями". A row in Settings is a "пункт".
- **Сцена** for the Stage, as in a theatre. A moving picture behind the home screen is therefore an
  "анимация". Home Assistant's scenes are "сцены", lowercase, as Home Assistant calls them.
- **Расширенный доступ** for Power Setup. "Расширенная настройка" looks like Android's own
  "Расширенные настройки", and it cannot be "connected", which is what the text asks for.
- **Главный экран**, as Android calls it. The key is "Домой", as remotes and people call it; "кнопка
  «Главный экран»" would double the word in half the sentences that need it.
- **Подключить** for pairing, as Android has it, and not "сопряжение". It is also "connect": the
  sentence says what is connected to what.
- **Вход** is one of the TV's inputs and also the act of signing in. Say "HDMI-вход" or "вход
  телевизора" for the first and "вход в аккаунт" for the second where a line could be either.
- **Передача**, not "программа", which is also software. What an app's channel holds may be any
  video, so its count is "{n} видео" in every form.
- **Телегид** for the guide, and not "программа передач". "Телепрограммы" is only Android's TV
  listings, whose permission reads «Чтение списка телепрограмм».
- **Серия**, not "эпизод". The short form stays S2 E4, since "сезон" and "серия" begin with the same
  letter.
- **Фильм или сериал** for a title that can be either, and "видео" where titles are counted.
  "Название" is only the words it is called by.
- **Действия** for a tile's menu. "Параметры" would promise settings.
- **Убрать** for taking something out of a group or out of Favourites, and for dismissing it.
  "Удалить" beside an app reads as uninstalling it, so it is kept for what is really deleted.
- **Настроить** is both "Set up" and the "Adjust" of a tile's menu, as in "настроить яркость". The
  two are never offered side by side, and "отрегулировать" is too long and too technical.
- **Включить** for the screensaver that starts and "выключить" for the one that ends. Making
  Lounge's the TV's screensaver is "выбрать", so the two are not taken for each other.
- **Скачивание** is a download and "загрузка" only the wait while something is read.
- **Изображения** for pictures of any kind, "картины" only for the paintings of the plugin
  «Картинная галерея», and "фото" for Immich.
- **Выключить** is "turn off". "Отключить" is only for breaking a connection.
- **Включено and Выключено** serve for a setting and for a lamp alike, and Home Assistant writes the
  same. They are never "Вкл." and "Выкл.".

#### More names

| English | Russian |
|---|---|
| Kids mode | Детский режим |
| Time each day | Лимит на день |
| Bedtime | Время сна |
| Grown-ups | Родителям (in a sentence: родители; "для взрослых" means adult content) |
| Tell your home | Оповещать умный дом |
| Pop-ups from your home | Сообщения от умного дома |
| pop-up | всплывающее сообщение, then сообщение (never "окно", which at home is a window) |
| Chime | Сигнал |
| a ring at the door | звонок в дверь |
| Remote buttons | Кнопки пульта |
| Button presses | Нажатия кнопок |
| Home opens Lounge | «Домой» открывает Lounge |
| Sleep timer | Таймер сна |
| Everything off | Выключить всё |
| Access | Доступ |
| Look | Внешний вид |
| Remote and sounds | Пульт и звуки |
| This TV | Этот телевизор |
| About and updates | О приложении и обновления |
| Rows | Ряды |
| Layout (the phone's tab) | Расположение; in a sentence about what is saved or loaded, ряды or порядок рядов |
| top bar | верхняя панель ("на верхней панели") |
| Pin to, Unpin from | Закрепить в ряду, на Сцене; Открепить от ряда, от Сцены |
| Pinned only | Без недавних (beside "5 недавних" on the TV and "Ещё 5" on the phone, where four of these share one line) |
| Remove from {group}, Taken out of Favourites | Убрать из группы «{group}», Убрано из избранного |
| Adjust (in a tile's menu) | Настроить |
| Nothing to continue yet, Nothing to continue now | Пока нечего продолжать, Сейчас нечего продолжать |
| App groups | Группы приложений |
| Apps only | Только приложения |
| Channels from apps | Каналы приложений |
| Default home screen | Главный экран по умолчанию |
| the TV's own home screen | стандартный главный экран |
| Home, More (the phone's tabs) | Главная, Ещё |
| What's on (the phone's first page) | На экране |
| TV settings | Настройки телевизора on the TV, where it opens Android's own; Настройки Lounge on the phone, where it opens Lounge's |
| Ask AI: (before what it has just done) | ИИ: ("ИИ: громче"), the one place the name is shortened |
| Art mode | Картинная галерея |
| Favourites | Избранное ("Добавить в избранное", "В избранном") |
| What's new | Что нового |
| Live (a badge), Live TV | В эфире, Прямой эфир |
| New (a badge) | Новое |
| Mark as watched | Отметить как просмотренное |
| Recently added, New on, Coming up | Недавно добавленное, Новое, Скоро |
| Watchlist, Plan to watch | К просмотру, Запланировано |
| Library, playlist, recording, feed | Медиатека, плейлист, запись, лента |
| Library of Stremio and of Nuvio | Библиотека, which is their own word |
| Diagnostics, Log, backup | Диагностика, Журнал, резервная копия |
| Things Lounge knows about, Last rebuild took, Work waiting | Элементов в Lounge, Экран построен за, Заданий в очереди |
| release (of Lounge) | версия |

| English | Russian |
|---|---|
| home, as in lamps and sensors | умный дом ("Switch things at home": Управлять умным домом) |
| home network | домашняя сеть |
| setting, settings | параметр, настройки |
| key | кнопка on a remote, клавиша on a keyboard, ключ for a secret |
| arrow keys | стрелки; Вверх, Вниз, Влево, Вправо |
| press, choose, tap | нажать, выбрать, нажать |
| Volume up, Volume down, Mute, Muted | Громче, Тише, Без звука, Без звука |
| Previous, Next (a track) | Предыдущий трек, Следующий трек |
| Rewind, Fast forward | Перемотка назад, Перемотка вперёд |
| Next (a step in setup) | Далее |
| box, streamer | приставка |
| controller | геймпад |
| wake, go to sleep, standby | включить, перейти в спящий режим, режим ожидания (a state: Ожидание) |
| restart | перезапустить an app, перезагрузить the TV |
| Remove, Delete, Uninstall | Удалить |
| Dismiss; Remove from a group or from Favourites | Убрать |
| Forget (a phone) | Забыть |
| light | свет; лампа when counted |
| sensor, reading | датчик, показание |
| account, username, password | аккаунт, имя пользователя, пароль |
| access token, API key | токен доступа, ключ API |
| publisher, maker | издатель, автор |
| the focused tile | выбранная плитка |

Android's own names, as Android TV writes them: «Специальные возможности» (Accessibility),
«Специальный доступ» (Special app access), «Установка неизвестных приложений» (Install unknown
apps), «Поверх других приложений» (Display over other apps), «Устройства поблизости» (Nearby
devices), «Разрешения» (Permissions), «Разрешить доступ к настройкам» (Allow restricted settings),
«Система» (System), «Об устройстве» (About), «Сборка ОС Android TV» (Android TV OS build),
«Остановить» (Force stop). The tick box on the USB debugging prompt reads «Всегда разрешать отладку
с этого компьютера», quoted as «Всегда разрешать», and the button is «Разрешить».

Home Assistant's own names, as its Russian interface has them: «Пространство» (area), «Ярлык»
(label), «Объект» (entity), «Проект» (blueprint), «Сцены», «Скрипты», «Автоматизации», «Люди»,
«Голосовые ассистенты», «Безопасность» (the Security tab of a profile), «долгосрочный токен
доступа» (long-lived access token). In Lounge's own words an area is a "комната".

Its words for how a device stands are kept too, apart from these:

- **A lock** is "Заблокировано" or "Разблокировано", on its tile, in its panel and after a press,
  and the buttons are "Заблокировать" and "Разблокировать". Home Assistant writes "Открыто" both
  for a lock that is unlocked and for a door that stands open, and here the two are on neighbouring
  tiles. "Открыто" is left for doors, windows and blinds. The tile for every lock at once is "Всё
  заперто", with several unlocked "Не заперто: {n}", and with one "{name}: не заперто", since
  "Разблокировано" and a name do not fit a tile. A title that names one lock, door or window puts
  the name first ("{name}: открыто"), so the name is what stays when the tile cuts the line.
- **The sky** has the same words as in the plugin «Погода»: "Солнечно" by day and "Ясно" at night,
  "Малооблачно" for partly cloudy, "Облачно", "Сильный дождь". "Переменная облачность" does not fit
  a tile.
- **The mode Auto** is "Авторежим", since "Включено, автоматический" does not fit under a tile.

Other services' words stay theirs in the same way: a PC is paired in Moonlight by "создать пару",
as Moonlight's own menu says, though a phone is "подключён" to Lounge.

#### Phrases that come back often

| English | Russian |
|---|---|
| …, then try again. | … и попробуйте ещё раз. |
| Try again in a moment. | Попробуйте ещё раз чуть позже. |
| Try again (a button) | Повторить |
| The TV couldn't do that. | Телевизору не удалось это сделать. |
| Couldn't … | Не удалось … |
| Didn't work | Не получилось |
| Done | Готово |
| One moment | Минутку |
| Loading…, Connecting…, Sending… | Загрузка…, Подключение…, Отправка… |
| Connected, Not connected | Подключено, Не подключено |
| Not set, Saved, None, In use | Не задано, Сохранено, Нет, Используется |
| Nothing yet, No channels yet | Пока ничего нет, Каналов пока нет |
| Automatic, Same as the TV | Автоматически, Как на телевизоре |
| Needs setup, Problem | Нужна настройка, Проблема |
| Needs Power Setup | Нужен расширенный доступ |
| Yes, remove it | Да, удалить |
| OK opens Power Setup. | OK откроет раздел «Расширенный доступ». |
| Press Back to undo | Чтобы отменить, нажмите «Назад» |
| Press to … | Нажмите, чтобы … |
| Don't show this again | Больше не показывать |
| Hidden from every row | Скрыто во всех рядах |
| Like http://192.168.0.10:8096 | Например, http://192.168.0.10:8096 |
| Leave it empty | Оставьте поле пустым |
| Sign in on your phone | Войдите на телефоне |
| Signed in, Sign out | Вход выполнен, Выйти |
| Just now, {n} minutes ago | Только что, {n} минут назад |

#### Length

Russian runs longer than English, and tiles and rows of Settings are narrow. The 265 pixels of a
notice tile's title hold about 16 Russian letters, and the 140 of a small tile 8 or 9.

Shorten like this:

- Leave out "ваш", "свой", "данный", "можете" and every "пожалуйста".
- Take the shorter word: "нужен" for "требуется", "нет" for "отсутствует", "чтобы" for "для того
  чтобы", a verb for "выполнить" and a noun.
- Keep only the noun in a title when the line under it says what to do: "Телепрограммы" for "Turn
  on TV listings", "Уведомления" for "Turn on notifications".
- Write ТВ for "телевизор" in a title. In a sentence it stays "телевизор", unless a setting's help
  would pass 160 characters because of it, after which the TV shows only its first sentence.
- Write "1 ч 20 мин" for "1 час 20 минут" where the English is short too.

Do not shorten like this:

- No cut words: not "прил.", "настр.", "автом." or "уведомл.". The only shortened words are the
  units above, тыс., млн, млрд, ТВ, ИИ and ПК.
- No missing half of an error. The cause and the fix both stay.
- No English word where Russian has one, and no name shortened in one place and whole in another,
  apart from the small tiles in the glossary.

### Chinese in detail

What the tables above leave open, so that every part of Lounge is written in the same Chinese. It is
the Chinese of mainland China, in simplified characters. A TV set to Traditional Chinese is shown
the other catalog, so nothing here has to suit Taiwan or Hong Kong.

#### Voice

- **你, and mostly nobody.** 您 is how a bank or a call centre speaks, and Lounge speaks to someone on
  their own sofa. Leave the pronoun out wherever the sentence stands without it: "按返回键撤销",
  "手机上会显示完整步骤". Android's own screens say 您; only their names are quoted here, so the two never meet
  in a sentence.
- **Buttons, switches and menu rows are a bare verb, or a verb and its object**: "打开", "隐藏",
  "固定到舞台", "移除插件". Two to six characters is usual. Never 请, never 点击, and no 吧 or 哦.
- **A question before something is done** is asked by the button itself: "Yes, remove it" is "确认移除",
  never "是的，移除它".
- **A finished thing takes 已**: "已发送", "已固定到舞台". A state that lasts takes 已, 未 or 正在, on the right
  of a Settings row too: "已全部显示".
- **Errors say what happened, then what to do**, as two short sentences: "电视没能保存。看看电视的存储空间够不够，再试一次。"
  A refusal names someone: "有人在手机上拒绝了登录。" Use 没能 for something that failed this once and 无法 for
  something that cannot be done here at all. No 请, 抱歉, 操作失败 or 发生错误, and no 您的.
- **Waiting is 正在 and a verb**: "正在连接…". "One moment" is "稍等".
- **Short words over office words**: 用 for 使用, 再 for 然后再, 能 for 能够, 看看 or 检查 for 进行检查. Avoid 进行, 相关,
  该, 其 and 被, and a string of 的. "It" is repeated as a noun or left out, seldom 它.

#### Names dropped into a sentence

A value in a place may be Chinese (爱奇艺, 天气) or Latin (Jellyfin), and the sentence has to read right
with either.

- **A name of an app, title, row, group, room, device or plugin** goes in quotes inside a sentence:
  "没能打开“{title}”。" The quotes hold it together and settle the spacing.
- **After a colon** it needs no quotes: "设置：{plugin}" where a tile's title is short of room.
- **A short state on a tile** puts the name before a colon: "{name}：已关闭". A message about something
  just done puts it last: "已删除“{name}”".
- **A label made of places and marks alone** has no quotes: "{app}：{channel}".
- **{service}** is always a Latin name such as Trakt, so it goes bare with spaces: "{service} 没有响应".
- **{when} and the like**, which hold a whole phrase ("刚刚", "5 分钟前"), stand at the start of the line
  or after a mark and take no space: "{when}打开过", "{when}检查过", "{n} 项内容，{when}刷新过".
- **A name on the screen that a sentence points at** is in quotes, spelled as the screen spells it:
  "在电视的设置里打开“系统”，再打开“关于”". "Settings, Rows" is "设置里的“栏目”". 设置 itself, the names of keys, and
  features used as ordinary words ("儿童模式已开启", "需要高级权限") take no quotes.
- **Whose settings** they are is always clear. 电视的设置 is Android's and nothing else. Lounge's own are
  设置 on the TV and "电视的 Lounge 设置" on the phone, and a text that may show on either says
  "Lounge 设置".
- **A row named in a plugin's description** is quoted too: "把 Emby 服务器上的“继续观看”、“最近添加”和“收藏”带到主屏幕。"
  What is no row's name is not: 直播频道、节目单和录像.

The core's three row endings are all "{row} · {plugin}", since the code needs the row first and
Chinese would otherwise put the plugin first. A row title ends the same way: "最近添加 · Jellyfin",
"收藏 · Emby", "接下来 · Trakt". A library's name goes after a colon: "最近添加：{library} · Jellyfin".

#### Counts

Chinese has one plural form. A catalog fills `msgstr[0]` alone and a `<plurals>` carries `other`
alone.

```po
msgid "{n} app"
msgid_plural "{n} apps"
msgstr[0] "{n} 个应用"
```

- **The one form must read right with 1 and with 100.** It always keeps the number, even where the
  English spells out "One" or "an". No 们, and no 些 beside a number.
- **A number needs a measure word before a noun**: 个 for apps, plugins, rows, groups, channels,
  inputs, devices, items and games; 部 for films and series only; 集 for episodes; 季 for seasons; 首
  for songs; 条 for notifications and headlines; 张 for tiles, pictures and albums; 盏 for lights; 台
  for TVs, computers and phones; 把 for locks; 扇 for doors and windows; 人 or 位 for people. What
  Continue watching holds may as well be a game, a video or a podcast, so "{n} titles" is "{n} 项",
  as is any count of mixed things.
- **No second measure word** after a unit that is one itself: "5 分钟", "3 天", "2 小时", "4 周", "6 集". A
  month is "3 个月". A count of people watching is "{n} 人在看".
- **Leave the noun out** where the row or title above has said it: "{n} recent" is "最近 {n} 个",
  "{n} hidden" is "已隐藏 {n} 个". The measure word stays.
- **Ordinals** are 第 with the number: "第 {place} 个，共 {count} 个".

#### Typography

- **Full-width marks** in every Chinese text: ，。：；？！、（）“”. Inner quotes are ‘’. A full stop ends
  whatever ends with one in English, and a title or button has none. Titles of films keep “”, not
  《》, because a place may hold an app or a channel just as well.
- **Half-width marks** stay inside what is not Chinese: addresses, code, file names, "21:30", "2.7",
  "1.2.5", "45.76, 4.84", "播放/暂停". A bracket or colon beside a Latin word in a Chinese sentence is
  still full-width: "API 密钥（可选）".
- **A list that a person types** may be split with the comma a Chinese keyboard types, so the help
  says only "用逗号隔开". The marks 、 and ； work too and are not named.
- **One space between Chinese and Latin letters or digits**, as Android writes it: "打开 Lounge",
  "USB 调试", "3 个应用", "第 2 季第 4 集", "问 AI", "{n} 分钟前". No space beside a full-width mark
  ("在 Lounge 里，按…", "“Netflix”已隐藏"), before % or °, or between two Chinese words. A place that
  always holds a number, a time, a version, an address or a Latin name counts as Latin.
- **The space is the plain one.** Chinese breaks a line between any two characters, so a no-break
  space has little to do. Where one is truly wanted it is U+00A0, never U+202F or U+2009.
- **Listing**: 、 between things, and before the last one too, so "{first} and {last}" and
  "{first}, {next}" are both joined with 、. 和 would need a space beside Latin names and none beside
  Chinese ones. Parts of a line that are not a list, such as a state and a time, are joined with ，.
- **Names joined inside quotes.** `sheets_home_names_and` and `onboarding_power_homes_and` read
  "%1$s”、“%2$s", because the text they go into has the outer marks. The first also joins the names
  Ask AI says, so any text that takes a list of names keeps the same “ ” around its place.
- **The ellipsis** is one character (…), as Android has it, not the …… of a book.
- **No dash inside a sentence**: use ，or ：. A range has "–" with no spaces: "19:00–20:30".
- **Numbers** are digits, with a point for decimals and a comma between thousands (7.5, 44,168),
  also where the English spells the count out: "6 位数字", "按 4 次方向键", "最多 6 个". 一 and 两 stay in
  ordinary phrases: 再试一次, 下一个, 检查两次, 两个字母. Large counts that a text can word are in 万 and 亿; one
  that arrives in thousands stays "{thousands}k", since "12.5 千" is not how anyone counts.
- **Units** in a sentence are Chinese: 秒, 分钟, 小时, 天. MB, GB and km/h stay, after a space. A
  temperature is 21°.
- **Dates**: "11 月 16 日", "2026 年 12 月", "11 月 16 日星期五". A weekday is 星期五; 周五 only where the English
  is short too, and 下周五 for "next Friday".
- **Clock times**: "今天 15:30", "21:00 结束". On a TV set to 12 hours the half of the day comes first:
  "上午 9:30", "下午 3:30". Noon is 中午 and midnight 零点. An hour that is spoken is on the 24-hour clock
  with 点 and no 上午 or 下午, since the code counts it on to 23: "你常在 {hour} 点看". A day before such a
  time closes up in code (星期五下午 3:30), so a text keeps its plain space between the two places.
- **Latin names keep their capitals**, with nothing in capitals for emphasis.

#### Product names and technical words

- **Never translated**: Lounge, the names of products, services and people (Home Assistant,
  Jellyfin, Plex, Netflix, Android, Google TV, Shizuku), HDMI, HDMI-CEC, ARC, Wi-Fi, USB, VPN, API,
  AI, M3U, XMLTV, RSS, OLED, JSON, webhook, PIN. Client ID and Client secret stay English, because
  the sites that give them out are in English.
- **Wi-Fi stays Wi-Fi.** Android's mainland text has WLAN, and people say Wi-Fi.
- **These have Chinese**: Bluetooth 蓝牙, Ethernet 有线网络, server 服务器, QR code 二维码, certificate 证书, port
  端口, proxy 代理, firewall 防火墙, link 链接, browser 浏览器, microphone 麦克风, keyboard 键盘, headphones 耳机,
  camera 摄像头 at home and 相机 on a phone, optical 光纤, podcast 播客, open source 开源.
- **A plugin with a plain name is translated**: Weather 天气, Calendar 日历, Podcasts 播客, Internet radio
  网络电台.
- **Mainland words**, where Taiwan differs: 视频 (not 影片 or 視訊), 软件 (软体), 设置 (设定), 网络 (网路), 屏幕 (萤幕),
  默认 (预设), 应用 (应用程式), 信息 (资讯), 程序 (程式), 质量 (品质), 登录 (登入), 文件 (档案), 用户 (使用者), 服务器 (伺服器), 智能 (智慧).

An example in the source stays as the English has it unless the service is known to take a Chinese
one. "Portland, Maine" stays. The radio plugin knows countries by their Chinese names, so its
example is "中国" beside the code CN, and a town's own name may be typed in Chinese, which the weather
service does know.

#### The keys of the remote

Mainland TVs print and say 确定, 返回, 主页, 菜单 and 方向键, so in a sentence each is a 键 with no quotes:
"按确定键", "长按确定键", "按主页键回到 Lounge", "按上键". On the phone's own remote the labels are bare: 确定, 返回, 主页,
菜单. OK is never left as "OK 键": people call the key 确定键 whatever is printed on it. A controller's A,
B, X, Y, Start and Select stay.

"OK opens X" is "按确定键打开“X”", and where the line is short "按确定键" may lead: "按确定键撤销".

#### Why these words

- **舞台** for the Stage, a plain word that fits "固定到". 精选 and 推荐 would promise that someone chose
  what is there, and 焦点 is where the remote points.
- **栏目**, not 行. A bare 行 is odd as a title in Settings, can be read two ways and also means
  "all right". 栏目 is what Chinese TV apps call a named strip. A television show is always a 节目, so
  the two do not meet.
- **卡片**, not 磁贴, which belongs to Windows, nor 图标, which is only the picture.
- **我的应用**, since Chinese interfaces say 我的 where English says "Your": 我的主题, 我的电台.
- **信号源**, as Chinese TVs name their HDMI and other inputs. 输入 reads as typing.
- **节目单** for the guide. 指南 is a manual. 电视节目表 is only Android's TV listings: Lounge's own row for
  them has that name, and a text that points at Android's screen quotes the permission, which reads
  “读取所有电视节目表”.
- **动态画面** for a scene. Home Assistant's scenes are 场景, and 动画 is also a cartoon.
- **高级权限** for Power Setup. 高级设置 looks like one more page of settings, and what a person gives here
  is a permission. "Connect Power Setup" is 开启高级权限; its button alone says 连接 and its state 已连接.
- **Lounge 手机端** for the Phone companion. 手机助手 is a kind of app store in China, and 手机版 would be an
  app.
- **精简模式**, not 流畅模式: it says what is left out, which is what its page lists. 简洁模式 would mean fewer
  things on the screen.
- **A 到 Z** for the order of All apps, since a Chinese name is filed there under the first letter of
  its pinyin, among the Latin ones.
- **按键音** for Sounds, the name on Chinese TVs for the clicks of moving about. 声音 is the TV's own
  sound and 音效 its equaliser.
- **定时关机** for the sleep timer, as Chinese TVs have it.
- **舞台, 栏目 and 高级权限** were weighed again against the whole translation, beside 精选, 行 and 高级设置, and
  kept: each reads well in every sentence that needs it.
- **语音** for Speak. 说话 as a button is an order. What it starts is 语音输入, and 聆听 is only for the TV
  listening at that moment: "正在聆听…", "停止聆听".
- **锁定 and 解锁** for the apps Kids mode holds closed and lets go. 关闭 would only mean closing them
  once.
- **停用 and 重新启用** for turning another home screen off and back on. Such an app stays installed, and
  关闭 would be read as closing it.
- **换个配对码** for the button New code beside a pairing code, since 新配对码 names a thing and not what the
  button does. A plugin's sign-in has a 代码, so there "Get a new code" is 获取新代码.
- **开 and 关** for On and Off, which read as a state and as a choice alike. 开启 alone reads as a
  button. Home Assistant's devices keep its own words, below.
- **剧集** is a series and 集 an episode of it. Jellyfin's Chinese uses 剧集 for an episode; here it
  never does.
- **设置** is both "Settings" and "Set up". A button that stands alone is 去设置, so it is not taken for
  the page.
- **完成** is a button that closes something. **已完成** is the state of a step that is finished.
- **内容** for a title that may be a film, a series, a game or a podcast. A film is 电影, and a title in
  Seerr is a 作品, since only films and series are there. 影片 is not used: it would promise a film.
- **取消配对** for forgetting a phone. It takes no object, so with one it is "取消这台手机的配对",
  "已取消“{name}”的配对" and "电视已取消与这台手机的配对".
- **开启** is to turn a setting on and **打开** to open something or switch on a TV or a lamp.
- **联动智能家居** for Tell your home. 联动 is what Chinese smart home apps call one thing setting off
  another.
- **光晕** for the light behind a tile. 背光 is the lamp in the TV's own panel.
- **弹窗** for a pop-up. 通知 is what Android's apps send.
- **按键识别** for Button presses. 监听 sounds like eavesdropping, which the text there takes pains to
  deny.
- **清除** for dismissing a notification, as Android has it, and **移出** for taking something out of a
  group or out of Favourites. A plugin is 移除 and an app 卸载. 删除 is kept for what is really deleted.
- **想看** for a watchlist, as Chinese film sites say it.

#### More names

| English | Chinese |
|---|---|
| Kids mode | 儿童模式 |
| Time each day | 每日时长 (its help: 显示屏保时不算。{time} 开始新的一天，重新计时。) |
| Bedtime, Bedtime ends | 就寝时间, 起床时间 |
| Grown-ups, Grown-ups only | 家长, 仅限家长 |
| code (of Kids mode) | 密码 |
| code (a sign-in shows) | 代码 |
| Tell your home | 联动智能家居 |
| Pop-ups from your home | 智能家居弹窗 |
| pop-up | 弹窗 |
| Chime | 提示音 |
| a ring at the door | 有人按门铃 |
| Remote buttons | 遥控器按键 (the service: Lounge 遥控器按键) |
| Button presses | 按键识别 |
| Home opens Lounge | 主页键打开 Lounge |
| Sleep timer | 定时关机 |
| Everything off | 全部关闭 |
| Access | 权限 |
| Look | 外观 |
| Remote and sounds | 遥控器和按键音 |
| This TV | 这台电视 |
| About and updates | 关于和更新 |
| Rows | 栏目 |
| top bar | 顶栏 |
| Pin to the front of Your apps | 固定到“我的应用”最前面 |
| Pinned only | 仅固定的应用 |
| Add to a group | 添加到分组 |
| Remove from {group} | 移出“{group}” |
| Adjust (in a tile's menu) | 调整 |
| Nothing to continue yet, Nothing to continue now | 还没有可继续观看的内容, 现在没有可继续观看的内容 |
| App groups | 应用分组 |
| Apps only | 仅显示应用 |
| Channels from apps | 应用频道 |
| Default home screen | 默认主屏幕 |
| the TV's own home screen | 电视自带的主屏幕 |
| Home, More (the phone's tabs) | 首页, 更多 |
| What's on (the phone's first page) | 电视内容 |
| TV settings | 电视设置 on the TV, where it opens Android's own; Lounge 设置 on the phone, where it opens Lounge's |
| Ask AI: (before what it has just done) | AI： ("AI：已暂停"), the one place the name is shortened |
| Art mode | 艺术模式 |
| Your themes, Walls, Lamp | 我的主题, 墙面, 灯光 |
| Favourites | 收藏 (已加入收藏, 已移出收藏) |
| What's new | 更新内容 |
| Live (a badge), Live TV | 直播, 电视直播 |
| New (a badge) | 新 |
| Mark as watched | 标为已看 |
| Recently added, New on {service}, Coming up | 最近添加, 新内容 · {service} (YouTube: 新视频 · YouTube), 即将播出 (in a calendar: 即将开始) |
| Watchlist, Plan to watch | 想看, 计划观看 |
| Library, playlist, recording, feed | 媒体库, 播放列表 (Spotify: 歌单), 录像, 订阅源 |
| Report a problem | 反馈问题 |
| New code (for pairing), Get a new code (a plugin's sign-in) | 换个配对码 (in a sentence: 新的配对码), 获取新代码 |
| held closed, let go (Kids mode) | 锁定, 解锁 |
| Connect Power Setup, Connect (its button), Connected | 开启高级权限, 连接, 已连接 |
| turn off, turn back on (another home screen) | 停用, 重新启用 |
| Show pop-ups over other apps | 在其他应用上显示弹窗 |
| Diagnostics, Log, backup | 诊断信息, 日志, 备份 |
| Things Lounge knows about, Last rebuild took, Work waiting | 已收录内容, 上次更新主屏幕用时, 待处理任务 |
| release (of Lounge) | 版本 |

| English | Chinese |
|---|---|
| home, as in lamps and sensors | 智能家居, or 家里 where a person would say it (控制家里的设备) |
| home network | 家庭网络 |
| arrow keys, Menu | 方向键 (上键, 下键, 左键, 右键), 菜单 |
| four arrow presses (the code of Kids mode) | 按对 4 次方向键 where it leaves the mode; presses are counted with 次 |
| press, hold, choose, tap (on the phone) | 按, 长按, 选择, 点按 |
| Volume up, Volume down, Mute, Muted | 音量加, 音量减, 静音, 已静音 |
| Previous, Next (a track) | 上一个, 下一个 |
| Rewind, Fast forward | 快退, 快进 |
| Next (a step in setup) | 下一步 |
| the gear button | 齿轮键 |
| controller | 手柄 |
| soundbar, TV speakers, Bluetooth (sound outputs) | 回音壁, 电视扬声器, 蓝牙 |
| voice input, Listening… | 语音输入, 正在聆听… |
| wake, go to sleep, standby | 唤醒, 进入待机, 待机 |
| turn the TV on, off | 打开电视, 关闭电视 |
| restart | 重启, for an app and for the TV |
| turn on, turn off (a setting) | 开启, 关闭 |
| Remove (a plugin), Delete, Uninstall (an app) | 移除, 删除, 卸载 |
| Dismiss | 清除 (已清除) |
| Forget (a phone), Forget this phone | 取消配对, 取消这台手机的配对 |
| light, sensor | 灯 (盏), 传感器 |
| account, username, password | 账号, 用户名, 密码 |
| access token, API key | 访问令牌, API 密钥 |
| publisher, maker | 发布者, 作者 |
| the focused tile | 选中的卡片 |
| download, loading | 下载, 加载 |

Android's own names, as Android TV writes them: “无障碍功能” (Accessibility), “特殊应用权限” (Special app
access), “安装未知应用” (Install unknown apps), “显示在其他应用的上层” (Display over other apps), “附近的设备” (Nearby
devices), “权限” (Permissions), “允许受限制的设置” (Allow restricted settings), “系统” (System), “关于” (About),
“Android TV 操作系统版本” (Android TV OS build), “强行停止” (Force stop), “始终” (Always). The version and the
build have the same name on that About page, so say which: the lower of the two. The tick box on the
USB debugging prompt reads “一律允许使用这台计算机进行调试”, quoted as “一律允许”, and the button is “允许”.

Home Assistant's own names, as its Chinese interface has them: “区域” (area), “标签” (label), “实体”
(entity), “蓝图” (blueprint), “场景”, “脚本”, “自动化”, “人员” (People), “语音助手” (Voice assistants), “安全” (the
Security tab of a profile), “长期访问令牌” (long-lived access token). In Lounge's own words an area is a
房间. An automation's actions are 动作, under the heading “就执行”.

Its words for how a device stands are kept too: 开启 and 关闭 for a light, a switch or a fan, 已锁定 and
已解锁 for a lock, 已打开 and 已关闭 for a door, a window or a blind, 在家 and 离家 for a person, 在家布防, 离家布防,
夜间布防 and 已撤防 for an alarm, 制热, 制冷, 除湿 and 仅送风 for heating and cooling, 待机, 空闲 and 未知.

Lounge has its own words where Home Assistant's do not fit a tile or mislead. "Climate" is 温控 and a
thermostat 温控器, since 空调 leaves out a radiator. A vacuum's "Send home" is 回充, on its way it is 正在回充,
and docked it is 在充电座.

The sky has the same words there and in the plugin 天气: 晴 for sunny and for clear, 多云 for partly
cloudy, 阴 for cloudy, 雷暴 for a thunderstorm, 雷阵雨 for thunder and rain and 雷暴伴冰雹 for thunder and
hail. Only plain rain and snow differ. The plugin grades them, so they are 中雨 and 中雪 between 小 and
大; Home Assistant has 雨 and 雪.

Other services' words stay theirs in the same way: Jellyfin's Quick Connect is “快速连接” and its
Dashboard “控制台”.

#### Phrases that come back often

| English | Chinese |
|---|---|
| …, then try again. | …，再试一次。 |
| Try again in a moment. | 稍后再试。 |
| Try again (a button) | 重试 |
| The TV couldn't do that. | 电视没能完成这个操作。 |
| Couldn't open {title}. | 没能打开“{title}”。 |
| {plugin} didn't answer in time. | “{plugin}”没有及时响应。 |
| {service} didn't answer at {address}. | {service}（{address}）没有响应。 |
| in the plugin's settings | 在插件设置里 |
| {service} rejected the username or password. | {service} 的用户名或密码不对。 |
| {service} didn't accept the API key. (or a token) | {service} 没有接受 API 密钥。 |
| {service} refused the Client ID. (a link, a request) | {service} 拒绝了这个 Client ID。 |
| {service} no longer accepts this sign-in. | {service} 的登录已经失效。 |
| This tile is out of date. (or a page) | 这张卡片已经过期。 |
| Didn't work | 没有成功 |
| Done | 完成 (a button), 已完成 (a finished step) |
| One moment | 稍等 |
| Loading…, Connecting…, Sending… | 正在加载…, 正在连接…, 正在发送… |
| Connected, Not connected | 已连接, 未连接 |
| Not set, Saved, None, In use | 未设置, 已保存, 无, 使用中 |
| Nothing yet, No channels yet | 还没有内容, 还没有频道 |
| Automatic, Same as the TV | 自动, 跟随电视 |
| Needs setup, Problem | 需要设置, 有问题 |
| Needs Power Setup | 需要高级权限 |
| Yes, remove it | 确认移除 |
| OK opens Power Setup. | 按确定键打开“高级权限”。 |
| Press Back to undo | 按返回键撤销 |
| Press to … | 按确定键… (on a tile, as in 按确定键安装更新) |
| Don't show this again | 不再显示 |
| Hidden from every row | 已在所有栏目中隐藏 |
| Everything from {source} hidden | 已隐藏来自“{source}”的所有内容 |
| Like http://192.168.0.10:8096 | 例如 http://192.168.0.10:8096 |
| Leave it empty | 留空 |
| Sign in on your phone | 在手机上登录 |
| Signed in, Sign out | 已登录, 退出登录 |
| Sign in (a plugin's state) | 需要登录 |
| The sign-in was declined on the phone. | 有人在手机上拒绝了登录。 |
| All shown | 已全部显示 |
| Thank you, from (over the maker's name) | 作者感谢你的支持 |
| Just now, {n} minutes ago | 刚刚, {n} 分钟前 |

#### Length

A Chinese character is about as wide as two Latin letters, and Chinese needs far fewer of them. The
265 pixels of a notice tile's title hold 9 characters and the 140 of a small tile 5. A text is still
never wider on the screen than the German for the same key.

A line may break between any two characters, so a title that is too long is cut in the middle of a
word. Keep a title short enough to fit whole, above all one with a Latin name in it. No cut words:
应用 is never 应, and 遥控器 is shortened only as the phone's tab.

### Traditional Chinese in detail

Traditional Chinese is written for Taiwan. It takes everything from "Chinese in detail" but the
points below: 你 and mostly no pronoun, names in places, counts, the one space beside Latin letters
and digits, 、 in lists, dates, row endings with " · ", and what stays untranslated are the same, so
a change to one of those is made in both.

It is not the Simplified text in other characters. A converter gives the characters and some of the
words, and the sentence still sounds like the mainland's. Each text is read against the English.

**Hong Kong and Macau read this catalog too.** 你, 主畫面, 遙控器, 伺服器 and 設定 are theirs as well. 網路, 螢幕,
影集, 影片, 智慧家庭, 聲霸, 支 for a phone and the names Android has in Taiwan lean Taiwan's way, and where the
two differ Taiwan's word is used.

#### Voice

- **請 has a small place.** Without any, an instruction reads as an order in Taiwan. It may open the
  fix in an error or a wait, once in a text: "無法儲存這項設定。請再試一次。", "請稍候". Never on a button, a switch
  or a menu row, and never 請問, 您 or 敬請.
- **無法 for both 没能 and 无法.** 沒能 sounds bookish in Taiwan. 沒有 serves where something merely did not
  happen: "電視沒有回應".
- **Confirming** is 確認 and the verb, as in Simplified: "確認移除".
- **與 joins two nouns in a title** ("關於與更新"); in a sentence it is 和.
- **Whose settings** they are is told apart as in Simplified: 電視的設定 is Android's, 設定 on the TV and
  "電視的 Lounge 設定" on the phone are Lounge's, and "Lounge 設定" serves for both.
- **完成** is the button and **已完成** the finished step.
- **囉** softens what Kids mode says to a child, and nothing else: "今天的電視就看到這裡囉。", "該睡覺囉".

#### Quotation marks

- **「 」 wherever Simplified has “ ”**, and 『 』 for a quote inside one. The marks “ ” and ‘ ’ are
  never used.
- They stand around a name in a place inside a sentence ("無法開啟「{title}」。"), a name on the screen
  that a sentence points at ("在電視的設定裡開啟「系統」"), a film's title, words a person said, and a word of an
  English page that is quoted ("「External」").
- They are not used after a colon, in a label made of places alone, around a key's name, or around a
  feature used as an ordinary word, just as in Simplified.
- A row named in a plugin's description has them: "把 Emby 伺服器上的「繼續觀看」、「最近新增」和「我的最愛」帶到主畫面。"
- The two texts that join names inside quotes read "%1$s」、「%2$s", and a text that takes a list of
  names, Ask AI's among them, has 「 」 around its place.
- They are full-width, so no space stands beside them, and a code sample or an address keeps its
  straight quotes.

#### Taiwan's words

| Simplified | Traditional |
|---|---|
| 视频 | 影片 |
| 软件 | 軟體 |
| 设置 | 設定 |
| 网络 | 網路 |
| 屏幕 | 螢幕; a whole screen of Lounge or its picture is a 畫面 |
| 默认 | 預設 |
| 信息, 消息 | 資訊, 訊息 |
| 程序 | 程式 |
| 登录, 退出登录 | 登入, 登出 |
| 文件, 文件夹 | 檔案, 資料夾 |
| 用户, 用户名 | 使用者, 使用者名稱 |
| 服务器 | 伺服器 |
| 账号 | 帳號 |
| 智能 | 智慧 |
| 链接 | 連結 |
| 连接, 网络连接 | 連線 (連接 only for a cable), 網路連線 |
| 地址 | 位址 of a server or a device; 網址 of a web page, a link, a feed, a webhook or a live picture; 地址 of a wallet only |
| 访问 | 存取 |
| 令牌, 密钥 | 權杖, 金鑰 |
| 代码 (a sign-in shows) | 代碼 (程式碼 is only a program's text) |
| 脚本, 类型 | 腳本, 類型 |
| 存储空间 | 儲存空間 |
| 创建, 添加, 运行, 查找 | 建立, 新增 or 加到, 執行, 尋找 |
| 更改 | 變更, noun and verb |
| 恢复 | 還原 a backup, the layout, or what Remove Lounge puts back; 重新顯示 a hidden thing; 恢復 for what carries on again |
| 个人资料 | 個人檔案, a children's one 兒童個人檔案 |
| 日历, 日程 | 行事曆, 行程 (「Google 日曆」 only as the product's name) |
| 共享 | 共享相簿 in Immich; 分享 the act and its link; 共用 for a calendar's settings and for what is used jointly |
| 或更高版本 | 或更新版本 |
| 没有叫“X”的 | 沒有名為「X」的 |
| 获取, 撤销, 识别 | 取得, 復原, 辨識 |
| 响应 | 回應 |
| 检测到 | 偵測到 |
| 端口, 证书, 许可证 | 連接埠, 憑證 (a server's own: 自簽憑證), 授權 |
| 日志 | 記錄 (Home Assistant's is 「日誌」) |
| 自带的 | 內建的 |
| 重启 | 重新啟動 |
| 关注 | 追蹤, and 追隨 in the Twitch plugin, as Twitch has it |
| 邮箱 | 電子郵件 |
| 二维码 | QR Code |
| 播客 | Podcast |
| 播放列表, 歌单 | 播放清單, for both |
| 订阅源 | 訂閱來源 |
| 录像 | 錄影 |
| 收藏 | 我的最愛 |
| 剧集 | 影集 |
| 影院 | 戲院 |
| 手柄 | 手把 |
| 回音壁, 扬声器, 音箱 | 聲霸, 喇叭, 喇叭 |
| 摄像头 | 攝影機 |
| 快进, 快退 | 快轉, 倒轉 |
| 音量加, 音量减 | 調高音量, 調低音量 |
| 频道加, 频道减 | 頻道 +, 頻道 − (U+2212) |
| 应用商店 | App 商店 |
| 投屏 | 投放 |
| 点按 | 點一下 |
| 反馈问题 | 回報問題 |
| 没能 | 無法 |

- **App**, not 應用程式. People in Taiwan say App, and it is half as wide, which decides it on a tile:
  "所有 App", "我的 App", "{n} 個 App". 應用程式 is kept for the names on Android's own screens, which are
  quoted: 「應用程式」, 「特殊應用程式存取權」.
- **外掛程式**, not 外掛 alone, which is also a cheat for a game. 擴充功能 is a browser's.
- **開啟** serves for opening something and for turning a setting on, where Simplified has 打开 and 开启.
  A TV takes 打開: "打開電視".
- **台**, never 臺: 這台電視, 舞台, 平台, 電台.
- **Measure words** are those of Simplified but four: 支 for a phone (這支手機), 則 for a notification or
  a headline, 道 for a lock, 部 for a video.
- **依…順序** for an order: "依最近開啟的順序排列".
- **裡**, never 裏 or 里. **濕**, not 溼.
- **內容** for a title that may be a film, a series, a game or a podcast. 影片 is any video in Taiwan,
  so it is never the word for a title, and a film is 電影.
- **解除配對** for forgetting a phone. With an object it is "解除這支手機的配對" and "已解除「{name}」的配對".

#### Lounge's names

The glossary has the main ones. These differ from Simplified in more than their characters:

| English | Simplified | Traditional |
|---|---|---|
| Pin to the front of Your apps | 固定到“我的应用”最前面 | 釘選到「我的 App」最前面 |
| Pinned only | 仅固定的应用 | 只有釘選的 App |
| Apps only | 仅显示应用 | 只顯示 App |
| Channels from apps | 应用频道 | App 頻道 |
| App groups, Add to a group | 应用分组, 添加到分组 | App 群組, 加到群組 |
| Remove from {group}, Taken out of Favourites | 移出“{group}”, 已移出收藏 | 移出「{group}」, 已從我的最愛移除 |
| Default home screen, the TV's own home screen | 默认主屏幕, 电视自带的主屏幕 | 預設主畫面, 電視內建的主畫面 |
| top bar | 顶栏 | 頂端列 |
| Tell your home | 联动智能家居 | 連動智慧家庭 |
| Pop-ups from your home, pop-up | 智能家居弹窗, 弹窗 | 智慧家庭彈出訊息, 彈出訊息 |
| Button presses | 按键识别 | 按鍵辨識 |
| Home opens Lounge | 主页键打开 Lounge | 主畫面鍵開啟 Lounge |
| Remote and sounds, About and updates | 遥控器和按键音, 关于和更新 | 遙控器與按鍵音, 關於與更新 |
| Bedtime ends | 起床时间 | 起床時間 |
| Still (the background) | 静止 | 靜止, never 靜態 |
| Online (a gaming PC) | 在线 | 已開機 |
| The sign-in was declined on the phone. | 有人在手机上拒绝了登录。 | 有人在手機上拒絕了這次登入。 |
| four arrow presses (the code of Kids mode) | 按对 4 次方向键 | 按對 4 次方向鍵 |
| Thank you, from (over the maker's name) | 作者感谢你的支持 | 作者感謝你的支持 |
| Time each day | 每日时长 | 每日時間 (its help: 顯示螢幕保護程式時不計。{time} 開始新的一天，重新計時。) |
| Mark as watched | 标为已看 | 標示為已觀看 |
| Watchlist, Plan to watch | 想看, 计划观看 | 待看清單, 計劃觀看 |
| Forget (a phone), Forget this phone | 取消配对, 取消这台手机的配对 | 解除配對, 解除這支手機的配對 |
| backup, Restore | 备份, 恢复 | 備份, 還原 |
| App info | 应用信息 | App 資訊 |
| Sign in (a plugin's state) | 需要登录 | 需要登入 |
| Turned off by its update | 更新后已关闭 | 因更新而關閉 |
| Sign out, Yes, sign out, Signed out of {plugin} | 退出登录, 确认退出登录, “{plugin}”已退出登录 | 登出, 確認登出, 已登出「{plugin}」 |
| Hold OK for more | 长按确定键查看更多 | 長按 OK 鍵查看更多 |
| A to Z (the order of All apps) | A 到 Z | 依名稱 |
| Faint, Soft, Rich (a theme's colour) | 清淡, 柔和, 浓郁 | 淡, 柔和, 濃 |
| Diagnostics, Log | 诊断信息, 日志 | 診斷資訊, 記錄 |
| home network | 家庭网络 | 家用網路 |
| TV settings | 电视设置, Lounge 设置 | 電視設定, Lounge 設定 |
| Show pop-ups over other apps | 在其他应用上显示弹窗 | 在其他 App 上顯示彈出訊息 |
| One moment | 稍等 | 請稍候 |
| Try again in a moment. | 稍后再试。 | 請稍後再試。 |
| …, then try again. | …，再试一次。 | …，然後再試一次。 |

Themes: Dusk 暮色, House 影廳, Hearth 爐邊, Opera 歌劇院, Marquee 戲院招牌, Green room 墨綠廳, Moonlight 月光,
Graphite 石墨, Cabaret 歌舞夜, Aquarium 水族館, Absinthe 苦艾, Ultraviolet 紫外光, Blackout 熄燈, High contrast
高對比.

Scenes: Ink 水墨, Current 流水, Rain 夜雨, Smoke 輕煙, Embers 餘燼, Shallows 水光, Lava 熔岩, Aurora 極光, Silk 絲綢,
Curtain 大幕, Moonpath 海上月, City 城市燈火, Record 黑膠, Eclipse 日食, Gravity 重力, Orbit 太空日出, Tide 夜潮,
Lanterns 天燈, Snow 夜雪, Palace 老戲院, Matinee 午後場, Noir 黑色電影, Jellyfish 水母, Dunes 沙丘, Toy Theatre 紙劇場,
Koi 錦鯉, Deco 鎏金, Night Train 夜行列車, Bounce 彈來彈去.

- **區塊** for a row. 欄目 is not said of a screen in Taiwan, 列 alone is as odd a title as 行, and 專區 is
  a shop's word. It was weighed again over the whole translation, against 列, and kept.
- **外掛程式** for a plugin, though it is long, was weighed the same way against 擴充功能 and kept: it is
  what software in Taiwan calls one, and 擴充功能 would point to a browser.
- **OK 鍵** was weighed against 確定鍵 and kept, for the reason under "The keys of the remote".
- **依名稱** for the order of All apps. Names in Chinese stand together under #, by strokes, ahead of A
  to Z, so "A 到 Z" would not be true, and the # label reads "中文、數字或符號開頭的 App". Filing by pinyin is
  for Simplified only.
- **輸入來源**, Android's word in Taiwan. 訊號源 is understood but belongs to a projector's menu.
- **節目表** for the guide, as people in Taiwan say it. 節目單 is what is handed out at a concert.
- **釘選** for pin. 固定 says only that a thing does not move.
- **進階權限**. 高級 is "high-class" in Taiwan.
- **Lounge 手機版**. 手機端 is the mainland's word, and in Taiwan 手機版 is what a site calls its page for
  phones.
- **連動**, Taiwan's spelling of the mainland's 联动.
- **彈出訊息**, not 彈窗, which is a browser's advertisement.
- **開始設定** for a button that stands alone. 去設定 and 前往設定 would open Settings.
- **贊助 Lounge**. 支持 is what a voter does and 支援 is what a program does.
- **天燈** and **戲院**, as Taiwan calls them.

#### The keys of the remote

OK stays OK: "按 OK 鍵", "長按 OK 鍵", "按 OK 鍵開啟「X」". Manuals in Taiwan write the key as it is printed,
and 確定 is a button on the screen. The others are 返回鍵, 主畫面鍵, 方向鍵, 上鍵, 下鍵, 左鍵 and 右鍵. As labels
on the phone they are OK, 返回, 主畫面 and 選單.

#### Dates, times and numbers

As in Simplified: "11 月 16 日星期五", "上午 9:30", "下午 3:30". Where the English is short a weekday is 週五,
with 週 and not 周. Midnight is 午夜. A spoken hour is on the 24-hour clock here too: "你常在 {hour} 點看".
Counts are digits as in Simplified ("6 位數字", "按 4 次方向鍵"), and 一 and 兩 stay in ordinary phrases
(檢查兩次, 兩個字母). "refreshed {when}" is "{when}重新整理過", like "{when}檢查過". Large counts are in 萬 and 億. A
day and a time close up in code here too (星期五下午 3:30).

#### Other products' names

Android, as Android TV writes it in Taiwan: 「無障礙功能」 (Accessibility), 「特殊應用程式存取權」 (Special app
access), 「安裝不明應用程式」 (Install unknown apps), 「重疊顯示於其他應用程式上方」 (Display over other apps), 「鄰近裝置」
(Nearby devices), 「權限」 (Permissions), 「解除受限制的設定」 (Allow restricted settings), 「系統」 (System), 「關於」
(About), 「Android TV 作業系統版本」 (Android TV OS build, the lower of two with that name), 「系統音效」 (System
sounds), 「應用程式」 (Apps), 「強制停止」 (Force stop), 「一律採用」 (Always, for a home screen). The tick box on the
USB debugging prompt reads 「一律允許透過這台電腦進行」, quoted as 「一律允許」, and the button is 「允許」. The TV listings
permission reads 「讀取所有電視節目表」 and is quoted so where a text points at that screen, while Lounge's own
row is 電視節目表.

Home Assistant, as its Traditional Chinese interface has it: 「分區」 (area), 「分類」 (label), 「實體」
(entity), 「藍圖」 (blueprint), 「場景」, 「腳本」, 「自動化」, 「人員」 (People), 「語音助理」 (Voice assistants), 「安全性」 (the
Security tab of a profile), 「永久有效存取權杖」 (long-lived access token), 「個人設定」 (a user's profile page),
「紀錄」 (Traces) and 「日誌」 (Logs). An automation's actions are 操作, under the heading 「然後執行」, which is
what a text names. In Lounge's own words an area is a 房間.

Its states: 開啟 and 關閉 for a light, a switch, a fan, a door, a window and a blind alike; 已上鎖 and 已解鎖
for a lock; 在家 and 離家; 在家警戒, 離家警戒, 夜間警戒 and 警戒解除 for an alarm; 暖氣, 冷氣, 除濕 and 僅送風; 待命 for idle and
for standby. Lounge's own standby, of the TV, is 待機, and what Kids mode does to an app is 鎖定 and 解鎖.

As in Simplified, "Climate" is 溫控 and a thermostat 溫控器. A vacuum's "Send home" is 返回充電, on its way
it is 正在返回充電, and docked it is 在充電座. 回充 is the mainland's short form.

The sky is worded as Taiwan's forecasts have it, in the weather plugin and in Home Assistant's
alike: 晴, 晴時多雲 (mostly sunny), 多雲 (partly cloudy), 陰 (cloudy), 雷雨 (thunderstorm), 雷陣雨 (thunder and
rain), 雷雨夾冰雹 (thunder and hail). Plain rain and snow are 雨 and 雪 in both, between 小雨 and 大雨: 中雨 and
中雪 are not words of a forecast in Taiwan.

Jellyfin: 「快速連線」 (Quick Connect), 「儀表板」 (Dashboard), 「一般」 (General).

The radio plugin knows countries by their Traditional names, so its example is 台灣 or TW, and the
weather plugin finds a town typed in Traditional. "Portland, Maine" stays.

#### Length

A character is as wide as in Simplified, 9 to a notice tile's title and 5 to a small tile. Taiwan's
words are often longer (外掛程式, 螢幕保護程式, 重新整理), so look again at every title: leave out what the line
under it says.

## Adding a language

1. Pick its tag: a language code, with a region only when Lounge ships two kinds of the
   language (`sv`, `pt-BR`).
2. `tools/words.py sync --add sv` starts a catalog for it beside every other one.
3. Add it to the lists that ship catalogs: `CATALOGS` in `core/lounge-core/src/lib.rs`,
   `LOCALES` and `locales!` in `plugins/sdk/src/lib.rs`. The phone app picks its catalog up
   from `companion/locales` by itself.
4. Add `values-sv/` beside each `values/` under `android/`, with every string and plural
   translated, and `language_tag` set to the tag in `core/design`. Add the folder's qualifier
   to `localeFilters` in `android/app/build.gradle.kts`. Where Android's qualifier is not the
   tag, as `values-in` for Indonesian (`id`), `tools/words.py` needs to know it too.
5. Add it to `Language.shipped` in `android/core/design`, with its own name for itself, so
   Settings offers it.
6. If the language counts differently from English, check `core/lounge-words/src/plural.rs`
   and `forms` in `companion/src/lib/lang.svelte.ts` know its rule, and
   `PLURAL_HEADERS` in `tools/words.py`.
7. Translate, then run `tools/words.py check` until it is quiet.
8. Look at it on a TV. Text that is cut off or wraps badly is a bug in the translation.

The bundled typefaces cover Latin scripts, Vietnamese aside in the text face, and Cyrillic. The
Cyrillic letters come from the typeface Onest and sit inside Lounge's own two typefaces, so
Russian shows in Lounge's own type. A language in a script other than Latin or Cyrillic falls
back to the TV's own typeface until one is added for it, as Chinese does, since the bundled ones
have no Chinese characters, and a right-to-left language also needs the layout mirrored and
checked.

## Improving a translation

Edit the `.po` file or the `values-<tag>` resource and open a pull request. Say what read
wrong and why the new wording is better; a reviewer who does not speak the language can then
still follow it. `tools/words.py check` must stay quiet.

In a `.po` file an entry looks like this:

```po
#. A note from the code, when there is one
#: lounge-core/src/engine.rs
msgid "Added to {source} today"
msgstr "Heute zu {source} hinzugefügt"
```

Change only the `msgstr`. An entry marked `#, fuzzy` is one whose English changed since it was
translated: correct it and remove the mark.
