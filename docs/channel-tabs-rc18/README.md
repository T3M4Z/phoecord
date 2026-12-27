# ChannelTabs 1.0.0-rc.18 · Windows x86_64

> Пользователь подтвердил исчезновение мерцания (#20), наличие карточки ChannelTabs и пункта в обоих меню. **#19 остаётся открытой.** При проверке `3001f6ed6fbb` Ctrl + ЛКМ не переключил чат ни в канале, ни в ЛС. [Расследование и повторная проверка](INTEGRATION-RU.md).

[Повторная проверка по #16](QA-RU.md) · [Лист живого тестирования Windows](LIVE-RU.md)

[Release](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.0.0-rc.18) · [Source 29e4da728594](https://github.com/T3M4Z/phoecord/commit/29e4da728594d3aec03fd65dd7074d1072cdabf3) · [Installation and Russian test guide](../../scripts/package/channel-tabs.ru.md)

Before upgrading, exit Phoenix completely and back up `config.toml` and `plugins/channel_tabs`. RC17 and RC18 use profile v9. To revert, use the RC17 binaries and the matching pre-upgrade backup. Earlier RC15 migration checks in the guide only apply to older profiles. No downgrade is required for testing.

## Сборка для проверки меню Windows

Сборка `1.0.0-rc.18+g13e73fc27ccb` читает Ctrl и Shift из события самого пункта меню. Windows CI проверил распознавание клика, а Windows PowerShell 5.1 сверил SHA-256 ZIP и обоих извлечённых файлов. [Архив сборки](https://github.com/T3M4Z/phoecord/actions/runs/52153804903/artifacts/17994487841) · [Тесты Windows](https://github.com/T3M4Z/phoecord/actions/runs/52153804903) · [Проверка ZIP](https://github.com/T3M4Z/phoecord/actions/runs/52156578548)

1. Скачайте ZIP из раздела Artifacts и обновите сценарий. Сохраните ZIP целиком. [RC18.cmd v9](https://raw.githubusercontent.com/T3M4Z/phoecord/95cd13e2685ab0fd378e32faaa14a084be73e76d/scripts/RC18.cmd)
2. Запустите RC18.cmd, выберите **4** и укажите скачанный ZIP в диалоге. Сценарий сверит SHA-256 архива с метаданными GitHub Actions, распакует EXE и DLL в отдельный каталог и перезапустит Phoenix.
3. Нажмите Ctrl + ЛКМ по самому пункту ChannelTabs в меню другого текстового канала, затем другого ЛС. Проверьте, открылся ли выбранный чат. В сценарии отдельно укажите видимость пункта и фактический переход. Сохраните отчёт со строкой `ChannelTabs build = 1.0.0-rc.18+g13e73fc27ccb`.

При включённой диагностике `native menu event decoded` отмечает распознанное событие клика. `menu shortcut navigation confirmed` отмечает открытие выбранного чата после жеста. Если проверка остановится, строка `Compatibility ZIP result` покажет причину. Отчёт включает размер и SHA-256 файла, если файл удалось прочитать.

Режим 4 сверяет SHA-256 архива и извлекает EXE и DLL. Режим перезапуска проверен на тестовых процессах.

## Быстрая проверка Windows

[Скачать RC18.cmd](https://raw.githubusercontent.com/T3M4Z/phoecord/95cd13e2685ab0fd378e32faaa14a084be73e76d/scripts/RC18.cmd) · [Исходный код](../../scripts/RC18.cmd)

Сохраните файл с расширением .cmd и откройте двойным щелчком. Нужен Windows PowerShell. Python не требуется.

Для диагностики последнего запуска выберите **3**. Даже при закрытом клиенте программа прочитает сохранённый журнал и откроет сводку в Блокноте. Этот режим не запускает клиент, не закрывает процессы и не скачивает сборку.

1. Если Phoenix уже открыт, выберите **1**. Клиент останется запущенным. Для чистого запуска сохраните работу и выберите **2**. Этот режим закрывает Phoenix и останавливает распознанные процессы PhoeCord вашей сессии, в том числе установленный прокси. Если окно свернулось в трей, программа запросит подтверждение принудительного выхода. Другие клиенты с общим прокси могут потерять связь.
2. Когда чат загрузится, откройте ПКМ меню другого канала и ЛС. При наличии команды проверьте Ctrl + ЛКМ по ней.
3. Вернитесь в окно проверки. Укажите, где виден пункт, или нажмите Enter. В Блокноте откроется файл из `%LOCALAPPDATA%\PhoeCord-RC18-QA`. Передавайте только этот TXT. Программа не отправляет отчёт и не копирует переписку.

Режим 2 сначала проверяет файлы по SHA-256. Используется отдельная копия в каталоге проверки. При отсутствии проверенной пары рядом с программой или в кеше понадобится исходный ZIP рядом с RC18.cmd либо доступ к GitHub для его загрузки. Сборка не подписана. Пустой EXE не заменяется на месте. Проверка не отключает штатное обновление PhoeCord. При несовпадении активного процесса смотрите отчёт. Поддерживаются стандартные каталоги Windows DiscordPhoenix/app и Discord/phoenix-<версия>, журнал LocalAppData/PhoeCord/loader.log. Автоматический возврат прежнего прокси после теста не предусмотрен.

## Windows acceptance follow-up

### [#19](https://github.com/T3M4Z/phoecord/issues/19) · Open and switch

The native channel list has no validated row-click binding for this build. The Windows shortcut uses the **ChannelTabs entry in the native context menu**, which supplies a specific target. The modifier belongs to the foreground mouse release. Later route changes do not consume a pending Ctrl flag.

1. With `newTabOnNavigate` off, name tab A and leave it unpinned. Right-click B and Ctrl+left-click the ChannelTabs entry. Release Ctrl before B loads. Expect A intact in place and one active B once confirmed. Repeat with a pinned A and a previously open B. At 32 tabs, reuse B or refuse a new target without replacing A.
2. Repeat for a server channel and a DM. For a group DM use the channel menu if available. A participant menu targets that person's DM. Check normal navigation to C with both values of `newTabOnNavigate`.
3. Test Ctrl+Shift, disabled, restart and reset to Ctrl. With a plain click verify both explicit actions, including background opening. Check text input, links, multi-selection and privacy. Interrupt a switch with a second request, a notification, a workspace change and an account change. No unrelated chat should inherit the shortcut.

### [#20](https://github.com/T3M4Z/phoecord/issues/20) · First visit

Compare first and repeat visits to a DM, an unread server channel with the blue banner and a channel without it. Use comparable new targets in separate RC17, RC18 and plugin-disabled runs. Keep the cache. Record Phoenix version, Windows and client scale, affected region, duration, strip height, draft, focus, scroll and read status. Keep recordings private and redact identifying details.

While metadata is missing, a previous strip for a verified account can remain visible without accepting input or acknowledging restore. Missing panes, account changes and privacy can suppress reuse. Check rapid A → B → C, shortcuts, workspace changes and startup restore. Expect one confirmed transition to the final target. See the [runbook](../RUNBOOK.md) for diagnostic markers. The native banner and read state remain under Phoenix control.

## Visual evidence

[Windows menu tests](https://github.com/T3M4Z/phoecord/actions/runs/51080972516) and [offline visual CI](https://github.com/T3M4Z/phoecord/actions/runs/51080972658) passed. The CI image archive download returned HTTP 403. The [16 frames here](reference) come from an independent local run of `python3 scripts/channel_tabs_visual.py ../rc18/full --strict` on the same commit. Chromium renders exported component layouts with synthetic data and substitute icons. Native settings, Windows event ordering and actual Phoenix flicker remain unverified.

- 63 scenes × 10 configurations produced 630 frames with zero geometry warnings. All 27 stored RC17 reference images matched in RGB.
- Compare `coldstart`, `coldwait`, `coldready` and `colddm` at each size. Startup of the transition and the wait matched pixel for pixel. Differences after metadata arrived stayed within the first 32 logical pixels. Both rows together occupied 64 pixels at 100% and 96 pixels at 150% in all ten configurations. The narrow view kept the active tab visible and shortened its title without clipping the close control.
- On visual inspection, the Ctrl and Ctrl+Shift hints fit the action row at 460 logical pixels and both scales. Off removes the hint while leaving both open actions and the bookmark section available. The longer Polish and English Ctrl+Shift labels also fit.

[Before](reference/coldstart-ru-460-480-150.png) · [Waiting](reference/coldwait-ru-460-480-150.png) · [Channel](reference/coldready-ru-460-480-150.png) · [DM](reference/colddm-ru-460-480-150.png) · [Ctrl](reference/nativeclick-ru-460-480-150.png) · [Ctrl+Shift](reference/nativeshift-ru-460-480-150.png) · [Off](reference/nativeoff-ru-460-480-150.png)

## Package verification

[Windows build and staging](https://github.com/T3M4Z/phoecord/actions/runs/51080972831) passed. The downloaded draft assets matched all four GitHub digests. The three checks in SHA256SUMS passed. ZIP CRCs, installer, CLI and loader AMD64 PE headers, embedded `1.0.0-rc.18+g29e4da728594`, guide, diagnostics script and build manifest were verified against the source and release assets. The Windows build is unsigned.

ZIP SHA-256 (49,754,945 bytes)

```text
35dbd48d0897904461709434016fb000d9cbd7305f190b9efc32ae5ab402eabc
```

Local checks passed for formatting, workspace Clippy with warnings denied, generated decisions, eight Python tests and 165 Rust test executions across seven filtered suites. The ignored visual exporter ran separately through the harness. Localization passed with an unrelated warning for the Polish `gui-phase-shortcut-mac` key.
