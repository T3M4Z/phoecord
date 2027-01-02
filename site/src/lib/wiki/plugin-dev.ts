import { DOCS, REPO, type TPage } from "./types.ts";

export const PAGE: TPage = {
  slug: "plugin-dev",
  group: "developers",
  title: ["Writing a plugin", "Как написать плагин", "Eklenti yazmak"],
  lead: [
    "What a plugin for PhoeCord is, what it may do, and how to publish one. The detailed guides are in the repository, in English.",
    "Что такое плагин для PhoeCord, что ему можно и как его опубликовать. Подробные руководства лежат в репозитории, на английском.",
    "PhoeCord eklentisi nedir, neler yapabilir ve nasıl yayımlanır. Ayrıntılı rehberler depoda, İngilizce.",
  ],
  description: [
    "Writing a PhoeCord plugin in JavaScript, Rust or TypeScript: the package, events and verdicts, rights and limits, publishing it, and porting one from Vencord.",
    "Как написать плагин для PhoeCord на JavaScript, Rust или TypeScript: пакет, события и ответы, права и ограничения, публикация и перенос плагина из Vencord.",
    "JavaScript, Rust veya TypeScript ile PhoeCord eklentisi yazmak: paket, olaylar ve kararlar, izinler ve sınırlar, yayımlama ve Vencord'dan taşıma.",
  ],
  sections: [
    { id: "plugin-dev", title: ["The package", "Пакет", "Paket"], blocks: [
        { p: [
          "The simplest plugin is **one plain `.js` file** (since 1.6.4): no Node and no build, a comment at the top names its events and rights. How to write one: [plugins in JavaScript](https://github.com/Nanda070/phoecord/blob/main/docs/plugins/javascript.md) (in English). The rest of this page is about packages in Rust or TypeScript.",
          "Самый простой плагин это **один файл `.js`** (с версии 1.6.4): Node и сборка не нужны, события и права перечислены в комментарии в начале файла. Как его написать: [плагины на JavaScript](https://github.com/Nanda070/phoecord/blob/main/docs/plugins/javascript.md) (на английском). Дальше на этой странице речь о пакетах на Rust или TypeScript.",
          "En basit eklenti **tek bir `.js` dosyasıdır** (1.6.4'ten beri): Node ve derleme gerekmez, olaylar ve izinler dosyanın başındaki yorumda yazar. Nasıl yazılır: [JavaScript ile eklentiler](https://github.com/Nanda070/phoecord/blob/main/docs/plugins/javascript.md) (İngilizce). Bu sayfanın kalanı Rust veya TypeScript paketleri içindir.",
        ] },
        { p: [
          "Such a package is one **WASM component** built against `wit/phoecord.wit` (world `plugin`, package `phoecord:plugin@1.0.0`) plus a `plugin.toml` next to it, in `plugins/<id>/` of the data folder. The Plugin API is **frozen at v1**: a plugin built today keeps loading in every later 1.x.",
          "Такой пакет это один **WASM-компонент**, собранный по `wit/phoecord.wit` (world `plugin`, пакет `phoecord:plugin@1.0.0`), и `plugin.toml` рядом, в `plugins/<id>/` папки данных. Plugin API **заморожен на v1**: плагин, собранный сегодня, продолжит загружаться во всех следующих 1.x.",
          "Böyle bir paket, `wit/phoecord.wit` arayüzüne göre derlenmiş tek bir **WASM bileşeni** (world `plugin`, paket `phoecord:plugin@1.0.0`) ve yanındaki `plugin.toml` dosyasından oluşur; veri klasöründeki `plugins/<id>/` içinde durur. Plugin API **v1'de donduruldu**: bugün derlenen bir eklenti sonraki bütün 1.x sürümlerinde yüklenir.",
        ] },
        { code: [
          "my_plugin/\n├── plugin.toml        # id, api = 1, events, rights, fetch hosts, [[menu]], [[setting]], [[command]]\n├── plugin.wasm        # the component\n└── i18n/              # optional: en, ru, pl, es, tr, id\n    ├── en.ftl\n    └── ru.ftl",
          "my_plugin/\n├── plugin.toml        # id, api = 1, events, rights, fetch hosts, [[menu]], [[setting]], [[command]]\n├── plugin.wasm        # компонент\n└── i18n/              # необязательно: en, ru, pl, es, tr, id\n    ├── en.ftl\n    └── ru.ftl",
          "my_plugin/\n├── plugin.toml        # id, api = 1, events, rights, fetch hosts, [[menu]], [[setting]], [[command]]\n├── plugin.wasm        # bileşen\n└── i18n/              # isteğe bağlı: en, ru, pl, es, tr, id\n    ├── en.ftl\n    └── ru.ftl",
        ] },
        { ul: [
          [
            "The component exports `manifest()`, `wants(kind)` and `on-event(event)`; you answer each event with `Pass`, `Changed`, `Drop` or `Reply`.",
            "Компонент экспортирует `manifest()`, `wants(kind)` и `on-event(event)`; на каждое событие вы отвечаете `Pass`, `Changed`, `Drop` или `Reply`.",
            "Bileşen `manifest()`, `wants(kind)` ve `on-event(event)` işlevlerini dışa aktarır; her olaya `Pass`, `Changed`, `Drop` veya `Reply` ile yanıt verirsin.",
          ],
          [
            "It has no sockets, files or WASI. Everything goes through the `host` interface, and almost every call needs a **right** listed in `plugin.toml`; the time (`now-ms`, since 1.6.4) needs none.",
            "В нём нет сокетов, файлов и WASI. Всё идёт через интерфейс `host`, и почти каждый вызов требует **права** (right), перечисленного в `plugin.toml`; время (`now-ms`, с версии 1.6.4) доступно без права.",
            "Soket, dosya veya WASI yok. Her şey `host` arayüzünden geçer ve neredeyse her çağrı `plugin.toml` dosyasında yazılı bir **izin** ister; saat (`now-ms`, 1.6.4'ten beri) izin istemez.",
          ],
          [
            "The user sees events and rights and approves before install. Ask for the least.",
            "Пользователь видит события и права и подтверждает перед установкой. Просите минимум.",
            "Kullanıcı olayları ve izinleri görür, kurmadan önce onaylar. En azını iste.",
          ],
          [
            "Never log message text or what the user typed; do not log `request_query()`.",
            "Никогда не пишите в лог текст сообщений и то, что набрал пользователь; не логируйте `request_query()`.",
            "Mesaj metnini veya kullanıcının yazdıklarını asla günlüğe yazma; `request_query()` sonucunu da yazma.",
          ],
        ] },
        { table: {
          head: ["", "Rust", "TypeScript"],
          rows: [
            [[
              "Tooling",
              "Инструменты",
              "Araçlar",
            ], [
              "`phoecord-plugin-sdk`, `#[phoecord::plugin]`, target `wasm32-wasip2`",
              "`phoecord-plugin-sdk`, `#[phoecord::plugin]`, цель `wasm32-wasip2`",
              "`phoecord-plugin-sdk`, `#[phoecord::plugin]`, hedef `wasm32-wasip2`",
            ], [
              "componentize-js with `jco`, `tsc`, esbuild",
              "componentize-js с `jco`, `tsc`, esbuild",
              "`jco` ile componentize-js, `tsc`, esbuild",
            ]],
            [[
              "Size",
              "Размер",
              "Boyut",
            ], [
              "tens of kilobytes",
              "десятки килобайт",
              "onlarca kilobayt",
            ], [
              "about 12 MB (a JavaScript engine is inside)",
              "около 12 МБ (внутри движок JavaScript)",
              "yaklaşık 12 MB (içinde bir JavaScript motoru var)",
            ]],
            [[
              "Load time",
              "Время загрузки",
              "Yükleme süresi",
            ], [
              "well under a second",
              "заметно меньше секунды",
              "bir saniyenin çok altında",
            ], [
              "about 17 s per load in a release build",
              "около 17 с на загрузку в релизной сборке",
              "release derlemesinde her yüklemede yaklaşık 17 sn",
            ]],
            [[
              "Template",
              "Шаблон",
              "Şablon",
            ], "[plugin-template](https://github.com/phoecord/plugin-template)", "`examples/hello-plugin-ts`"],
          ],
        } },
        { p: [
          `Develop with \`phoecord dev console\` (live plugin logs, events, verdicts and timings; toggle, reload, replay) and \`phoecord dev watch\` (rebuild on change and hot-reload). Install your build with \`phoecord install\`. Guides: [quick start](${DOCS}/plugins/quick-start.md), [events](${DOCS}/plugins/events.md), [rights](${DOCS}/plugins/rights.md), [publishing](${DOCS}/plugins/publishing.md), [localization](${DOCS}/plugins/localization.md), [themes](${DOCS}/plugins/themes.md).`,
          `Разрабатывайте с \`phoecord dev console\` (живые логи плагинов, события, вердикты и тайминги; включение, перезагрузка, повтор) и \`phoecord dev watch\` (пересборка при изменении и горячая перезагрузка). Ставьте сборку командой \`phoecord install\`. Руководства: [быстрый старт](${DOCS}/plugins/quick-start.md), [события](${DOCS}/plugins/events.md), [права](${DOCS}/plugins/rights.md), [публикация](${DOCS}/plugins/publishing.md), [локализация](${DOCS}/plugins/localization.md), [темы](${DOCS}/plugins/themes.md).`,
          `Geliştirirken \`phoecord dev console\` (canlı eklenti günlükleri, olaylar, kararlar ve süreler; açıp kapatma, yeniden yükleme, tekrar oynatma) ve \`phoecord dev watch\` (değişince yeniden derler ve yükler) kullan. Derlediğini \`phoecord install\` ile kur. Rehberler: [hızlı başlangıç](${DOCS}/plugins/quick-start.md), [olaylar](${DOCS}/plugins/events.md), [izinler](${DOCS}/plugins/rights.md), [yayımlama](${DOCS}/plugins/publishing.md), [yerelleştirme](${DOCS}/plugins/localization.md), [temalar](${DOCS}/plugins/themes.md).`,
        ] },
    ] },
    { id: "events", title: ["Events and verdicts", "События и ответы", "Olaylar ve kararlar"], blocks: [
        { ul: [
          [
            "**REST** request and response events: filter with `\"METHOD route\"` (with a space), for example `\"POST /channels/*/messages\"`.",
            "События **REST** (запрос и ответ): фильтр `\"METHOD route\"` (с пробелом), например `\"POST /channels/*/messages\"`.",
            "**REST** istek ve yanıt olayları: `\"METHOD route\"` ile süz (arada boşluk var), örneğin `\"POST /channels/*/messages\"`.",
          ],
          [
            "**Gateway** dispatches (incoming) and outgoing frames, plus `PHOECORD_LOCAL_DELETE` (your own message deletes, before Discord confirms) and `PHOECORD_TIMER`.",
            "События **Gateway** (входящие) и исходящие кадры, а также `PHOECORD_LOCAL_DELETE` (ваши собственные удаления сообщений, до подтверждения Discord) и `PHOECORD_TIMER`.",
            "**Gateway**'den gelen olaylar ve giden paketler, ayrıca `PHOECORD_LOCAL_DELETE` (Discord onaylamadan önce, kendi sildiğin mesajlar) ve `PHOECORD_TIMER`.",
          ],
          [
            "**UI events**: `ui:menu_action`, `ui:user_menu_action`, `ui:channel_menu_action`, `ui:server_menu_action` when a plugin's `[[menu]]` entry is clicked in Phoenix's context menus; `ui:chat_bar_action`, `ui:server_list_action`, `ui:title_bar_action`, `ui:settings_page_action` and `ui:shortcut_action` for its buttons, settings page and keys; `ui:modal_field`, `ui:modal_action`, `ui:modal_closed` for a window the plugin opened; `ui:slash_command` for its `/phoecord` command. All of them need Discord Phoenix.",
            "**События UI**: `ui:menu_action`, `ui:user_menu_action`, `ui:channel_menu_action`, `ui:server_menu_action` приходят, когда в контекстном меню Phoenix нажат пункт `[[menu]]` плагина; `ui:chat_bar_action`, `ui:server_list_action`, `ui:title_bar_action`, `ui:settings_page_action` и `ui:shortcut_action` приходят от его кнопок, страницы настроек и клавиш; `ui:modal_field`, `ui:modal_action`, `ui:modal_closed` приходят от окна, которое открыл плагин; `ui:slash_command` приходит от его команды `/phoecord`. Все они требуют Discord Phoenix.",
            "**Arayüz olayları**: Phoenix'in sağ tık menülerinde bir eklentinin `[[menu]]` girdisine tıklanınca `ui:menu_action`, `ui:user_menu_action`, `ui:channel_menu_action`, `ui:server_menu_action`; düğmeleri, ayar sayfası ve tuşları için `ui:chat_bar_action`, `ui:server_list_action`, `ui:title_bar_action`, `ui:settings_page_action` ve `ui:shortcut_action`; eklentinin açtığı pencere için `ui:modal_field`, `ui:modal_action`, `ui:modal_closed`; `/phoecord` komutu için `ui:slash_command`. Hepsi Discord Phoenix gerektirir.",
          ],
          [
            "Messages sent or edited with files (`multipart/form-data`) reach plugins with `payload_json` as the body.",
            "Сообщения, отправленные или изменённые с файлами (`multipart/form-data`), доходят до плагинов с `payload_json` в качестве тела.",
            "Dosyayla gönderilen veya düzenlenen mesajlar (`multipart/form-data`) eklentilere gövdesi `payload_json` olarak ulaşır.",
          ],
        ] },
        { table: {
          head: [[
            "Verdict",
            "Вердикт",
            "Karar",
          ], [
            "Effect",
            "Действие",
            "Etkisi",
          ]],
          rows: [
            ["`Pass`", [
              "Leave it as it is",
              "Оставить как есть",
              "Olduğu gibi bırakır",
            ]],
            ["`Changed`", [
              "Replace the body or payload with yours",
              "Заменить тело или данные своими",
              "Gövdeyi veya veriyi seninkiyle değiştirir",
            ]],
            ["`Drop`", [
              "Do not forward it",
              "Не пересылать",
              "İletmez",
            ]],
            ["`Reply`", [
              "Answer locally without reaching Discord (for example a `/phoecord` command)",
              "Ответить локально, не доходя до Discord (например, команда `/phoecord`)",
              "Discord'a ulaşmadan yerel olarak yanıtlar (örneğin bir `/phoecord` komutu)",
            ]],
          ],
        } },
        { p: [
          `What each event carries and which verdicts it honours: [events.md](${DOCS}/plugins/events.md).`,
          `Что несёт каждое событие и какие вердикты оно принимает: [events.md](${DOCS}/plugins/events.md).`,
          `Her olayın ne taşıdığı ve hangi kararlara uyduğu: [events.md](${DOCS}/plugins/events.md).`,
        ] },
    ] },
    { id: "rights", title: ["Rights and limits", "Права и ограничения", "İzinler ve sınırlar"], blocks: [
        { p: [
          "Rights are listed in `plugin.toml`, and none is given by default. A call without its right returns an error to the plugin. The user sees them before installing.",
          "Права перечисляются в `plugin.toml`, по умолчанию не даётся ни одного. Вызов без нужного права возвращает плагину ошибку. Пользователь видит их до установки.",
          "İzinler `plugin.toml` dosyasında listelenir, varsayılan olarak hiçbiri verilmez. İzni olmayan bir çağrı eklentiye hata döndürür. Kullanıcı bunları kurmadan önce görür.",
        ] },
        { table: { head: [["Right", "Право", "İzin"], ["What it allows", "Что разрешает", "Neye izin verir"]], rows: [
          ["`kv`", ["Remember its own settings and data", "Помнить свои настройки и данные", "Kendi ayarlarını ve verilerini hatırlamak"]],
          ["`notify`", ["Show system notifications", "Показывать системные уведомления", "Sistem bildirimi göstermek"]],
          ["`emit_send`", ["Send live events as the user, such as a status", "Отправлять живые события от имени пользователя, например статус", "Kullanıcı adına canlı olay göndermek, örneğin durum"]],
          ["`emit_dispatch`", ["Show events only this Discord sees, such as an answer to a command", "Показывать события, которые видит только этот Discord, например ответ на команду", "Yalnızca bu Discord'un gördüğü olaylar göstermek, örneğin bir komutun yanıtı"]],
          ["`guilds`", ["Read a server's emoji and which server a channel is in", "Читать эмодзи сервера и к какому серверу относится канал", "Bir sunucunun emojilerini ve kanalın hangi sunucuda olduğunu okumak"]],
          ["`fetch`", ["Connect to the sites named in `fetch`, over `https`", "Соединяться с сайтами из списка `fetch` по `https`", "`fetch` listesindeki sitelere `https` ile bağlanmak"]],
          ["`rest`", ["Call Discord's API as the user", "Вызывать API Discord от имени пользователя", "Discord API'sini kullanıcı adına çağırmak"]],
          ["`plugins`", ["See and switch the user's other plugins", "Видеть и переключать другие плагины пользователя", "Kullanıcının diğer eklentilerini görmek ve açıp kapatmak"]],
          ["`data`", ["Add lines to a file in its own folder", "Дописывать строки в файл в своей папке", "Kendi klasöründeki bir dosyaya satır eklemek"]],
          ["`overlay`", ["Read where the mouse is over Discord and draw small pictures there (Windows)", "Видеть, где мышь над Discord, и рисовать там маленькие картинки (Windows)", "Farenin Discord üzerinde nerede olduğunu görmek ve oraya küçük resimler çizmek (Windows)"]],
          ["`ui`", ["Show windows, cards and a settings page in Discord", "Показывать окна, карточки и страницу настроек в Discord", "Discord'da pencere, kart ve ayar sayfası göstermek"]],
        ] } },
        { p: [
          `Settings, timers, the log and translations need no right. More: [rights.md](${DOCS}/plugins/rights.md).`,
          `Для настроек, таймеров, лога и переводов права не нужны. Подробнее: [rights.md](${DOCS}/plugins/rights.md).`,
          `Ayarlar, zamanlayıcılar, günlük ve çeviriler izin istemez. Daha fazlası: [rights.md](${DOCS}/plugins/rights.md).`,
        ] },
        { p: [
          "A plugin can also hide parts of Discord while it is on. It only names them, with no code and no right: `hide = [\"gift\", \"apps\"]` in `plugin.toml`, or `@hide gift, apps` in a `.js` file. The install window says what is hidden, and an update that hides more asks first.",
          "Плагин может и прятать части Discord, пока он включён. Он только называет их, без кода и без права: `hide = [\"gift\", \"apps\"]` в `plugin.toml` или `@hide gift, apps` в файле `.js`. Окно установки говорит, что будет скрыто, а обновление, которое скрывает больше, сначала спрашивает.",
          "Bir eklenti, açıkken Discord'un bazı parçalarını da gizleyebilir. Yalnızca adlarını yazar, kod ve izin gerekmez: `plugin.toml` dosyasında `hide = [\"gift\", \"apps\"]` veya `.js` dosyasında `@hide gift, apps`. Kurulum penceresi neyin gizleneceğini söyler; daha fazlasını gizleyen bir güncelleme önce sorar.",
        ] },
        { table: { head: [["Name", "Имя", "Ad"], ["What it hides", "Что скрывает", "Neyi gizler"]], rows: [
          ["`gift`", ["The Nitro gift button at the message box", "Кнопку подарка Nitro у поля сообщения", "Mesaj kutusundaki Nitro hediye düğmesini"]],
          ["`gif`", ["The GIF button", "Кнопку GIF", "GIF düğmesini"]],
          ["`stickers`", ["The sticker button", "Кнопку стикеров", "Çıkartma düğmesini"]],
          ["`emoji`", ["The emoji button", "Кнопку эмодзи", "Emoji düğmesini"]],
          ["`apps`", ["The apps button", "Кнопку приложений", "Uygulamalar düğmesini"]],
        ] } },
        { p: [
          "It is made for Windows, Linux and macOS on Apple Silicon; so far it was seen working on Windows, not tried on Linux and Mac yet. Where it can not, the plugin runs and the log says so. A name your user's PhoeCord does not know is left out and the rest runs. PhoeCord 1.6.11 and earlier do not install a plugin with `hide`.",
          "Сделано для Windows, Linux и macOS на Apple Silicon; пока это видели в работе только на Windows, на Linux и Mac ещё не проверяли. Где не получается, плагин всё равно работает, а в лог пишется об этом. Имя, которого не знает PhoeCord пользователя, пропускается, остальное работает. PhoeCord 1.6.11 и старше плагин с `hide` не установит.",
          "Windows, Linux ve Apple Silicon üzerinde macOS için yapıldı; şimdilik çalıştığı Windows'ta görüldü, Linux ve Mac'te henüz denenmedi. Yapılamadığı yerde eklenti yine çalışır ve bu günlüğe yazılır. Kullanıcının PhoeCord'unun bilmediği bir ad atlanır, gerisi çalışır. PhoeCord 1.6.11 ve öncesi `hide` içeren bir eklentiyi kurmaz.",
        ] },
        { ul: [
          [
            "Time: 50 ms soft limit with strikes, 1 s hard limit per event. A plugin that hits its limit or panics is disabled and the log names it.",
            "Время: мягкий лимит 50 мс со штрафными баллами, жёсткий 1 с на событие. Плагин, который выбил лимит или упал, отключается, а лог называет его.",
            "Süre: olay başına 50 ms yumuşak sınır (aşanlara uyarı sayılır) ve 1 sn kesin sınır. Sınırına takılan veya panic veren eklenti kapatılır, adı günlüğe yazılır.",
          ],
          [
            "Memory: 32 MiB.",
            "Память: 32 МиБ.",
            "Bellek: 32 MiB.",
          ],
          [
            "Outside fetches go only to hosts in the plugin's `fetch` list; the user's session is never attached.",
            "Внешние запросы идут только на хосты из списка `fetch` плагина; сессия пользователя никогда не прикладывается.",
            "Dış istekler yalnızca eklentinin `fetch` listesindeki sunuculara gider; kullanıcının oturumu asla eklenmez.",
          ],
          [
            "`rest` and `emit_send` act as the user: say so in your description if it could get an account flagged.",
            "`rest` и `emit_send` действуют от имени пользователя: укажите это в описании, если из-за них аккаунт могут пометить.",
            "`rest` ve `emit_send` kullanıcı adına işlem yapar: bir hesabın işaretlenmesine yol açabilecekse bunu açıklamanda yaz.",
          ],
        ] },
    ] },
    { id: "ui", title: ["Windows, pages and commands", "Окна, страницы и команды", "Pencereler, sayfalar ve komutlar"], blocks: [
        { p: [
          "Since the version after 1.6.24 a package can show UI of its own. A plugin that uses it does not load in an older PhoeCord. It works on Windows x64, Linux x64 and macOS on Apple Silicon.",
          "С версии после 1.6.24 пакет может показывать свой интерфейс. Плагин с ним не загрузится в более старом PhoeCord. Работает на Windows x64, Linux x64 и macOS на Apple Silicon.",
          "1.6.24'ten sonraki sürümden itibaren bir paket kendi arayüzünü gösterebilir. Bunu kullanan eklenti daha eski PhoeCord'da yüklenmez. Windows x64, Linux x64 ve Apple Silicon macOS'ta çalışır.",
        ] },
        { ul: [
          [
            "**Windows and cards**: `open-modal` with text, fields, buttons, lists, dropdowns and pictures; `close-modal` closes one. Needs the `ui` right. A card in the corner serves as a notice.",
            "**Окна и карточки**: `open-modal` с текстом, полями ввода, кнопками, списками, выпадающими списками и картинками; `close-modal` закрывает. Нужно право `ui`. Карточка в углу служит уведомлением.",
            "**Pencereler ve kartlar**: metin, giriş alanı, düğme, liste, açılır liste ve resimlerle `open-modal`; `close-modal` kapatır. `ui` izni gerekir. Köşedeki kart bildirim olarak kullanılır.",
          ],
          [
            "**A settings page**: a `[[menu]]` with `kind = \"settings_page\"` adds your page to PhoeCord's section of Discord's settings. One page a plugin, six plugins' pages at most.",
            "**Страница настроек**: `[[menu]]` с `kind = \"settings_page\"` добавляет вашу страницу в раздел PhoeCord в настройках Discord. Одна страница на плагин, не больше шести плагинов.",
            "**Ayar sayfası**: `kind = \"settings_page\"` olan bir `[[menu]]`, Discord ayarlarındaki PhoeCord bölümüne sayfanı ekler. Eklenti başına bir sayfa, en fazla altı eklenti.",
          ],
          [
            "**A command**: `[[command]]` adds `/phoecord <name>` with options; you get `ui:slash_command` and answer with `command-reply`, which only the user sees. No right needed, and nothing reaches Discord.",
            "**Команда**: `[[command]]` добавляет `/phoecord <name>` с параметрами; вы получаете `ui:slash_command` и отвечаете через `command-reply`, ответ видит только пользователь. Право не нужно, в Discord ничего не уходит.",
            "**Komut**: `[[command]]`, seçenekli `/phoecord <name>` ekler; `ui:slash_command` alırsın ve yalnızca kullanıcının gördüğü `command-reply` ile yanıtlarsın. İzin gerekmez, Discord'a hiçbir şey gitmez.",
          ],
          [
            "A window that covers Discord opens only from something the user did, and carries the plugin's name.",
            "Окно поверх Discord открывается только после действия пользователя и подписано именем плагина.",
            "Discord'u kaplayan pencere yalnızca kullanıcının yaptığı bir şeyden sonra açılır ve eklentinin adını taşır.",
          ],
        ] },
        { p: [
          `The full format and limits: [ui.md](${DOCS}/plugins/ui.md) (in English).`,
          `Полный формат и ограничения: [ui.md](${DOCS}/plugins/ui.md) (на английском).`,
          `Tam biçim ve sınırlar: [ui.md](${DOCS}/plugins/ui.md) (İngilizce).`,
        ] },
    ] },
    { id: "publishing", title: ["Publishing", "Публикация", "Yayımlamak"], blocks: [
        { ul: [
          [
            "Lay the package out as above, fill in `plugin.toml`, and version it with SemVer. v1 freeze means additive changes only.",
            "Разложите пакет как показано выше, заполните `plugin.toml` и версионируйте по SemVer. Заморозка v1 означает только добавляющие изменения.",
            "Paketi yukarıdaki düzende hazırla, `plugin.toml` dosyasını doldur ve sürümünü SemVer ile numarala. v1'in dondurulması yalnızca ekleme yapılabileceği anlamına gelir.",
          ],
          [
            "Describe settings with `[[setting]]` (kinds: bool, number, text, choice, list) so the plugin's window in PhoeCord can draw them; label menu entries and settings in `i18n/<lang>.ftl`.",
            "Описывайте настройки через `[[setting]]` (виды: bool, number, text, choice, list), чтобы окно плагина в PhoeCord могло их нарисовать; подписи пунктов меню и настроек кладите в `i18n/<lang>.ftl`.",
            "PhoeCord'daki eklenti penceresi çizebilsin diye ayarları `[[setting]]` ile tanımla (türler: bool, number, text, choice, list); menü girdilerinin ve ayarların adlarını `i18n/<lang>.ftl` dosyasına yaz.",
          ],
          [
            "Users install with `phoecord install <id>` (catalog) or `phoecord install <https://...zip>`; `phoecord catalog` lists what is available, `phoecord update` updates.",
            "Пользователи ставят командой `phoecord install <id>` (каталог) или `phoecord install <https://...zip>`; `phoecord catalog` показывает доступное, `phoecord update` обновляет.",
            "Kullanıcılar `phoecord install <id>` (katalog) veya `phoecord install <https://...zip>` ile kurar; `phoecord catalog` neler olduğunu listeler, `phoecord update` günceller.",
          ],
          [
            "Community catalog: [phoecord-plugins](https://github.com/phoecord/phoecord-plugins). How to get in: [sharing a plugin](/guides/share-a-plugin).",
            "Каталог сообщества: [phoecord-plugins](https://github.com/phoecord/phoecord-plugins). Как туда попасть: [как поделиться плагином](/guides/share-a-plugin).",
            "Topluluk kataloğu: [phoecord-plugins](https://github.com/phoecord/phoecord-plugins). Nasıl girilir: [eklenti paylaşmak](/guides/share-a-plugin).",
          ],
          [
            "Licence: your plugin may be any licence; the SDK, `wit/` and templates are MIT.",
            "Лицензия: ваш плагин может быть под любой лицензией; SDK, `wit/` и шаблоны под MIT.",
            "Lisans: eklentinin lisansı istediğin gibi olabilir; SDK, `wit/` ve şablonlar MIT.",
          ],
        ] },
    ] },
    { id: "porting", title: ["Porting a Vencord plugin", "Перенос плагина Vencord", "Vencord eklentisi taşımak"], blocks: [
        { p: [
          `To build a plugin into PhoeCord itself as a native Rust plugin (\`crates/phoecord-plugins/\`), follow [PORTING_PLUGINS.md](${DOCS}/PORTING_PLUGINS.md). Both projects are GPL-3.0-or-later, so Vencord code may be adapted with attribution. Every plugin is mapped in [PLUGINS.md](${DOCS}/PLUGINS.md): name, layer (network, UI, theme), the release it came with and its status.`,
          `Чтобы встроить плагин в сам PhoeCord как нативный на Rust (\`crates/phoecord-plugins/\`), следуйте [PORTING_PLUGINS.md](${DOCS}/PORTING_PLUGINS.md). Оба проекта под GPL-3.0-or-later, поэтому код Vencord можно адаптировать с указанием авторства. Каждый плагин сопоставлен в [PLUGINS.md](${DOCS}/PLUGINS.md): название, слой (сеть, UI, тема), релиз, с которым он вышел, и статус.`,
          `Bir eklentiyi PhoeCord'un kendisine yerleşik bir Rust eklentisi olarak eklemek için (\`crates/phoecord-plugins/\`) [PORTING_PLUGINS.md](${DOCS}/PORTING_PLUGINS.md) dosyasını izle. İki proje de GPL-3.0-or-later, yani Vencord kodu kaynağı belirtilerek uyarlanabilir. Bütün eklentiler [PLUGINS.md](${DOCS}/PLUGINS.md) dosyasında tek tek yazılı: adı, katmanı (ağ, arayüz, tema), geldiği sürüm ve durumu.`,
        ] },
    ] },
  ],
};
