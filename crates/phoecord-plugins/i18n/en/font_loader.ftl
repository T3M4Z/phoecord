# FontLoader: sidebar page label, settings labels, modal UI, and READY notification.
menu-page = Fonts

setting-selected-font = UI font family
setting-apply-on-code-blocks = Apply UI font to code blocks
setting-mono-font = Code block font family

font_loader-window-title = FontLoader
font_loader-active-ui = UI font: { $font }
font_loader-active-code = Code font: { $font }
font_loader-code-blocks-state = Apply UI font to code blocks: { $state }
font_loader-value-default = Theme default
font_loader-value-on = On
font_loader-value-off = Off
font_loader-target-label = Apply to: { $target }
font_loader-target-ui = UI Font
font_loader-target-code = Code Font
font_loader-query-field = Google Fonts search query or exact family name
font_loader-privacy-note = Requests go to Google Fonts only when you search or apply. Font previews are not shown to avoid permanently loading unused fonts.

font_loader-btn-search = Search
font_loader-btn-apply-exact = Apply Exact
font_loader-btn-toggle-code = Toggle Code Blocks
font_loader-btn-reset-ui = Reset UI
font_loader-btn-reset-code = Reset Code
font_loader-btn-reset-all = Reset All

font_loader-by-authors = by { $authors }
font_loader-category-id = Category { $id }

font_loader-status-found = Found { $count } fonts. Select a card below to download and apply.
font_loader-status-no-results = No fonts matched "{ $query }". Try Apply Exact if you know the family name.
font_loader-status-applied = Applied { $family } to { $target }.
font_loader-status-code-toggled = Apply UI font to code blocks: { $state }.
font_loader-status-reset-ui = UI font reset to theme default.
font_loader-status-reset-code = Code font reset to theme default.
font_loader-status-reset-all = All font overrides cleared.

font_loader-err-empty-query = Enter a font name first.
font_loader-err-search = Search failed: { $error }
font_loader-err-apply = Could not apply { $family }: { $error }
font_loader-err-reset = Could not reset fonts: { $error }
font_loader-err-toggle = Could not update code-block font: { $error }
font_loader-err-save-setting = Font applied, but saving settings failed: { $error }
font_loader-err-missing-cached = Cached font missing for { $families }. Reapply it first or use Reset All.
font_loader-missing-cached = Cached font missing for { $families }. Open FontLoader settings and click Apply Exact.
