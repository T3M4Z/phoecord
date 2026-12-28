# FontLoader: пункт меню настроек, подписи настроек, окно и уведомление READY.
menu-page = Шрифты

setting-selected-font = Семейство шрифта интерфейса
setting-apply-on-code-blocks = Применять шрифт интерфейса к блокам кода
setting-mono-font = Семейство шрифта блоков кода

font_loader-window-title = FontLoader
font_loader-active-ui = Шрифт интерфейса: { $font }
font_loader-active-code = Шрифт кода: { $font }
font_loader-code-blocks-state = Применять шрифт интерфейса к блокам кода: { $state }
font_loader-value-default = По умолчанию темы
font_loader-value-on = Вкл.
font_loader-value-off = Выкл.
font_loader-target-label = Применять к: { $target }
font_loader-target-ui = Шрифт интерфейса
font_loader-target-code = Шрифт кода
font_loader-query-field = Поиск Google Fonts или точное название семейства
font_loader-privacy-note = Запросы отправляются в Google Fonts только при поиске или применении. Предпросмотр шрифтов отключён, чтобы не загружать неиспользуемые шрифты навсегда.

font_loader-btn-search = Найти
font_loader-btn-apply-exact = Применить точное
font_loader-btn-toggle-code = Блоки кода
font_loader-btn-reset-ui = Сбросить интерфейс
font_loader-btn-reset-code = Сбросить код
font_loader-btn-reset-all = Сбросить всё

font_loader-by-authors = от { $authors }
font_loader-category-id = Категория { $id }

font_loader-status-found = Найдено шрифтов: { $count }. Выберите карточку ниже, чтобы скачать и применить.
font_loader-status-no-results = По запросу «{ $query }» ничего не найдено. Попробуйте «Применить точное», если знаете имя семейства.
font_loader-status-applied = Применён шрифт { $family } ({ $target }).
font_loader-status-code-toggled = Применять шрифт интерфейса к блокам кода: { $state }.
font_loader-status-reset-ui = Шрифт интерфейса сброшен к значению темы.
font_loader-status-reset-code = Шрифт кода сброшен к значению темы.
font_loader-status-reset-all = Все переопределения шрифтов сброшены.

font_loader-err-empty-query = Сначала введите название шрифта.
font_loader-err-search = Ошибка поиска: { $error }
font_loader-err-apply = Не удалось применить { $family }: { $error }
font_loader-err-reset = Не удалось сбросить шрифты: { $error }
font_loader-err-toggle = Не удалось обновить шрифт блоков кода: { $error }
font_loader-err-save-setting = Шрифт применён, но не удалось сохранить настройки: { $error }
font_loader-err-missing-cached = Не найден кэш шрифтов: { $families }. Сначала примените его снова или нажмите «Сбросить всё».
font_loader-missing-cached = Не найден кэш шрифтов: { $families }. Откройте настройки FontLoader и нажмите «Применить точное».
