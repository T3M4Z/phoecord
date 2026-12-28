# Translate: answers of `/phoecord translate` and `/phoecord autotranslate`.
translate-result = { $text }
    -# Diterjemahkan dari { $language }
translate-auto-on = Terjemahan otomatis **aktif**: pesan kamu diterjemahkan sebelum dikirim.
translate-auto-off = Terjemahan otomatis **nonaktif**.
translate-auto-failed-title = Pesan tidak diterjemahkan
translate-bad-language = Bahasa `{ $language }` tidak dikenal. Gunakan kode seperti `de` atau nama bahasa Inggris seperti `German`.
translate-bad-message = Bukan ID pesan atau tautan, atau tidak ada channel untuk diperiksa.
translate-no-text = Pesan tersebut tidak memiliki teks untuk diterjemahkan.
translate-busy = Pesan tersebut sedang diterjemahkan.
translate-need-text = Berikan `text` atau `message`.
translate-failed = Tidak dapat menerjemahkan: { $error }
menu-auto-translate = Terjemahkan otomatis pesan kamu
menu-translate = Terjemahkan pesan
menu-dismiss-translation = Sembunyikan terjemahan
menu-show-translation-inline = Tampilkan terjemahan di pesan
window-channel = Target untuk channel ini
window-guild = Target untuk server ini
window-scope-hint = Terjemahan pesan memakai pengaturan channel, lalu server, lalu global. Masukkan - untuk mereset penimpaan.

# Settings tab labels (2.4.2)
setting-sent-input = Bahasa pesan kamu
setting-sent-output = Terjemahkan pesan kamu ke
setting-received-input = Bahasa pesan masuk
setting-received-output = Terjemahkan pesan masuk ke

# The window (2.4.10)
menu-translate-window = Pengaturan Terjemahan
window-title = Terjemahkan
window-auto-on = Terjemahan otomatis aktif: pesan kamu diterjemahkan sebelum dikirim.
window-auto-off = Terjemahan otomatis nonaktif.
window-hint = Masukkan kode atau nama bahasa Inggris. Gunakan auto untuk sumber, interface untuk target, atau tanda hubung untuk bawaan. Pengaturan plugin menampilkan bahasa yang sama. Kosongkan untuk mempertahankan nilai saat ini.
language-interface = Bahasa antarmuka Discord
window-save = Simpan
window-close = Tutup
window-not-here = Jendela Terjemahkan memerlukan PhoeCord di dalam Phoenix; gunakan tab pengaturan atau /phoecord translate.
setting-replace-text = Tampilkan terjemahan di pesan pengguna lain jika didukung
setting-quick-translate = Tombol terjemahan saat diarahkan kursor
setting-show-button = Tampilkan tombol di kolom chat

# The composer button (Vencord's chat bar button)
chat-bar-translate = Terjemahkan

# The window's language dropdowns
window-received-input = Bahasa asal pesan masuk
window-received-output = Bahasa tujuan pesan masuk
window-sent-input = Bahasa asal pesan kamu
window-sent-output = Bahasa tujuan pesan kamu

# Translate new messages of a chat (#1582)
menu-translate-new-on = Terjemahkan pesan baru di sini (semuanya dikirim ke Google)
menu-translate-new-off = Berhenti menerjemahkan pesan baru di sini
new-chat-confirm-title = Terjemahkan pesan baru di sini?
new-chat-confirm-body = Teks semua pesan baru di obrolan ini akan dikirim ke Google untuk diterjemahkan, tanpa bertanya untuk setiap pesan.
new-chat-confirm-yes = Terjemahkan
new-chat-confirm-no = Batal
window-new-chats = Pesan baru diterjemahkan di obrolan ini (teksnya dikirim ke Google). Klik salah satu untuk mematikannya.
translate-new-failed-title = Pesan baru tidak diterjemahkan
translate-new-failed = Google tidak menjawab ({ $error }). PhoeCord akan mencoba lagi nanti.
