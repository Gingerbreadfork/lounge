# Translating Lounge

Lounge is written in English and translated into Czech, Dutch, Filipino, French, German,
Hungarian, Indonesian, Italian, Polish, Brazilian Portuguese, European Portuguese, Romanian,
Russian, Spanish and Turkish. It follows the TV's language, and Settings has a
Language choice for a TV set to something else. The phone app follows the TV.

This page says where the text lives, how to write text so it can be translated, how each
language should sound, and how to add a language.

## Where the text lives

| What | Text is written in | Translations |
|---|---|---|
| The TV app (`android/`) | `res/values/*.xml` in each module | `res/values-<tag>/` beside it, such as `values-de/` and `values-ru/`; `values-pt/` is Brazil's, `values-pt-rPT/` Portugal's and `values-in/` Indonesian |
| The core (`core/`) | the Rust source, inside `t!` | `core/locales/<tag>.po` |
| The plugin SDK (`plugins/sdk/`) | the Rust source, inside `t!` | `plugins/sdk/locales/<tag>.po` |
| Each plugin (`plugins/<name>/`) | the Rust source, inside `t!` | `plugins/<name>/locales/<tag>.po` |
| The phone app (`companion/`) | the TypeScript and Svelte source, inside `t(...)` | `companion/locales/<tag>.po` |

The tags are `cs`, `de`, `es`, `fil`, `fr`, `hu`, `id`, `it`, `nl`, `pl`, `pt-BR`, `pt-PT`,
`ro`, `ru` and `tr`. Text with no translation is shown in English, so a half-finished language
never shows a blank.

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
  Polish, Czech and Russian; `one`, `few` and `other` in Romanian; `other` alone in Indonesian. In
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

| English | cs | fil | hu | id | pl | ro | ru | tr |
|---|---|---|---|---|---|---|---|---|
| Lounge | Lounge (m.; "aplikace Lounge" where a case is needed) | Lounge | Lounge (a Lounge, a Lounge-ot) | Lounge | Lounge (not declined; "aplikacja Lounge" where a case is needed) | Lounge | Lounge (m., not declined; "приложение Lounge" where a case is needed) | Lounge |
| Stage | Pódium | Entablado | Színpad | Sorotan | Scena (capitalised: "na Scenie", "Przypnij do Sceny") | Vitrină (Vitrina; "Fixați în Vitrină") | Сцена (capitalised and declined: "на Сцене", "Закрепить на Сцене") | Vitrin |
| row | řada | hilera | sor | baris | rząd | rând (rânduri) | ряд (ряды; "в ряду", "во всех рядах") | sıra |
| tile | dlaždice | tile | kártya | kartu | kafelek | card (carduri) | плитка | kutucuk |
| app | aplikace | app (mga app) | alkalmazás | aplikasi | aplikacja | aplicație (aplicații) | приложение | uygulama |
| Continue watching | Pokračovat ve sledování | Ituloy ang panonood | Nézd tovább | Lanjutkan menonton | Kontynuuj oglądanie (in a sentence: rząd „Kontynuuj oglądanie”) | Continuați vizionarea | Продолжить просмотр (in a sentence: ряд «Продолжить просмотр») | İzlemeye devam et |
| Your apps | Vaše aplikace | Iyong mga app | Alkalmazásaid (in sentences: az Alkalmazásaid sor) | Aplikasi Anda | Twoje aplikacje | Aplicațiile dvs. | Ваши приложения (in a sentence: ряд «Ваши приложения») | Uygulamalarınız |
| All apps | Všechny aplikace | Lahat ng app | Összes alkalmazás | Semua aplikasi | Wszystkie aplikacje (small tile: Aplikacje) | Toate aplicațiile | Все приложения (small tile: Все) | Tüm uygulamalar |
| group | skupina | grupo | csoport | grup | grupa | grup (grupuri) | группа | grup |
| Games | Hry | Mga laro | Játékok | Game | Gry | Jocuri | Игры | Oyunlar |
| Live now | Právě živě | Live ngayon | Most élőben | Sedang tayang | Teraz na żywo | În direct | Сейчас в эфире | Şu an canlı |
| Inputs | Vstupy | Mga input | Bemenetek | Input | Wejścia | Intrări | Входы | Girişler |
| TV controls | Ovládání TV | Mga kontrol ng TV | TV-vezérlés | Kontrol TV | Sterowanie | Comenzi TV | Управление ТВ (small tile: Телевизор) | TV kontrolleri |
| the TV | televize (TV where space is tight) | ang TV | a tévé | TV | telewizor | televizorul | телевизор (ТВ in a title) | TV (TV'yi, TV'de, TV'nizde) |
| the phone | telefon | ang telepono | a telefon | ponsel | telefon | telefonul | телефон | telefon (telefonunuz) |
| Up next | Další díl | Susunod | Következik | Berikutnya | Następne | Urmează | На очереди | Sıradaki |
| Pictures | Obrázky | Mga larawan | Képek | Gambar | Obrazy | Imagini | Изображения | Görseller |
| plugin | plugin (m., pl. pluginy) | plugin (mga plugin) | bővítmény (a bővítmény, a bővítmények) | plugin | wtyczka | plugin (pluginul, pluginuri) | плагин (m., pl. плагины) | eklenti (eklentiler) |
| Phone companion | Lounge v telefonu | Lounge sa telepono | Lounge a telefonon | Lounge di ponsel | Lounge na telefonie | Lounge pe telefon | Lounge на телефоне (in a sentence: страница «Lounge на телефоне») | Telefonda Lounge |
| Power Setup | Pokročilé nastavení | Advanced na setup | Haladó beállítás | Penyiapan lanjutan | Konfiguracja zaawansowana | Configurare avansată (in a sentence: Configurarea avansată) | Расширенный доступ (in a sentence: "подключите расширенный доступ") | Gelişmiş kurulum |
| Settings | Nastavení | Mga Setting | Beállítások | Setelan | Ustawienia | Setări | Настройки | Ayarlar |
| Ask AI | Zeptat se AI | Magtanong sa AI | Kérdezd az MI-t | Tanya AI | Zapytaj AI | Întrebați AI-ul | Спросить ИИ (in a sentence: функция «Спросить ИИ») | Yapay zekaya sor |
| AI model | model AI | AI model | MI-modell | model AI | model AI | model AI | модель ИИ | yapay zeka modeli |
| Speak | Mluvit | Magsalita | Beszéd | Bicara | Mów | Vorbiți | Сказать | Konuş |
| Search | Hledat | Maghanap / Paghahanap | Keresés | Cari | Szukaj (the screen: Wyszukiwanie) | Căutare | Поиск | Ara (button) / Arama (screen) |
| TV guide / the guide | TV program | Gabay sa TV / ang gabay | Műsorújság / a műsorújság | Panduan TV | Program TV | Ghid TV / ghidul | Телегид / телегид | TV rehberi / rehber |
| programme | pořad | programa | műsor | acara | program | emisiune | передача | program |
| channel | kanál | channel | csatorna | saluran | kanał | canal | канал | kanal |
| Notifications | Oznámení | Mga notification | Értesítések | Notifikasi | Powiadomienia | Notificări | Уведомления | Bildirimler |
| Now playing | Právě hraje | Nagpe-play ngayon | Épp megy | Sedang diputar | Teraz odtwarzane | Se redă acum | Сейчас играет | Şimdi oynatılıyor |
| Theme | Motiv | Tema | Téma | Tema | Motyw | Temă | Тема | Tema |
| Background | Pozadí | Background | Háttér | Latar belakang | Tło | Fundal | Фон | Arka plan |
| scene | scéna | eksena | jelenet | suasana | sceneria (never "scena", which is the Stage) | scenă | анимация (never "сцена", which is the Stage) | sahne |
| Screensaver | Spořič obrazovky | Screensaver | Képernyővédő | Screensaver | Wygaszacz ekranu | Economizor de ecran | Заставка | Ekran koruyucu |
| Lite mode | Odlehčený režim | Lite mode | Könnyített mód | Mode ringan | Tryb lekki | Mod ușor | Лёгкий режим | Hafif mod |
| Reduce motion | Omezit pohyb | Bawasan ang galaw | Kevesebb mozgás | Kurangi gerakan | Ogranicz animacje | Reducere mișcare | Меньше движения | Hareketi azalt |
| Sounds | Zvuky | Mga tunog | Hangok | Suara | Dźwięki | Sunete | Звуки | Sesler |
| home screen | domovská obrazovka | home screen | kezdőképernyő | layar utama | ekran główny | ecran de pornire | главный экран | ana ekran |
| Hide / Show / Hidden | Skrýt / Zobrazit / Skryto | Itago / Ipakita / Nakatago | Elrejtés / Megjelenítés / Rejtett | Sembunyikan / Tampilkan / Disembunyikan | Ukryj / Pokaż / Ukryte | Ascundeți / Afișați / Ascuns | Скрыть / Показать / Скрыто | Gizle / Göster / Gizli |
| Pin / Unpin / pinned | Připnout / Odepnout / připnuto | I-pin / I-unpin / naka-pin | Kitűzés / Levétel / kitűzve | Sematkan / Lepas sematan / disematkan | Przypnij / Odepnij / przypięte | Fixați / Anulați fixarea / fixat | Закрепить / Открепить / закреплено | Sabitle / Sabitlemeyi kaldır / sabitlenmiş |
| On / Off | Zapnuto / Vypnuto | Naka-on / Naka-off | Be / Ki | Aktif / Nonaktif | Włączone / Wyłączone | Activat / Dezactivat | Включено / Выключено | Açık / Kapalı |
| Refresh / Refresh now | Obnovit / Obnovit nyní | I-refresh / I-refresh ngayon | Frissítés / Frissítés most | Muat ulang / Muat ulang sekarang | Odśwież / Odśwież teraz | Actualizați / Actualizați acum | Обновить данные, for both ("обновить плагин" is a new version of it) | Yenile / Şimdi yenile |
| Set up | Nastavit | I-set up | Beállítás | Siapkan | Skonfiguruj | Configurați | Настроить | Kur (button) / kurulum |
| Pair / pairing code | Spárovat / párovací kód | Ipares / code sa pagpapares | Párosítás / párosítókód | Sambungkan / kode penyambungan | Sparuj / kod parowania | Asociați / cod de asociere | Подключить / код подключения | Eşle / eşleme kodu |
| Remote | Ovladač | Remote | Távirányító | Remote | Pilot | Telecomandă | Пульт | Kumanda |
| Layout | Rozvržení | Layout | Elrendezés | Tata letak | Układ | Aranjare | Расположение | Düzen |
| TV listings | data TV programu | iskedyul ng TV | TV-műsoradatok | jadwal TV | Ramówka | programul TV | Телепрограммы ("доступ к телепрограммам") | TV yayın akışı |
| Notification access | Přístup k oznámením | Access sa notification | Értesítési hozzáférés | Akses notifikasi | Dostęp do powiadomień | Acces la notificări | Доступ к уведомлениям | Bildirim erişimi |
| Usage access | Přístup k údajům o využití | Access sa paggamit | Használati hozzáférés | Akses penggunaan | Dostęp do danych o użytkowaniu | Acces la datele de utilizare | Доступ к истории использования | Kullanım erişimi |
| USB debugging | Ladění přes USB | Pag-debug ng USB | USB-hibakeresés | Proses debug USB | Debugowanie USB | Remedierea erorilor prin USB | Отладка по USB | USB hata ayıklama |
| Developer options | Pro vývojáře | Mga opsyon ng developer | Fejlesztői beállítások | Opsi developer | Opcje programistyczne | Opțiuni pentru dezvoltatori | Для разработчиков (in a sentence: раздел «Для разработчиков») | Geliştirici seçenekleri |
| Updates | Aktualizace | Mga update | Frissítések | Update | Aktualizacje | Actualizări | Обновления | Güncellemeler |
| About Lounge | O aplikaci Lounge | Tungkol sa Lounge | A Lounge névjegye | Tentang Lounge | O aplikacji Lounge | Despre Lounge | О приложении Lounge | Lounge hakkında |
| Support Lounge | Podpořit Lounge | Suportahan ang Lounge | A Lounge támogatása | Dukung Lounge | Wesprzyj Lounge | Sprijiniți Lounge | Поддержать Lounge | Lounge'u destekle |
| Options | Možnosti | Mga opsyon | Lehetőségek | Opsi | Opcje | Opțiuni | Действия | Seçenekler |
| source | zdroj | pinagmulan | forrás | sumber | źródło | sursă | источник | kaynak |
| Open / Watch / Continue | Otevřít / Sledovat / Pokračovat | Buksan / Panoorin / Ituloy | Megnyitás / Megtekintés / Folytatás | Buka / Tonton / Lanjutkan | Otwórz / Oglądaj / Kontynuuj | Deschideți / Vizionați / Continuați | Открыть / Смотреть / Продолжить | Aç / İzle / Devam et |
| Play | Hrát / Přehrát | Laruin / I-play | Indítás / Lejátszás | Main / Putar | Graj / Odtwórz | Jucați / Redați | Играть / Воспроизвести | Oyna / Oynat |
| OK, Back, Home | OK, Zpět, Domů | OK, Bumalik, Home | OK, Vissza, Kezdőlap | OK, Kembali, Home | OK, Wstecz, Home ("przycisk Wstecz", "przycisk Home" in sentences) | OK, Înapoi, Home | OK, Назад, Домой (кнопка «Назад», кнопка «Домой» in sentences) | OK, Geri, Ana ekran |
| Hold OK | Podržte OK | Pindutin nang matagal ang OK | Tartsd lenyomva az OK gombot (short hint: Tartsd nyomva az OK-t) | Tahan OK | Przytrzymaj OK | Țineți apăsat OK | Удерживайте OK | OK tuşunu basılı tutun |
| Season 2, Episode 4 / S2 E4 | Série 2, díl 4 / S2 D4 | Season 2, Episode 4 / S2 E4 | 2. évad, 4. rész / 2. évad 4. rész | Musim 2, Episode 4 / M2 E4 | Sezon 2, odcinek 4 / S2 O4 | Sezonul 2, episodul 4 / S2 E4 | Сезон 2, серия 4 / S2 E4 | Sezon 2, Bölüm 4 / S2 B4 |
| film / series / episode | film / seriál / díl | pelikula / serye / episode | film / sorozat / rész | film / serial / episode | film / serial / odcinek | film / serial / episod | фильм / сериал / серия (of a podcast: выпуск) | film / dizi / bölüm |
| server address | adresa serveru | address ng server | szervercím | alamat server | adres serwera | adresa serverului | адрес сервера | sunucu adresi |
| sign in | přihlásit se | mag-sign in | bejelentkezés (verb: jelentkezz be) | login | zaloguj się (verb: zalogować się; the act: logowanie) | conectați-vă | войти (the act: вход) | oturum aç |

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
back to the TV's own typeface until one is added for it, and a right-to-left language also needs
the layout mirrored and checked.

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
