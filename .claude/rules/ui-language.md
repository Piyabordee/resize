# UI Language Rules (Stable)

These rules are stable and must not be relaxed by task-level prompts.

1. **All user-facing strings are English** - window titles, button labels, error messages, dialog
   titles, and file dialog titles. Use the wording in `docs/reference/ui-strings.md`.

2. **No botsplaining** - do not explain what is already obvious, do not narrate controls
   ("Click the button below..."), do not add helper subtitles under headings, and do not explain
   backend behavior (copy vs re-encode, sync, delays) unless the user explicitly asks for that copy.

3. **Minimal, action-oriented copy** - labels name the action or the data; result states replace
   success dialogs; error copy gives the cause and one next step; raw technical output belongs in
   `Details`.

4. **Console output is English** - warnings use the `[Warning]` prefix and errors use `ERR:`. Keep
   `OK:` / `OK (copied, no re-encode):` for successful CLI runs.

5. **Keep identifiers and comments English** - variable names, function names, inline comments, and
   docs.

6. **When adding a new UI string** - add it to `docs/reference/ui-strings.md` with its source
   location and context.

7. **Output filenames** use English with the suffix `_compressed_9mb.mp4` (~9MB mode, default) or `_compressed_19mb.mp4` (~19MB mode).

The app previously shipped a Thai UI. The English UI is the current contract; do not reintroduce
Thai strings without an explicit product decision.
