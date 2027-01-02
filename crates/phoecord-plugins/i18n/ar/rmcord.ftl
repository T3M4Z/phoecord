# rmcord: answers of `/phoecord rmcord` and the progress lines of the script.
rmcord-warning = تحذير: قد تخالف أتمتة الإجراءات على حساب مستخدم شروط خدمة Discord. قد يُقيَّد معدل حسابك أو يُعلَّق أو يُحظر، والرسائل المحذوفة لا تعود. تستخدم هذا على مسؤوليتك؛ ولا صلة للمطوّرين بـ Discord ولا يتحملون أي مسؤولية.
rmcord-help = **rmcord**: حذف رسائلك بالجملة. اختر الإجراء بـ `action`:
    يحذف `start` في `channels` (معرّفات تفصل بينها فواصل أو مسافات). المرشّحات: `from` و`to` (YYYY-MM-DDTHH:MM بتوقيتك المحلي، أو YYYY-MM-DD)، و`types` (text, image, video, link, embed, sound, file, sticker؛ الافتراضي الكل)، و`regex` مع `mode` (يحذف `include` المطابق، ويحذف `exclude` الباقي).
    يأخذ `schedule` الخيارات نفسها مع `at` ويبدأ في ذلك الوقت. ويلغي `cancel` الجدولة.
    تتحكم `pause` و`resume` و`stop` في التشغيل؛ ويعرض `status` الأعداد والقناة والوقت المتبقي؛ ويعرض `log` آخر أسطر التقدم.
    تُحذف الرسائل واحدة واحدة: صفحة بحث كل 10 ث، وحذف كل 0.6 ث، وأبطأ بعد أن يحد Discord المعدل.
rmcord-not-signed-in = لم يتم تسجيل الدخول بعد: انتظر اتصال البوابة ثم حاول مرة أخرى.
rmcord-no-channels = حدّد معرّف قناة واحدة على الأقل في `channels`.
rmcord-already-running = يوجد حذف قيد التنفيذ بالفعل. أوقفه أولًا بالأمر `/phoecord rmcord stop`.
rmcord-started = بدأ حذف رسائلك، عدد القنوات: { $count }. تابعه بالأمر `/phoecord rmcord status`.
rmcord-schedule-failed = تعذر ضبط المؤقت: { $error }
rmcord-need-at = حدّد `at` (YYYY-MM-DDTHH:MM بتوقيتك المحلي).
rmcord-schedule-past = لقد مضى هذا الوقت بالفعل.
rmcord-scheduled = الموعد المجدول: { $when }.
rmcord-schedule-cancelled = أُلغيت الجدولة.
rmcord-nothing-scheduled = لا شيء مجدول.
rmcord-nothing-running = لا يوجد حذف قيد التنفيذ.
rmcord-paused = توقف مؤقتًا.
rmcord-resumed = تم الاستئناف.
rmcord-stopped = تم الإيقاف.
rmcord-bad-date = تاريخ غير صالح: `{ $value }`. استخدم YYYY-MM-DDTHH:MM (بتوقيتك المحلي) أو YYYY-MM-DD.
rmcord-bad-type = نوع رسالة غير معروف `{ $type }`. الأنواع: text, image, video, link, embed, sound, file, sticker.
rmcord-bad-mode = وضع غير معروف `{ $mode }`. استخدم `include` أو `exclude`.
rmcord-bad-action = إجراء غير معروف `{ $action }`. استخدم start أو schedule أو cancel أو pause أو resume أو stop أو status أو log أو help.
rmcord-bad-regex = التعبير في `regex` غير صالح هنا ({ $error })، فلم يبدأ شيء ولم يُحذف شيء. لا تُدعم المطابقة الاستباقية والمراجع الخلفية.
rmcord-empty-filter = المرشّح `{ $filter }` فارغ، فلم يبدأ شيء ولم يُحذف شيء. أعطه قيمة أو احذفه.
rmcord-mode-alone = لا يعمل `mode` إلا مع `regex`، فلم يبدأ شيء ولم يُحذف شيء. أضف `regex` أو احذف `mode`.
rmcord-sched-busy = تم تخطي الحذف المجدول: ما زال حذف آخر قيد التنفيذ.
rmcord-unknown = غير معروف
rmcord-status-idle = لم يُنفَّذ أي حذف بعد.
rmcord-state-running = يعمل
rmcord-state-paused = متوقف مؤقتًا
rmcord-state-stopped = متوقف
rmcord-state-done = انتهى
rmcord-status = حالة rmcord: { $state }. حُذفت { $deleted } من { $total }، وفشلت { $failed }. تأخير البحث { $search } مللي ثانية، وتأخير الحذف { $delete } مللي ثانية.
rmcord-status-channel = القناة: { $channel }
rmcord-status-eta = الوقت المتبقي لهذه القناة: { $eta }
rmcord-status-scheduled = الموعد المجدول: { $when } (القنوات: { $count }).
rmcord-log-empty = لا توجد أسطر تقدم بعد.
rmcord-log-searching = جارٍ البحث في { $label }...
rmcord-log-not-found = لم يُعثر على القناة { $id }، تم التخطي.
rmcord-log-archived = السلسلة مؤرشفة وتعذر فتحها من جديد، تم تخطي الرسالة.
rmcord-log-delete-limited = تم بلوغ حد المعدل، الانتظار { $wait } ث. زيد تأخير الحذف إلى { $delay } مللي ثانية.
rmcord-log-delete-retry = فشل الحذف ({ $status })، جارٍ إعادة المحاولة... ({ $n }/{ $max })
rmcord-log-search-limited = تم بلوغ حد معدل البحث، الانتظار { $wait } ث. زيد تأخير البحث إلى { $delay } مللي ثانية.
rmcord-log-not-indexed = لم تُفهرس القناة بعد، في الانتظار...
rmcord-log-search-error = خطأ في البحث ({ $status })، تم تخطي { $label }.
rmcord-log-index-updating = جارٍ تحديث فهرس البحث (النتائج المعلّقة: { $total })، في الانتظار...
rmcord-log-no-more = لا مزيد من الرسائل في { $label }.
rmcord-log-skipped = رسائل مستبعدة أو غير قابلة للحذف تم تخطيها: { $count }، الصفحة التالية...
rmcord-log-paused = توقف مؤقتًا.
rmcord-log-resumed = تم الاستئناف.
rmcord-log-stopped = أوقفه المستخدم.
rmcord-log-done = انتهى كل شيء!
rmcord-log-deleted = حُذفت في { $channel } ({ $when }): { $content }
rmcord-log-failed = لم تُحذف في { $channel } ({ $when })، { $reason }: { $content }

# The channel menu entry and its windows
menu-rmcord-delete = حذف رسائلي
rmcord-confirm = هل تريد حذف كل رسائلك في { $channel } (وفي سلاسلها)؟ لا يمكن التراجع عن ذلك.
rmcord-window-delete = حذف
rmcord-window-cancel = إلغاء
rmcord-window-stop = إيقاف
rmcord-window-close = إغلاق
rmcord-no-window = تعذر عرض النافذة، فلم يُحذف شيء.

# What a run left in place, and why (#541)
rmcord-log-gone = محذوفة بالفعل (فهرس البحث متأخر)، جارٍ المتابعة.
rmcord-log-index-stuck = ما زال البحث يذكر رسائل في { $label } (العدد: { $total }) لكنه لا يُرجع أيًّا منها: توقفت المحاولة.
rmcord-log-threads = جارٍ البحث عن سلاسل في { $label }...
rmcord-log-threads-found = السلاسل التي سيُبحث فيها ضمن { $label }: { $count }.
rmcord-log-threads-error = تعذر عرض السلاسل المؤرشفة في { $label } ({ $status }).
rmcord-log-unarchived = فُتحت السلسلة المؤرشفة { $id } من جديد للحذف فيها.
rmcord-log-unarchive-failed = تعذر فتح السلسلة المؤرشفة { $id } من جديد (مقفلة، أو لا صلاحية لذلك).
rmcord-kept-system = تنبيهات العميل نفسه: { $count } (لا يمكن حذف رسائل النظام)
rmcord-kept-archived = في سلاسل مؤرشفة: { $count }
rmcord-kept-no-access = رفضها Discord: { $count } (لا وصول أو لا صلاحية)
rmcord-kept-failed = فشلت بالخطأ { $status }: { $count }
rmcord-kept-no-answer = فشلت من دون رد من Discord: { $count }
rmcord-kept-unreachable = ذكرها البحث ولم يُرجعها: { $count }
rmcord-report = الرسائل المحذوفة: { $deleted } (المحذوفة من قبل: { $gone }).
rmcord-report-all = لم يبقَ شيء من رسائلك.
rmcord-report-kept = المتبقية { $count }: { $reasons }.
rmcord-report-filtered = تخطتها مرشّحاتك: { $count }.

# The title bar's button (#541)
rmcord-title-button = 🗑 rmcord
rmcord-title-idle = افتح قناة وانقر على هذا الزر مرة أخرى لحذف رسائلك فيها، أو انقر بالزر الأيمن على قناة: «حذف رسائلي». المرشّحات والجدولة في `/phoecord rmcord`.
rmcord-title-running = 🗑 rmcord: جارٍ الحذف (إيقاف مؤقت / إيقاف)
rmcord-title-paused = 🗑 rmcord: متوقف مؤقتًا (استئناف / إيقاف)
menu-rmcord-running = حذف رسائلي: إيقاف مؤقت / إيقاف
rmcord-window-pause = إيقاف مؤقت
rmcord-window-resume = استئناف
rmcord-progress = حُذفت { $deleted } من { $total }.
