import type { TPage } from "./types.ts";

export const PAGE: TPage = {
  slug: "android",
  group: "use",
  title: ["PhoeCord on Android", "PhoeCord на Android", "Android'de PhoeCord"],
  short: ["Android", "Android", "Android"],
  lead: [
    "A beta. Where PhoeCord is inside Discord on a phone, how to switch its plugins, and what happens after crashes.",
    "Бета. Где PhoeCord в Discord на телефоне, как переключать плагины и что происходит после падений.",
    "Beta. PhoeCord telefondaki Discord'un neresinde, eklentiler nasıl açılıp kapanır ve çökmelerden sonra ne olur.",
  ],
  description: [
    "Using PhoeCord in Discord Phoenix on Android: the PhoeCord row in Settings, a plugin's own page, the chat commands, and the list of plugins.",
    "PhoeCord в Discord Phoenix на Android: строка PhoeCord в настройках, страница плагина, команды в чате и список плагинов.",
    "Android'de Discord Phoenix içinde PhoeCord: Ayarlar'daki PhoeCord satırı, eklenti sayfası, sohbet komutları ve eklenti listesi.",
  ],
  sections: [
    {
      id: "android-settings",
      title: ["The PhoeCord row in Settings", "Строка PhoeCord в настройках", "Ayarlar'daki PhoeCord satırı"],
      blocks: [
        { note: [
          "**Android support is in beta.** Much of PhoeCord on a computer is not there. It was tried with Discord in English only.",
          "**Поддержка Android в бете.** Многого из того, что есть на компьютере, здесь нет. Проверяли только с Discord на английском.",
          "**Android desteği beta aşamasında.** Bilgisayardaki PhoeCord'un çoğu burada yok. Yalnızca İngilizce Discord ile denendi.",
        ] },
        { note: [
          "PhoeCord works only in Phoenix, Discord's new client, and for now Phoenix on a phone needs an account with Nitro. Check this [before you install](/guides/phoecord-android). I am working on Phoenix without Nitro, there is no date yet.",
          "PhoeCord работает только в Phoenix, новом клиенте Discord, а Phoenix на телефоне пока требует аккаунт с Nitro. Проверьте это [до установки](/ru/guides/phoecord-android). Я работаю над тем, чтобы Phoenix работал без Nitro, срока пока нет.",
          "PhoeCord yalnızca Discord'un yeni istemcisi Phoenix içinde çalışır ve telefonda Phoenix için şimdilik Nitro'lu bir hesap gerekiyor. Bunu [kurmadan önce](/guides/phoecord-android) kontrol et. Phoenix'in Nitro olmadan çalışması üzerinde çalışıyorum, henüz bir tarih yok.",
        ] },
        { p: [
          "First install PhoeCord, on the phone itself or from a computer: [the guide](/guides/phoecord-android). Then open Discord's settings on the phone. **PhoeCord** is a row at the top, under the search box.",
          "Сначала поставьте PhoeCord, прямо на телефоне или с компьютера: [инструкция](/guides/phoecord-android). Потом откройте настройки Discord на телефоне. Строка **PhoeCord** находится вверху, под поиском.",
          "Önce PhoeCord'u telefonun kendisinde ya da bilgisayardan kur: [rehber](/guides/phoecord-android). Sonra telefonda Discord'un ayarlarını aç. **PhoeCord** satırı üstte, arama kutusunun altındadır.",
        ] },
        { p: [
          "Its page lists the plugins with a switch for each. A switch takes effect at once and is kept after a restart. NoTrack, MessageLogger, PhoeCord's badges (GlobalBadges) and, since 1.6.13, FixCodeblockGap and ValidReply are on from the start. The page, the plugins' message menu entries and notifications and the `/phoecord` answers follow the phone's language: English, Russian, Polish, Spanish, Turkish or Indonesian, else English. `language` in `config.toml` wins over it.",
          "На её странице список плагинов, у каждого свой переключатель. Переключатель действует сразу и запоминается после перезапуска. NoTrack, MessageLogger, значки PhoeCord (GlobalBadges) и, с 1.6.13, FixCodeblockGap и ValidReply включены с самого начала. Страница, пункты плагинов в меню сообщения, их уведомления и ответы `/phoecord` идут на языке телефона: английский, русский, польский, испанский, турецкий или индонезийский, иначе английский. `language` в `config.toml` важнее.",
          "Sayfasında eklentiler listelenir, her birinin bir anahtarı vardır. Anahtar hemen etki eder ve yeniden başlatmadan sonra da öyle kalır. NoTrack, MessageLogger, PhoeCord rozetleri (GlobalBadges) ve 1.6.13'ten beri FixCodeblockGap ile ValidReply baştan açıktır. Sayfa, eklentilerin mesaj menüsündeki öğeleri ve bildirimleri ile `/phoecord` yanıtları telefonun dilindedir: İngilizce, Rusça, Lehçe, İspanyolca, Türkçe veya Endonezce, yoksa İngilizce. `config.toml` içindeki `language` bundan önce gelir.",
        ] },
        { p: [
          "If the row is missing, the chat commands below still work.",
          "Если строки нет, команды в чате всё равно работают.",
          "Satır görünmüyorsa aşağıdaki sohbet komutları yine de çalışır.",
        ] },
      ],
    },
    {
      id: "android-root",
      title: ["On a rooted phone", "На телефоне с root", "Root'lu telefonda"],
      blocks: [
        { note: [
          "**New and not tried on a phone yet.** If Discord does not start with it, turn the module off in your root manager and restart the phone.",
          "**Новое и на телефоне ещё не проверено.** Если Discord с ним не запускается, выключите модуль в менеджере root и перезагрузите телефон.",
          "**Yeni ve henüz bir telefonda denenmedi.** Discord onunla açılmazsa modülü root yöneticinde kapat ve telefonu yeniden başlat.",
        ] },
        { p: [
          "On a rooted phone PhoeCord needs no patched APK. A module loads it into Discord as Discord starts, so the app from the Play Store stays, with your sign-in and notifications. The module does nothing in any other app. Like the patched app, it works only where Discord's new client, Phoenix, runs.",
          "На телефоне с root патченый APK не нужен. Модуль подгружает PhoeCord в Discord при запуске, так что приложение из Play Store остаётся как было, со входом и уведомлениями. В других приложениях модуль ничего не делает. Как и патченое приложение, он работает только там, где запускается новый клиент Discord, Phoenix.",
          "Root'lu telefonda yamalı APK gerekmez. Bir modül PhoeCord'u Discord açılırken içine yükler; Play Store'daki uygulama, girişin ve bildirimlerinle birlikte olduğu gibi kalır. Modül başka hiçbir uygulamada bir şey yapmaz. Yamalı uygulama gibi yalnızca Discord'un yeni istemcisi Phoenix'in çalıştığı yerde işe yarar.",
        ] },
        { p: [
          "Take one of the two files from the [latest release](https://github.com/Nanda070/phoecord/releases/latest), not both. Do not use it together with the patched Discord installed in place of the normal one.",
          "Возьмите один из двух файлов из [последнего релиза](https://github.com/Nanda070/phoecord/releases/latest), не оба. Не ставьте вместе с патченым Discord, установленным вместо обычного.",
          "[Son sürümden](https://github.com/Nanda070/phoecord/releases/latest) iki dosyadan birini al, ikisini birden değil. Normal Discord'un yerine kurulmuş yamalı Discord ile birlikte kullanma.",
        ] },
        { ol: [
          [
            "Magisk, KernelSU or APatch: in the manager open Modules, choose to install from storage and pick `phoecord-zygisk-<version>.zip`. Magisk needs Zygisk on in its settings; KernelSU and APatch need a Zygisk module such as ZygiskNext first. If Magisk's DenyList is on, Discord must not be in it.",
            "Magisk, KernelSU или APatch: в менеджере откройте «Модули», выберите установку из файла и укажите `phoecord-zygisk-<version>.zip`. В Magisk включите Zygisk в настройках; KernelSU и APatch сначала нужен модуль Zygisk, например ZygiskNext. Если в Magisk включён DenyList, Discord в нём быть не должно.",
            "Magisk, KernelSU veya APatch: yöneticide Modüller'i aç, depolamadan kurmayı seç ve `phoecord-zygisk-<version>.zip` dosyasını seç. Magisk'te ayarlardan Zygisk açık olmalı; KernelSU ve APatch için önce ZygiskNext gibi bir Zygisk modülü gerekir. Magisk'in DenyList'i açıksa Discord listede olmamalı.",
          ],
          [
            "Or LSPosed: install `phoecord-lsposed-<version>.apk` as an app, enable the module in LSPosed and tick Discord. To update it, uninstall the old one first: each build is signed with its own key.",
            "Или LSPosed: установите `phoecord-lsposed-<version>.apk` как приложение, включите модуль в LSPosed и отметьте Discord. Чтобы обновить, сначала удалите старый: каждая сборка подписана своим ключом.",
            "Ya da LSPosed: `phoecord-lsposed-<version>.apk` dosyasını uygulama olarak kur, modülü LSPosed'da etkinleştir ve Discord'u işaretle. Güncellemek için önce eskisini kaldır: her derleme kendi anahtarıyla imzalanır.",
          ],
          [
            "Restart the phone and open Discord. A **PhoeCord** row appears in Discord's settings.",
            "Перезагрузите телефон и откройте Discord. В настройках Discord появится строка **PhoeCord**.",
            "Telefonu yeniden başlat ve Discord'u aç. Discord ayarlarında **PhoeCord** satırı görünür.",
          ],
        ] },
      ],
    },
    {
      id: "android-font",
      title: ["A font of your own", "Свой шрифт", "Kendi yazı tipin"],
      blocks: [
        { p: [
          "Discord's text on the phone can be drawn with your font. The font goes into the APK while it is made: choose a `.ttf` or `.otf` file in the **A font of your own** part of [phoecord.dev/android](/android), or with **Choose a font** on the Android page of the PhoeCord app on a PC. A second file for bold text is optional.",
          "Текст Discord на телефоне можно рисовать своим шрифтом. Шрифт кладётся в APK при сборке: выберите файл `.ttf` или `.otf` в разделе **Свой шрифт** на [phoecord.dev/android](/ru/android) или кнопкой **Выбрать шрифт** на странице Android в приложении PhoeCord на компьютере. Второй файл для жирного текста по желанию.",
          "Telefonda Discord'un metni senin yazı tipinle çizilebilir. Yazı tipi APK hazırlanırken içine konur: [phoecord.dev/android](/tr/android) sayfasının **Kendi yazı tipin** bölümünde ya da bilgisayardaki PhoeCord uygulamasının Android sayfasında **Yazı tipi seç** ile bir `.ttf` veya `.otf` dosyası seç. Kalın metin için ikinci dosya isteğe bağlıdır.",
        ] },
        { p: [
          "If the file is not a font, it is refused. If Discord's text fonts are not found in the APK, it keeps its own. To go back, make the APK again without a font. The module for rooted phones does not change the font. Not tried on a phone yet.",
          "Если файл не шрифт, он не принимается. Если текстовые шрифты Discord в APK не найдены, остаётся его шрифт. Чтобы вернуть всё как было, соберите APK ещё раз без шрифта. Модуль для телефонов с root шрифт не меняет. На телефоне ещё не проверено.",
          "Dosya bir yazı tipi değilse kabul edilmez. APK'de Discord'un metin yazı tipleri bulunmazsa Discord kendi yazı tipini korur. Geri dönmek için APK'yi yazı tipi olmadan yeniden hazırla. Root'lu telefonlar için modül yazı tipini değiştirmez. Henüz bir telefonda denenmedi.",
        ] },
      ],
    },
    {
      id: "android-plugin-page",
      title: ["A plugin's own page", "Страница плагина", "Eklentinin kendi sayfası"],
      blocks: [
        { p: [
          "A plugin with settings has an arrow in its row. Press the name to open its page, press the switch to switch it. The page has switches, choices and numbers with a button for less and one for more.",
          "У плагина с настройками в строке есть стрелка. Нажмите на название, чтобы открыть его страницу, а на переключатель, чтобы включить или выключить. На странице есть переключатели, выбор из вариантов и числа с кнопками «меньше» и «больше».",
          "Ayarı olan eklentinin satırında bir ok vardır. Sayfasını açmak için adına, açıp kapatmak için anahtarına dokun. Sayfada anahtarlar, seçenekler ve azaltma ile artırma düğmeli sayılar bulunur.",
        ] },
        { p: [
          "Texts and lists, such as ignored users or your own rules, are only shown: they cannot be changed on this page yet. Keywords for BlockKeywords and KeywordNotify are kept with chat commands, below.",
          "Тексты и списки, например игнорируемые пользователи или свои правила, только показываются: на этой странице их пока нельзя изменить. Ключевые слова для BlockKeywords и KeywordNotify задаются командами в чате, они ниже.",
          "Yok sayılan kullanıcılar veya kendi kuralların gibi metinler ve listeler yalnızca gösterilir: bu sayfada henüz değiştirilemez. BlockKeywords ve KeywordNotify için anahtar kelimeler aşağıdaki sohbet komutlarıyla tutulur.",
        ] },
      ],
    },
    {
      id: "android-commands",
      title: ["Commands in a chat", "Команды в чате", "Sohbetteki komutlar"],
      blocks: [
        { p: [
          "Type `/` in any chat. Only you see the answers.",
          "Наберите `/` в любом чате. Ответы видите только вы.",
          "Herhangi bir sohbete `/` yaz. Yanıtları yalnızca sen görürsün.",
        ] },
        { table: {
          head: [["Command", "Команда", "Komut"], ["What it does", "Что делает", "Ne yapar"]],
          rows: [
            ["`/phoecord plugins`", ["Lists the plugins and which are on", "Показывает плагины и какие из них включены", "Eklentileri ve hangilerinin açık olduğunu listeler"]],
            ["`/phoecord toggle`", ["Switches one plugin on or off", "Включает или выключает один плагин", "Bir eklentiyi açar veya kapatır"]],
            ["`/phoecord gifname`", ["Keeps the list of names for GifNames", "Хранит список имён для GifNames", "GifNames'in ad listesini tutar"]],
            ["`/phoecord blockword`", ["Keeps the words of BlockKeywords", "Хранит слова для BlockKeywords", "BlockKeywords'ün kelimelerini tutar"]],
            ["`/phoecord keyword`", ["Keeps the keywords and servers of KeywordNotify", "Хранит слова и серверы для KeywordNotify", "KeywordNotify'ın kelimelerini ve sunucularını tutar"]],
            ["`/phoecord clienttheme`", ["Sets the colour of ClientTheme", "Задаёт цвет ClientTheme", "ClientTheme'in rengini ayarlar"]],
            ["`/phoecord silent`", ["Sends your next message without a notification (SilentMessageToggle)", "Отправляет следующее сообщение без уведомления (SilentMessageToggle)", "Sonraki mesajını bildirim olmadan gönderir (SilentMessageToggle)"]],
            ["`/phoecord keywords`", ["Lists what KeywordNotify has found", "Показывает, что нашёл KeywordNotify", "KeywordNotify'ın bulduklarını listeler"]],
          ],
        } },
        { p: [
          "Some plugins bring commands of their own, such as `/phoecord tags`.",
          "Некоторые плагины добавляют свои команды, например `/phoecord tags`.",
          "Bazı eklentiler kendi komutlarını getirir, örneğin `/phoecord tags`.",
        ] },
        { p: [
          "HideComposerButtons, NoBlockedMessages, NewGuildSettings and RelationshipNotifier start to work after Discord is closed and opened again.",
          "HideComposerButtons, NoBlockedMessages, NewGuildSettings и RelationshipNotifier начинают работать после того, как Discord закрыли и открыли снова.",
          "HideComposerButtons, NoBlockedMessages, NewGuildSettings ve RelationshipNotifier, Discord kapatılıp yeniden açılınca çalışmaya başlar.",
        ] },
      ],
    },
    {
      id: "android-look",
      title: ["Colours, menus and buttons", "Цвета, меню и кнопки", "Renkler, menüler ve düğmeler"],
      blocks: [
        { ul: [
          [
            "**ClientTheme** colours Discord's Dark theme: a colour you choose or the colours of seven PhoeCord themes. Pick it on its page, or type `/phoecord clienttheme color:1b2a4a`. Then close Discord and open it again. It is off at first. Discord's Light, Ash and Onyx themes have not been tried.",
            "**ClientTheme** красит тёмную тему Discord: в любой ваш цвет или в цвета семи тем PhoeCord. Выберите на его странице или наберите `/phoecord clienttheme color:1b2a4a`. Затем закройте Discord и откройте снова. Сначала он выключен. Темы Discord Light, Ash и Onyx не пробовали.",
            "**ClientTheme**, Discord'un Koyu temasını boyar: seçtiğin bir renge ya da yedi PhoeCord temasının renklerine. Kendi sayfasından seç ya da `/phoecord clienttheme color:1b2a4a` yaz. Sonra Discord'u kapatıp yeniden aç. Başta kapalıdır. Discord'un Light, Ash ve Onyx temaları denenmedi.",
          ],
          [
            "**The menu of a message** (hold it) gets entries from plugins: MessageLogger removes a deleted message or clears an edited message's history, and Translate and ViewRaw answer with a message only you see. After scrolling far up a chat, these entries can be missing until the chat gets a new message or Discord is restarted.",
            "**В меню сообщения** (удерживайте его) появляются пункты плагинов: MessageLogger убирает удалённое сообщение или очищает историю изменённого, а Translate и ViewRaw отвечают сообщением, которое видите только вы. Если пролистать чат далеко вверх, этих пунктов может не быть, пока в чат не придёт новое сообщение или Discord не перезапустят.",
            "**Bir mesajın menüsüne** (üzerine basılı tut) eklentilerin seçenekleri gelir: MessageLogger silinmiş bir mesajı kaldırır veya düzenlenmiş bir mesajın geçmişini temizler; Translate ve ViewRaw yalnızca senin gördüğün bir mesajla yanıt verir. Bir sohbette çok yukarı kaydırdıktan sonra bu seçenekler, sohbete yeni bir mesaj gelene veya Discord yeniden başlatılana kadar görünmeyebilir.",
          ],
          [
            "**HideComposerButtons** and **HideNitroClutter** leave out buttons beside the message box and Nitro rows in Discord's settings. Both are off at first.",
            "**HideComposerButtons** и **HideNitroClutter** убирают кнопки рядом с полем сообщения и строки про Nitro в настройках Discord. Сначала оба выключены.",
            "**HideComposerButtons** ve **HideNitroClutter**, mesaj kutusunun yanındaki düğmeleri ve Discord ayarlarındaki Nitro satırlarını gizler. İkisi de başta kapalıdır.",
          ],
          [
            "**PhoeCord's badges** show on profiles. They are on at first: PhoeCord reads the list of badges from GitHub, once an hour at most. If you switch GlobalBadges on yourself, restart Discord.",
            "**Значки PhoeCord** видны в профилях. Они включены сразу: PhoeCord берёт список значков с GitHub не чаще раза в час. Если вы включаете GlobalBadges сами, перезапустите Discord.",
            "**PhoeCord rozetleri** profillerde görünür. Baştan açıktır: PhoeCord rozet listesini GitHub'dan en fazla saatte bir okur. GlobalBadges'i kendin açarsan Discord'u yeniden başlat.",
          ],
        ] },
      ],
    },
    {
      id: "android-crashes",
      title: ["After crashes", "После падений", "Çökmelerden sonra"],
      blocks: [
        { ul: [
          [
            "**PhoeCord is gone:** after two crashes Discord goes back to its old client by itself, and PhoeCord is not there. Open **Settings → Phoenix** and press **Switch to Phoenix**.",
            "**PhoeCord пропал:** после двух падений Discord сам возвращается на старый клиент, а в нём PhoeCord нет. Откройте **Настройки → Phoenix** и нажмите **Switch to Phoenix**.",
            "**PhoeCord kaybolduysa:** Discord iki çökmeden sonra kendiliğinden eski istemcisine döner ve orada PhoeCord yoktur. **Ayarlar → Phoenix** sayfasını aç ve **Switch to Phoenix** düğmesine bas.",
          ],
          [
            "**All plugins are off:** on Android 11 and later, after two starts in a row that crashed or hung within 75 seconds, PhoeCord switches every plugin off. Switch them on again one by one to find the one that causes it.",
            "**Все плагины выключены:** на Android 11 и новее, если два запуска подряд упали или зависли в первые 75 секунд, PhoeCord выключает все плагины. Включайте их по одному, чтобы найти виновника.",
            "**Tüm eklentiler kapandıysa:** Android 11 ve sonrasında, art arda iki açılış 75 saniye içinde çöker veya donarsa PhoeCord bütün eklentileri kapatır. Sorun çıkaranı bulmak için onları tek tek yeniden aç.",
          ],
        ] },
      ],
    },
    {
      id: "android-plugins",
      title: ["Plugins on Android", "Плагины на Android", "Android'deki eklentiler"],
      blocks: [
        { p: [
          "These can be switched on. NoTrack, MessageLogger, GlobalBadges, FixCodeblockGap and ValidReply are on from the start, the rest are off. What each does is on the [plugins page](/plugins).",
          "Эти плагины можно включить. NoTrack, MessageLogger, GlobalBadges, FixCodeblockGap и ValidReply включены сразу, остальные выключены. Что делает каждый, описано на [странице плагинов](/plugins).",
          "Şu eklentiler açılabilir. NoTrack, MessageLogger, GlobalBadges, FixCodeblockGap ve ValidReply baştan açık, diğerleri kapalıdır. Her birinin ne yaptığı [eklentiler sayfasında](/plugins) yazar.",
        ] },
        { p: "NoTrack, MessageLogger, GlobalBadges, AnonymiseFileNames, AnsiColors, BetterGifAltText, BetterSearch, BlockKeywords, ClearURLs, ClientTheme, CustomCommands, Dearrow, FakeProfileThemes, FixCodeblockGap, FixEmbeds, FixImagesQuality, FriendInvites, GifNames, HideComposerButtons, HideNitroClutter, iLoveSpam, ImageLink, KeepBluetoothQuality, KeywordNotify, NewGuildSettings, NoBlockedMessages, NoProfileThemes, NoReplyMention, NormalizeMessageLinks, OnePingPerDM, RelationshipNotifier, ReviewDB, SendTimestamps, SilentMessageToggle, SilentTyping, SpotifyShareCommands, StickerPaste, Translate, Unindent, ValidReply, ValidUser, ViewRaw, WriteUppercase." },
        { p: [
          "In the emulator all of them but ReviewDB and KeepBluetoothQuality, 41, were on together for 15 minutes without a crash. That does not show that each one does all it says. If one breaks something, switch it off.",
          "В эмуляторе все, кроме ReviewDB и KeepBluetoothQuality, то есть 41, были включены вместе 15 минут без единого падения. Это не значит, что каждый делает всё, что обещает. Если какой-то что-то ломает, выключите его.",
          "Emülatörde ReviewDB ve KeepBluetoothQuality dışındakilerin tümü, yani 41 eklenti, 15 dakika boyunca birlikte açıkken çökme olmadı. Bu, her birinin söylediği her şeyi yaptığını göstermez. Biri bir şeyi bozarsa onu kapat.",
        ] },
        { p: [
          "Not everything from the desktop is here, such as CopyFileContents, PlatformIndicators and PinDMs. The screens of Phoenix on phones are built differently, so most plugins that draw on screen have to be written anew. ShowConnections is not needed: Discord on Android shows connections itself. Some others need things PhoeCord on Android cannot do yet.",
          "Здесь не всё, что есть на компьютере: нет, например, CopyFileContents, PlatformIndicators и PinDMs. Экраны Phoenix на телефонах устроены иначе, поэтому большинство плагинов, которые что-то рисуют на экране, нужно писать заново. ShowConnections не нужен: Discord на Android сам показывает привязанные аккаунты. Некоторым другим нужно то, чего PhoeCord на Android пока не умеет.",
          "Bilgisayardaki her şey burada yok; örneğin CopyFileContents, PlatformIndicators ve PinDMs yok. Telefonlarda Phoenix'in ekranları farklı yapılmıştır, bu yüzden ekrana bir şey çizen eklentilerin çoğunun yeniden yazılması gerekir. ShowConnections gerekmez: Android'de Discord bağlantıları kendisi gösterir. Bazı diğerleri de Android'deki PhoeCord'un henüz yapamadığı şeyler ister.",
        ] },
        { ul: [
          [
            "**ReviewDB** shows, at the end of a profile, what people wrote about that person on ReviewDB: the number of reviews and the first five. You cannot write one. It is off at first, and the site learns whose profile you open. There is no section for somebody without a picture or banner of their own, or in a profile with tabs. It has not been seen on a phone yet.",
            "**ReviewDB** показывает в конце профиля, что люди написали об этом человеке на ReviewDB: число отзывов и первые пять. Написать отзыв нельзя. Сначала выключен, и сайт узнаёт, чей профиль вы открываете. Раздела нет у тех, у кого нет своего аватара или баннера, и в профиле с вкладками. На телефоне его ещё не видели.",
            "**ReviewDB**, bir profilin sonunda o kişi hakkında ReviewDB'ye yazılanları gösterir: inceleme sayısını ve ilk beşini. İnceleme yazamazsın. Başta kapalıdır ve site kimin profilini açtığını öğrenir. Kendi profil resmi ya da afişi olmayanlarda ve sekmeli profillerde bu bölüm yoktur. Henüz bir telefonda görülmedi.",
          ],
          [
            "**MessageLogger** writes \"Deleted\" and the earlier versions into the message's text.",
            "**MessageLogger** дописывает пометку \"Deleted\" и прежние версии прямо в текст сообщения.",
            "**MessageLogger**, \"Deleted\" notunu ve önceki sürümleri doğrudan mesajın metnine yazar.",
          ],
          [
            "**NoTrack** blocks Discord's own analytics. Crash reports and the statistics of the Google and AppsFlyer libraries still go out.",
            "**NoTrack** блокирует аналитику самого Discord. Отчёты о сбоях и статистика библиотек Google и AppsFlyer всё равно отправляются.",
            "**NoTrack**, Discord'un kendi analitiğini engeller. Çökme raporları ile Google ve AppsFlyer kitaplıklarının istatistikleri yine gönderilir.",
          ],
          [
            "**KeywordNotify** and **RelationshipNotifier** tell you with an Android notification. They see only what happens while Discord runs, and a server may be named by its number. Such a notification has not been seen on the screen yet.",
            "**KeywordNotify** и **RelationshipNotifier** сообщают уведомлением Android. Они видят только то, что происходит, пока Discord запущен, а сервер может быть назван по номеру. Самого такого уведомления на экране ещё не видели.",
            "**KeywordNotify** ve **RelationshipNotifier** Android bildirimiyle haber verir. Yalnızca Discord çalışırken olanları görürler ve bir sunucu numarasıyla anılabilir. Böyle bir bildirim henüz ekranda görülmedi.",
          ],
          [
            "**OnePingPerDM** works while Discord is open. It does not change push notifications.",
            "**OnePingPerDM** действует, пока Discord открыт. Push-уведомления он не меняет.",
            "**OnePingPerDM**, Discord açıkken çalışır. Anlık bildirimleri değiştirmez.",
          ],
        ] },
      ],
    },
  ],
};
