# Deferred features

## Lightweight file editing

Keep Explorer previews read-only for now. When work resumes, evaluate existing
Rust and GPUI editor components before building a dedicated editing module.

- [ ] Add an Edit button to text and code previews with syntax highlighting.
- [ ] Allow switching between Markdown source and rendered preview.
- [ ] Support undo, redo and saving with Ctrl+S.
- [ ] Prompt before closing or switching files with unsaved changes.
- [ ] Detect external changes, including edits by AI agents, before overwriting a file.
- [ ] Save directly to WSL while preserving file permissions and line endings.

Code completion, debugging and language servers are outside the initial scope.
