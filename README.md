# Claude Code History Viewer

Desktop application to browse and inspect your Claude Code command history and full conversation logs.

Built with Rust and egui.

## Features

- **Browse history** - View all commands sent to Claude Code across every project on your machine
- **Category grouping** - Projects are automatically grouped by parent directory (e.g. `8grams`, `dev`, `makassar-coding`)
- **Project filtering** - Drill down into specific projects within each category
- **Search** - Full-text search across all command history
- **Sort** - Toggle between newest-first and oldest-first ordering
- **Conversation viewer** - Click any history entry to load and read the full conversation dialog (user messages and assistant responses)
- **Session info** - View session ID, project path, timestamp, and message count for each conversation
- **Pagination** - Navigate through large histories 50 entries per page

## Data Source

Reads directly from `~/.claude/history.jsonl` (command index) and `~/.claude/projects/<project>/<session>.jsonl` (conversation logs). No data is modified or sent anywhere.

## Requirements

- Rust toolchain (1.70+)
- Linux with X11 or Wayland (egui/eframe)
- Claude Code must be installed and have existing history

### System Dependencies (Linux)

On Debian/Ubuntu-based systems, you may need:

```
sudo apt install libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
    libxkbcommon-dev libssl-dev libgtk-3-dev
```

On Arch-based systems:

```
sudo pacman -S libxcb libxkbcommon openssl gtk3
```

## Installation

### From source (recommended)

```
git clone <repo-url>
cd claude-history
chmod +x install.sh
./install.sh
```

This builds the release binary and copies it to `/usr/local/bin/claude-history`.

### Manual build

```
cargo build --release
./target/release/claude-history
```

## Usage

```
claude-history
```

The application opens a window with three main areas:

1. **Left sidebar** - Category and project tree with command counts. Click a category to filter, expand to see individual projects.
2. **Center table** - Paginated list of history entries showing time, category, project, and command text. Click the row number to open the conversation.
3. **Conversation view** - Full dialog between user and assistant for the selected session. Shows tool calls, timestamps, and message roles.

### Navigation

- Use the search bar to filter by keyword
- Click a category or project in the sidebar to filter
- Click "All" to reset filters
- Click a row number to open the conversation viewer
- Click "<< Back to List" to return from conversation view
- Use Prev/Next buttons for pagination

## Uninstall

```
chmod +x uninstall.sh
./uninstall.sh
```

Or manually:

```
sudo rm /usr/local/bin/claude-history
```

## License

MIT
