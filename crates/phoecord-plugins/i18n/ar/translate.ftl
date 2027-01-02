# Translate: answers of `/phoecord translate` and `/phoecord autotranslate`.
translate-result = { $text }
    -# مترجمة من { $language }
translate-auto-on = الترجمة التلقائية **مفعّلة**: تُترجم رسائلك قبل إرسالها.
translate-auto-off = الترجمة التلقائية **معطّلة**.
translate-auto-failed-title = لم تُترجم الرسالة
translate-bad-language = لغة غير معروفة `{ $language }`. استخدم رمزًا مثل `de` أو اسمًا مثل `German`.
translate-bad-message = ليس معرّف رسالة ولا رابطها، أو لا توجد قناة للبحث فيها.
translate-no-text = لا يوجد نص لترجمته في تلك الرسالة.
translate-busy = تجري ترجمة تلك الرسالة بالفعل.
translate-need-text = حدّد `text` أو `message`.
translate-failed = تعذرت الترجمة: { $error }
menu-auto-translate = ترجمة رسائلي تلقائيًا
menu-translate = ترجمة الرسالة
menu-dismiss-translation = إخفاء الترجمة
menu-show-translation-inline = عرض الترجمة داخل الرسالة
window-channel = اللغة الهدف لهذه القناة
window-guild = اللغة الهدف لهذا الخادم
window-scope-hint = تستخدم ترجمة الرسائل إعدادات القناة ثم الخادم ثم الإعدادات العامة. اكتب - لإعادة ضبط التخصيص.

# Settings tab labels (2.4.2)
setting-sent-input = لغة رسائلك
setting-sent-output = ترجمة رسائلك إلى
setting-received-input = لغة الرسائل المستلمة
setting-received-output = ترجمة الرسائل المستلمة إلى

# The window (2.4.10)
menu-translate-window = إعدادات الترجمة
window-title = الترجمة
window-auto-on = الترجمة التلقائية مفعّلة: تُترجم رسائلك قبل إرسالها.
window-auto-off = الترجمة التلقائية معطّلة.
window-hint = اكتب رمز اللغة أو اسمها بالإنجليزية. استخدم auto للغة المصدر، وinterface للغة الهدف، أو شرطة للقيمة الافتراضية. تعرض إعدادات الإضافة اللغات نفسها. اترك الحقل فارغًا للإبقاء على القيمة الحالية.
language-interface = لغة واجهة Discord
window-save = حفظ
window-close = إغلاق
window-not-here = تحتاج نافذة الترجمة إلى PhoeCord داخل Phoenix؛ استخدم صفحة الإعدادات أو /phoecord translate بدلًا منها.
setting-replace-text = عرض الترجمات داخل رسائل الآخرين حيث يُدعم ذلك
setting-quick-translate = زر الترجمة عند تمرير المؤشر
setting-show-button = عرض زر في شريط الدردشة

# The composer button (Vencord's chat bar button)
chat-bar-translate = ترجمة

# The window's language dropdowns
window-received-input = اللغة التي تُترجم منها الرسائل الواردة
window-received-output = اللغة التي تُترجم إليها الرسائل الواردة
window-sent-input = اللغة التي تُترجم منها رسائلك
window-sent-output = اللغة التي تُترجم إليها رسائلك

# Translate new messages of a chat (#1582)
menu-translate-new-on = ترجمة الرسائل الجديدة هنا (تُرسل كلها إلى Google)
menu-translate-new-off = إيقاف ترجمة الرسائل الجديدة هنا
new-chat-confirm-title = هل تريد ترجمة الرسائل الجديدة هنا؟
new-chat-confirm-body = سيُرسل نص كل الرسائل الجديدة في هذه الدردشة إلى Google لترجمته، من دون سؤالك عن كل رسالة.
new-chat-confirm-yes = ترجمة
new-chat-confirm-no = إلغاء
window-new-chats = تُترجم الرسائل الجديدة في هذه الدردشات (يُرسل نصها إلى Google). انقر على إحداها لإيقاف ترجمتها.
translate-new-failed-title = لم تُترجم الرسائل الجديدة
translate-new-failed = لم يُجب Google ({ $error }). سيحاول PhoeCord مرة أخرى لاحقًا.
